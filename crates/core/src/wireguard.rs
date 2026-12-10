//! WireGuard `.conf` (wg-quick format) parsing and the RutOS payloads built from it.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// RutOS stores the interface as a UCI section, whose name may be at most 8 characters long.
pub const MAX_INTERFACE_ID_LENGTH: usize = 8;

/// One `[Interface]` or `[Peer]` block. Keys are lower-case (`privatekey`, `allowedips`, …).
pub type Block = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgConf {
    pub interface: Block,
    pub peers: Vec<Block>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WgError {
    #[error("Keine [Interface]-Sektion mit PrivateKey in der Datei gefunden.")]
    NoInterface,
    #[error("Keine [Peer]-Sektion in der Datei gefunden.")]
    NoPeer,
    #[error("Ein [Peer]-Block hat keinen PublicKey.")]
    NoPublicKey,
    #[error("Der Name darf nicht leer sein.")]
    EmptyName,
    #[error("Name '{0}' darf nur Buchstaben, Ziffern und _ enthalten.")]
    BadChars(String),
    #[error(
        "Interface-Name '{0}' ist zu lang ({1} Zeichen). RutOS erlaubt maximal {MAX_INTERFACE_ID_LENGTH} Zeichen (z.B. 'wg0')."
    )]
    TooLong(String, usize),
}

/// Checks a tunnel name against what RutOS accepts.
pub fn validate_interface_name(name: &str) -> Result<(), WgError> {
    if name.is_empty() {
        return Err(WgError::EmptyName);
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(WgError::BadChars(name.to_owned()));
    }
    let len = name.chars().count();
    if len > MAX_INTERFACE_ID_LENGTH {
        return Err(WgError::TooLong(name.to_owned(), len));
    }
    Ok(())
}

pub fn parse_conf(text: &str) -> Result<WgConf, WgError> {
    let mut interface = Block::new();
    let mut peers: Vec<Block> = Vec::new();
    // None = before any section, Some(None) = [Interface], Some(Some(i)) = peer i.
    let mut current: Option<Option<usize>> = None;

    for raw in text.lines() {
        let line = raw.split(['#', ';']).next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.eq_ignore_ascii_case("[interface]") {
            current = Some(None);
            continue;
        }
        if line.eq_ignore_ascii_case("[peer]") {
            peers.push(Block::new());
            current = Some(Some(peers.len() - 1));
            continue;
        }
        let (Some(section), Some((key, value))) = (current, line.split_once('=')) else {
            continue;
        };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim().to_owned());
        match section {
            None => interface.insert(key, value),
            Some(i) => peers[i].insert(key, value),
        };
    }

    if interface.get("privatekey").is_none_or(String::is_empty) {
        return Err(WgError::NoInterface);
    }
    if peers.is_empty() {
        return Err(WgError::NoPeer);
    }
    Ok(WgConf { interface, peers })
}

