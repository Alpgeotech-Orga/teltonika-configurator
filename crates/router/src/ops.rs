//! What TelCo does on a router.

use serde_json::{Value, json};
use telco_core::wireguard::{WgConf, build_interface_payload, build_peer_payload, peer_id, validate_interface_name};

use crate::{Api, Error, Method, error_details};

/// `(mac, device_name)`, e.g. `("20:97:27:aa:bb:cc", "RUT260")`. The endpoint is not in the
/// official RutOS API documentation.
pub fn device_info(api: &dyn Api) -> Result<(Option<String>, Option<String>), Error> {
    let response = api.call(Method::Get, "/system/device/status", None)?;
    let data = &response["data"];
    let name = data["static"]["device_name"].as_str().map(str::to_owned);
    let mac = data["mnfinfo"]["mac"].as_str().filter(|m| !m.is_empty()).map(|raw| {
        raw.as_bytes()
            .chunks(2)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join(":")
    });
    Ok((mac, name))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Firmware {
    pub version: String,
    pub build_date: String,
    pub kernel: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub up: bool,
    pub proto: String,
    pub kind: String,
    pub ips: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WgPeer {
    pub id: String,
    pub allowed_ips: Vec<String>,
    pub endpoint: String,
}

/// Configured WireGuard interface. RutOS' REST API has no tunnel status (no handshake time), so
/// this is configuration only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WgInterface {
    pub id: String,
    pub enabled: bool,
    pub addresses: Vec<String>,
    pub listen_port: String,
    pub peers: Vec<WgPeer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub firmware: Firmware,
    pub interfaces: Vec<Interface>,
    pub wireguard: Vec<WgInterface>,
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(text).collect()).unwrap_or_default()
}

/// GET that must succeed.
fn get(api: &dyn Api, action: &str, path: &str) -> Result<Value, Error> {
    let response = api.call(Method::Get, path, None)?;
    require_success(&response, action)?;
    Ok(response)
}

fn require_success(response: &Value, action: &str) -> Result<(), Error> {
    if response["success"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(Error::Api {
            action: action.to_owned(),
            details: error_details(response),
        })
    }
}

