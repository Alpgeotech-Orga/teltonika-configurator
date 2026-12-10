//! The HTTPS session with one router.

use std::time::Duration;

use serde_json::{Value, json};
use ureq::tls::TlsConfig;

use crate::{Api, Error, Method, error_details};

/// A logged-in session. [`Session::logout`] ends it; dropping without it leaves the token to expire.
pub struct Session {
    agent: ureq::Agent,
    base: String,
    token: Option<String>,
}

/// Whether the REST body of an unauthenticated `GET /api/` is the one RutOS sends.
pub fn is_rutos_body(body: &str) -> bool {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("\"success\":false") && compact.contains("\"source\":\"Request\"")
}

/// Asks `host` for `GET /api/` without logging in: a RutOS router answers with a typical JSON error.
/// This finds routers behind a VPN or a router, where no MAC address can be seen.
pub fn is_rutos(host: &str) -> bool {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().disable_verification(true).build())
        .timeout_connect(Some(Duration::from_millis(900)))
        .timeout_global(Some(Duration::from_millis(2500)))
        .http_status_as_error(false)
        .build()
        .into();
    let Ok(mut response) = agent.get(&format!("https://{host}/api/")).call() else {
        return false;
    };
    response
        .body_mut()
        .with_config()
        .limit(8192)
        .read_to_string()
        .is_ok_and(|body| is_rutos_body(&body))
}

impl Session {
    /// Logs in. RutOS redirects HTTP to HTTPS and uses a self-signed certificate, so the
    /// connection is always `https://`, and the certificate is only checked if `verify_ssl` is set.
    pub fn login(host: &str, username: &str, password: &str, verify_ssl: bool) -> Result<Self, Error> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().disable_verification(!verify_ssl).build())
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        let mut session = Self {
            agent,
            base: format!("https://{host}/api"),
            token: None,
        };
        let body = json!({"username": username, "password": password});
        let response = session.call(Method::Post, "/login", Some(&body))?;
        match response["data"]["token"].as_str() {
            Some(token) => {
                session.token = Some(token.to_owned());
                Ok(session)
            }
            None => Err(Error::Login(error_details(&response))),
        }
    }

    pub fn logout(mut self) {
        // Best effort: the session expires on its own anyway.
        let _ = self.call(Method::Post, "/logout", None);
        self.token = None;
    }
}

impl Api for Session {
    fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        let url = format!("{}{path}", self.base);
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let net = |e: ureq::Error| Error::Network(e.to_string());
        let mut response = match method {
            Method::Get => {
                let mut req = self.agent.get(&url);
                if let Some(a) = &auth {
                    req = req.header("Authorization", a);
                }
                req.call().map_err(net)?
            }
            Method::Post => {
                let mut req = self.agent.post(&url);
                if let Some(a) = &auth {
                    req = req.header("Authorization", a);
                }
                match body {
                    Some(b) => req
                        .header("Content-Type", "application/json")
                        .send(b.to_string())
                        .map_err(net)?,
                    None => req.send_empty().map_err(net)?,
                }
            }
        };
        let text = response.body_mut().read_to_string().map_err(net)?;
        serde_json::from_str(&text).map_err(|_| Error::Network("Antwort ist kein JSON (kein RutOS-Router?)".into()))
    }
}

/// Where and as whom to log in.
#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub username: String,
    pub verify_ssl: bool,
}

/// The result of a session plus what the router told about itself.
#[derive(Debug)]
pub struct Done<T> {
    pub value: T,
    pub mac: Option<String>,
    pub device_name: Option<String>,
}

/// Logs in, runs `action`, logs out. MAC and device name are read on the way; failing to read them
/// never blocks the action.
pub fn run_session<T>(
    target: &Target,
    password: &str,
    action: impl FnOnce(&dyn Api) -> Result<T, Error>,
) -> Result<Done<T>, Error> {
    let session = Session::login(&target.host, &target.username, password, target.verify_ssl)?;
    let (mac, device_name) = crate::ops::device_info(&session).unwrap_or_default();
    let value = action(&session);
    session.logout();
    Ok(Done {
        value: value?,
        mac,
        device_name,
    })
}

#[cfg(test)]
mod tests {
    use super::is_rutos_body;

    #[test]
    fn the_rutos_api_error_is_recognised() {
        assert!(is_rutos_body(
            r#"{"success":false,"errors":[{"code":122,"source":"Request","error":"Endpoint not specified"}]}"#
        ));
        assert!(is_rutos_body(
            "{ \"success\": false, \"errors\": [ { \"source\": \"Request\" } ] }"
        ));
        assert!(!is_rutos_body("<html><title>Router</title></html>"));
        assert!(!is_rutos_body(r#"{"success":true}"#));
    }
}