fn split_list(value: Option<&String>) -> Vec<String> {
    value
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn build_interface_payload(name: &str, interface: &Block) -> Value {
    let mut payload = json!({
        "private_key": interface.get("privatekey").cloned().unwrap_or_default(),
        "addresses": split_list(interface.get("address")),
        "enabled": "1",
        "id": name,
    });
    if let Some(port) = interface.get("listenport").filter(|p| !p.is_empty()) {
        payload["listen_port"] = json!(port);
    }
    if interface.get("dns").is_some_and(|d| !d.is_empty()) {
        payload["dns"] = json!(split_list(interface.get("dns")));
    }
    payload
}

pub fn build_peer_payload(peer: &Block, peer_id: &str) -> Result<Value, WgError> {
    let public_key = peer
        .get("publickey")
        .filter(|k| !k.is_empty())
        .ok_or(WgError::NoPublicKey)?;
    let mut payload = json!({
        "id": peer_id,
        "public_key": public_key,
        "allowed_ips": split_list(peer.get("allowedips")),
        // Like wg-quick: traffic to AllowedIPs is routed through the tunnel.
        "route_allowed_ips": "1",
    });
    if let Some(v) = peer.get("presharedkey").filter(|v| !v.is_empty()) {
        payload["preshared_key"] = json!(v);
    }
    if let Some(v) = peer.get("persistentkeepalive").filter(|v| !v.is_empty()) {
        payload["persistent_keepalive"] = json!(v);
    }
    if let Some(endpoint) = peer.get("endpoint").filter(|v| !v.is_empty()) {
        match endpoint.rsplit_once(':') {
            Some((host, port)) => {
                payload["endpoint_host"] = json!(if host.is_empty() { endpoint.as_str() } else { host });
                if !port.is_empty() {
                    payload["endpoint_port"] = json!(port);
                }
            }
            None => payload["endpoint_host"] = json!(endpoint),
        }
    }
    Ok(payload)
}

/// The id of peer `index` (1-based) of `count`: the plain name for one peer, `name_1`, `name_2` … otherwise.
pub fn peer_id(base: &str, index: usize, count: usize) -> String {
    if count == 1 {
        base.to_owned()
    } else {
        format!("{base}_{index}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "[Interface]\nPrivateKey = abc=\nAddress = 10.0.0.2/32, fd00::2/128 # c\nListenPort = 51820\nDNS = 1.1.1.1\n\n[Peer]\nPublicKey = pub=\nAllowedIPs = 0.0.0.0/0\nEndpoint = vpn.example.com:51820\nPersistentKeepalive = 25\n";

    #[test]
    fn parses_interface_and_peers() {
        let conf = parse_conf(CONF).unwrap();
        assert_eq!(conf.interface["privatekey"], "abc=");
        assert_eq!(conf.peers.len(), 1);
        assert_eq!(conf.peers[0]["endpoint"], "vpn.example.com:51820");
    }

    #[test]
    fn keys_are_case_insensitive() {
        let conf = parse_conf("[interface]\nprivatekey=x\n[PEER]\npublickey=y\n").unwrap();
        assert_eq!(conf.interface["privatekey"], "x");
        assert_eq!(conf.peers[0]["publickey"], "y");
    }

    #[test]
    fn missing_sections_are_errors() {
        assert_eq!(parse_conf("[Peer]\nPublicKey=a"), Err(WgError::NoInterface));
        assert_eq!(parse_conf("[Interface]\nPrivateKey=a"), Err(WgError::NoPeer));
    }

    #[test]
    fn interface_payload_has_lists_and_optional_fields() {
        let conf = parse_conf(CONF).unwrap();
        let p = build_interface_payload("wg0", &conf.interface);
        assert_eq!(p["addresses"], json!(["10.0.0.2/32", "fd00::2/128"]));
        assert_eq!(p["listen_port"], "51820");
        assert_eq!(p["dns"], json!(["1.1.1.1"]));
        assert_eq!(p["id"], "wg0");
    }

    #[test]
    fn peer_payload_splits_the_endpoint() {
        let conf = parse_conf(CONF).unwrap();
        let p = build_peer_payload(&conf.peers[0], "Cloud").unwrap();
        assert_eq!(p["endpoint_host"], "vpn.example.com");
        assert_eq!(p["endpoint_port"], "51820");
        assert_eq!(p["persistent_keepalive"], "25");
        assert_eq!(p["route_allowed_ips"], "1");
    }

    #[test]
    fn peer_without_public_key_is_rejected() {
        assert_eq!(build_peer_payload(&Block::new(), "x"), Err(WgError::NoPublicKey));
    }

    #[test]
    fn names_are_validated() {
        assert!(validate_interface_name("Station").is_ok());
        assert_eq!(validate_interface_name(""), Err(WgError::EmptyName));
        assert!(matches!(
            validate_interface_name("neunzeichen"),
            Err(WgError::TooLong(..))
        ));
        assert!(matches!(validate_interface_name("a-b"), Err(WgError::BadChars(_))));
    }

    #[test]
    fn peer_ids_are_numbered_only_for_several_peers() {
        assert_eq!(peer_id("Cloud", 1, 1), "Cloud");
        assert_eq!(peer_id("Cloud", 2, 3), "Cloud_2");
    }
}