pub fn fetch_status(api: &dyn Api) -> Result<Status, Error> {
    let fw = get(api, "Firmware abfragen", "/firmware/device/status")?;
    let ifaces = get(api, "Interfaces abfragen", "/interfaces/status")?;
    let fw = &fw["data"];

    let interfaces = ifaces["data"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|e| Interface {
                    name: [&e["name"], &e["id"]]
                        .iter()
                        .map(|v| text(v))
                        .find(|s| !s.is_empty())
                        .unwrap_or_default(),
                    up: e["up"].as_bool().unwrap_or(false),
                    proto: text(&e["proto"]),
                    kind: text(&e["typename"]),
                    ips: strings(&e["ipaddrs"]),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(Status {
        firmware: Firmware {
            version: text(&fw["version"]),
            build_date: text(&fw["build_date"]),
            kernel: text(&fw["kernel_version"]),
        },
        interfaces,
        wireguard: wireguard_config(api)?,
    })
}

fn wireguard_config(api: &dyn Api) -> Result<Vec<WgInterface>, Error> {
    let config = get(api, "WireGuard-Konfiguration abfragen", "/wireguard/config")?;
    let mut result = Vec::new();
    for entry in config["data"].as_array().into_iter().flatten() {
        let id = text(&entry["id"]);
        let peers = get(
            api,
            "WireGuard-Peers abfragen",
            &format!("/wireguard/{id}/peers/config"),
        )?;
        result.push(WgInterface {
            enabled: text(&entry["enabled"]) == "1",
            addresses: strings(&entry["addresses"]),
            listen_port: text(&entry["listen_port"]),
            peers: peers["data"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| WgPeer {
                    id: text(&p["id"]),
                    allowed_ips: strings(&p["allowed_ips"]),
                    endpoint: match text(&p["endpoint_host"]) {
                        host if host.is_empty() => String::new(),
                        host => format!("{host}:{}", text(&p["endpoint_port"])),
                    },
                })
                .collect(),
            id,
        });
    }
    Ok(result)
}

/// Creates interface `name` with the peers of `conf` (named `peer_base`, `peer_base_1`, …).
/// An existing tunnel with that name is never overwritten: the call fails before changing anything.
pub fn import_wireguard(api: &dyn Api, name: &str, conf: &WgConf, peer_base: &str) -> Result<(), Error> {
    validate_interface_name(name)?;
    validate_interface_name(peer_base).or_else(|e| if peer_base.len() > 8 { Ok(()) } else { Err(e) })?;
    // Build everything first so a bad peer block fails before anything is created.
    let interface = build_interface_payload(name, &conf.interface);
    let count = conf.peers.len();
    let peers = conf
        .peers
        .iter()
        .enumerate()
        .map(|(i, p)| build_peer_payload(p, &peer_id(peer_base, i + 1, count)))
        .collect::<Result<Vec<_>, _>>()?;

    let existing = get(api, "WireGuard-Konfiguration abfragen", "/wireguard/config")?;
    if existing["data"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|e| e["id"].as_str() == Some(name))
    {
        return Err(Error::NameCollision(name.to_owned()));
    }

    let response = api.call(Method::Post, "/wireguard/config", Some(&json!({ "data": interface })))?;
    require_success(&response, &format!("Interface '{name}' anlegen"))?;
    let id = response["data"]["id"].as_str().unwrap_or(name).to_owned();

    for (i, payload) in peers.iter().enumerate() {
        let response = api.call(
            Method::Post,
            &format!("/wireguard/{id}/peers/config"),
            Some(&json!({ "data": payload })),
        )?;
        require_success(&response, &format!("Peer {}/{count} anlegen", i + 1))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use telco_core::wireguard::parse_conf;

    use super::*;

    /// Answers from a table of (method, path) and records every call.
    struct Fake {
        routes: Vec<(Method, &'static str, Value)>,
        calls: RefCell<Vec<(Method, String, Option<Value>)>>,
    }

    impl Api for Fake {
        fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, Error> {
            self.calls.borrow_mut().push((method, path.to_owned(), body.cloned()));
            self.routes
                .iter()
                .find(|(m, p, _)| *m == method && *p == path)
                .map(|(_, _, v)| v.clone())
                .ok_or_else(|| Error::Network(format!("no route {path}")))
        }
    }

    fn fake(routes: Vec<(Method, &'static str, Value)>) -> Fake {
        Fake {
            routes,
            calls: RefCell::default(),
        }
    }

    const CONF: &str = "[Interface]\nPrivateKey=k\nAddress=10.0.0.2/32\n[Peer]\nPublicKey=p\nAllowedIPs=0.0.0.0/0\n[Peer]\nPublicKey=q\nAllowedIPs=10.1.0.0/16\n";

    #[test]
    fn device_info_formats_the_mac() {
        let api = fake(vec![(
            Method::Get,
            "/system/device/status",
            json!({"data": {"static": {"device_name": "RUT260"}, "mnfinfo": {"mac": "209727AABBCC"}}}),
        )]);
        let (mac, name) = device_info(&api).unwrap();
        assert_eq!(mac.as_deref(), Some("20:97:27:AA:BB:CC"));
        assert_eq!(name.as_deref(), Some("RUT260"));
    }

    #[test]
    fn import_creates_the_interface_and_numbered_peers() {
        let ok = json!({"success": true, "data": {"id": "Station"}});
        let api = fake(vec![
            (Method::Get, "/wireguard/config", json!({"success": true, "data": []})),
            (Method::Post, "/wireguard/config", ok.clone()),
            (Method::Post, "/wireguard/Station/peers/config", ok),
        ]);
        import_wireguard(&api, "Station", &parse_conf(CONF).unwrap(), "Cloud").unwrap();
        let calls = api.calls.borrow();
        let peers: Vec<_> = calls.iter().filter(|c| c.1.ends_with("peers/config")).collect();
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[1].2.as_ref().unwrap()["data"]["id"], "Cloud_2");
    }

    #[test]
    fn an_existing_name_is_never_overwritten() {
        let api = fake(vec![(
            Method::Get,
            "/wireguard/config",
            json!({"success": true, "data": [{"id": "Station"}]}),
        )]);
        let err = import_wireguard(&api, "Station", &parse_conf(CONF).unwrap(), "Cloud").unwrap_err();
        assert!(matches!(err, Error::NameCollision(_)));
        assert!(
            api.calls.borrow().iter().all(|c| c.0 == Method::Get),
            "nothing was written"
        );
    }

    #[test]
    fn a_refused_request_reports_the_router_message() {
        let api = fake(vec![
            (Method::Get, "/wireguard/config", json!({"success": true, "data": []})),
            (
                Method::Post,
                "/wireguard/config",
                json!({"success": false, "errors": [{"error": "kaputt"}]}),
            ),
        ]);
        let err = import_wireguard(&api, "Station", &parse_conf(CONF).unwrap(), "Cloud").unwrap_err();
        assert!(err.to_string().contains("kaputt"), "{err}");
    }

    #[test]
    fn status_collects_firmware_interfaces_and_wireguard() {
        let api = fake(vec![
            (
                Method::Get,
                "/firmware/device/status",
                json!({"success": true, "data": {"version": "7.1", "kernel_version": "5.4"}}),
            ),
            (
                Method::Get,
                "/interfaces/status",
                json!({"success": true, "data": [{"id": "wan", "up": true, "ipaddrs": ["1.2.3.4/24"]}]}),
            ),
            (
                Method::Get,
                "/wireguard/config",
                json!({"success": true, "data": [{"id": "wg0", "enabled": "1", "addresses": ["10.0.0.2/32"]}]}),
            ),
            (
                Method::Get,
                "/wireguard/wg0/peers/config",
                json!({"success": true, "data": [{"id": "Cloud", "endpoint_host": "h", "endpoint_port": "51820", "allowed_ips": ["0.0.0.0/0"]}]}),
            ),
        ]);
        let s = fetch_status(&api).unwrap();
        assert_eq!(s.firmware.version, "7.1");
        assert_eq!((s.interfaces[0].name.as_str(), s.interfaces[0].up), ("wan", true));
        assert!(s.wireguard[0].enabled);
        assert_eq!(s.wireguard[0].peers[0].endpoint, "h:51820");
    }
}
