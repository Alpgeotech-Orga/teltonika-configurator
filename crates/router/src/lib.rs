//! Talking to a RutOS router (REST API over HTTPS) and finding routers in the network.
//!
//! The operations in [`ops`] work on the [`Api`] trait, so tests run against a fake router.

pub mod client;
pub mod log;
pub mod ops;
pub mod scan;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// The router's JSON API: the response is returned as the device sends it, including the
/// `{"success": false, "errors": [...]}` envelope of a failed request.
pub trait Api {
    fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, Error>;
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The router could not be reached or sent something that is not JSON.
    #[error("Verbindung fehlgeschlagen: {0}")]
    Network(String),
    /// Wrong user name or password.
    #[error("Anmeldung fehlgeschlagen: {0}")]
    Login(String),
    /// The router refused a request.
    #[error("{action}: {details}")]
    Api { action: String, details: String },
    /// The tunnel name exists already; nothing was changed.
    #[error("Tunnel-Name '{0}' existiert bereits am Router — nichts wurde geändert.")]
    NameCollision(String),
    /// The scan range is invalid.
    #[error("{0}")]
    Scan(String),
    #[error(transparent)]
    Config(#[from] telco_core::wireguard::WgError),
}

/// The error messages of a failed response, or the response itself if it has none.
pub(crate) fn error_details(response: &Value) -> String {
    let messages: Vec<&str> = response["errors"]
        .as_array()
        .map(|a| a.iter().filter_map(|e| e["error"].as_str()).collect())
        .unwrap_or_default();
    if messages.is_empty() {
        response.to_string()
    } else {
        messages.join("; ")
    }
}
