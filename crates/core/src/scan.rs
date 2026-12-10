//! Pure helpers for finding Teltonika routers: address ranges and parsing of `arp`/`ipconfig` output.

use std::net::Ipv4Addr;

/// Teltonika's MAC prefixes (since 2023, and older), lower-case with `-`.
pub const TELTONIKA_OUI_PREFIXES: [&str; 2] = ["00-1e-42", "20-97-27"];
/// At most one /22.
pub const MAX_SCAN_HOSTS: usize = 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ScanError {
    #[error("Ungültige IP-Adresse: '{0}'")]
    BadIp(String),
    #[error("Ungültiger CIDR-Bereich: '{0}'")]
    BadCidr(String),
    #[error("End-IP muss größer oder gleich der Start-IP sein.")]
    Reversed,
    #[error("Bereich zu groß ({0} Adressen). Bitte maximal {MAX_SCAN_HOSTS} Adressen angeben.")]
    TooLarge(u64),
}

pub fn is_teltonika_mac(mac: &str) -> bool {
    let normalized = mac.to_ascii_lowercase().replace(':', "-");
    TELTONIKA_OUI_PREFIXES.iter().any(|p| normalized.starts_with(p))
}

pub fn parse_ip(text: &str) -> Result<Ipv4Addr, ScanError> {
    text.trim()
        .parse()
        .map_err(|_| ScanError::BadIp(text.trim().to_owned()))
}

/// Host addresses of a CIDR block (without network and broadcast address, except for /31 and /32).
pub fn cidr_hosts(cidr: &str) -> Result<Vec<Ipv4Addr>, ScanError> {
    let bad = || ScanError::BadCidr(cidr.to_owned());
    let (ip, prefix) = cidr.trim().split_once('/').ok_or_else(bad)?;
    let ip = u32::from(ip.parse::<Ipv4Addr>().map_err(|_| bad())?);
    let prefix: u32 = prefix.parse().map_err(|_| bad())?;
    if prefix > 32 {
        return Err(bad());
    }
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let (net, bcast) = (ip & mask, ip | !mask);
    let (first, last) = if prefix >= 31 {
        (net, bcast)
    } else {
        (net + 1, bcast - 1)
    };
    Ok((first..=last).map(Ipv4Addr::from).collect())
}

/// First and last host of `cidr`, shortened to [`MAX_SCAN_HOSTS`] (to prefill the range fields).
pub fn suggested_range(cidr: &str) -> Result<(Ipv4Addr, Ipv4Addr), ScanError> {
    let hosts = cidr_hosts(cidr)?;
    let hosts = &hosts[..hosts.len().min(MAX_SCAN_HOSTS)];
    Ok((hosts[0], hosts[hosts.len() - 1]))
}

/// What to scan, as typed by the user: a CIDR block (`10.0.0.0/24`), a single IP (`10.0.0.3`) or a
/// range (`10.0.0.1-50` or `10.0.0.1-10.0.1.20`).
pub fn parse_target(text: &str) -> Result<Vec<Ipv4Addr>, ScanError> {
    let text = text.trim();
    if let Some((_, prefix)) = text.split_once('/') {
        // Reject huge blocks before allocating them.
        if let Ok(p @ 0..=32) = prefix.trim().parse::<u32>() {
            let count = 1u64 << (32 - p);
            if count > MAX_SCAN_HOSTS as u64 + 2 {
                return Err(ScanError::TooLarge(count));
            }
        }
        return cidr_hosts(text);
    }
    let Some((first, last)) = text.split_once('-') else {
        return Ok(vec![parse_ip(text)?]);
    };
    let first = parse_ip(first)?;
    let last = last.trim();
    // `10.0.0.1-50` shortens the last octet only.
    let last = match last.parse::<u8>() {
        Ok(octet) => {
            let o = first.octets();
            Ipv4Addr::new(o[0], o[1], o[2], octet)
        }
        Err(_) => parse_ip(last)?,
    };
    range_hosts(first, last)
}

fn range_hosts(first: Ipv4Addr, last: Ipv4Addr) -> Result<Vec<Ipv4Addr>, ScanError> {
    let (s, e) = (u32::from(first), u32::from(last));
    if e < s {
        return Err(ScanError::Reversed);
    }
    let count = u64::from(e) - u64::from(s) + 1;
    if count > MAX_SCAN_HOSTS as u64 {
        return Err(ScanError::TooLarge(count));
    }
    Ok((s..=e).map(Ipv4Addr::from).collect())
}

/// Hosts to scan. An empty `end` means `start` is a [`parse_target`] expression; otherwise `start`
/// and `end` are the two ends of a range.
pub fn hosts_in_range(start: &str, end: &str) -> Result<Vec<Ipv4Addr>, ScanError> {
    if end.trim().is_empty() {
        return parse_target(start);
    }
    range_hosts(parse_ip(start)?, parse_ip(end)?)
}

/// `(ip, mac)` pairs from `arp -a` (Windows) or `arp -an` (Linux/macOS); MACs lower-case with `-`.
pub fn parse_arp(output: &str) -> Vec<(Ipv4Addr, String)> {
    let mut found = Vec::new();
    for line in output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let ip = tokens
            .iter()
            .find_map(|t| t.trim_matches(['(', ')']).parse::<Ipv4Addr>().ok());
        let mac = tokens.iter().find(|t| is_mac(t));
        if let (Some(ip), Some(mac)) = (ip, mac) {
            found.push((ip, mac.to_ascii_lowercase().replace(':', "-")));
        }
    }
    found
}

fn is_mac(token: &str) -> bool {
    let parts: Vec<&str> = token.split(['-', ':']).collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Own IPv4 subnets from `ipconfig` output (English or German), as /N CIDR strings, without loopback.
/// Link-local addresses get a /24 around them: Windows reports /16 for them, far over the host limit.
pub fn parse_ipconfig(output: &str) -> Vec<String> {
    let mut subnets: Vec<String> = Vec::new();
    for block in output.replace("\r\n", "\n").split("\n\n") {
        let (mut ip, mut mask) = (None, None);
        for line in block.lines() {
            let lower = line.to_lowercase();
            let Some((_, value)) = line.rsplit_once(':') else {
                continue;
            };
            let value = value.trim().split('(').next().unwrap_or("").trim();
            if lower.contains("ipv4") {
                ip = value.parse::<Ipv4Addr>().ok();
            } else if lower.contains("subnet mask") || lower.contains("subnetzmaske") {
                mask = value.parse::<Ipv4Addr>().ok();
            }
        }
        let (Some(ip), Some(mask)) = (ip, mask) else { continue };
        if ip.is_loopback() {
            continue;
        }
        let prefix = if ip.octets()[..2] == [169, 254] {
            24
        } else {
            u32::from(mask).leading_ones()
        };
        let net = u32::from(ip) & if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
        let cidr = format!("{}/{prefix}", Ipv4Addr::from(net));
        if !subnets.contains(&cidr) {
            subnets.push(cidr);
        }
    }
    subnets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oui_matches_both_prefixes_in_any_notation() {
        assert!(is_teltonika_mac("20:97:27:AA:BB:CC"));
        assert!(is_teltonika_mac("00-1e-42-01-02-03"));
        assert!(!is_teltonika_mac("aa-bb-cc-00-11-22"));
    }

    #[test]
    fn cidr_hosts_skip_network_and_broadcast() {
        let hosts = cidr_hosts("192.168.1.0/24").unwrap();
        assert_eq!(
            (hosts.len(), hosts[0], hosts[253]),
            (254, Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(192, 168, 1, 254))
        );
        assert_eq!(cidr_hosts("10.0.0.5/32").unwrap().len(), 1);
        assert!(cidr_hosts("10.0.0.0/33").is_err());
        assert!(cidr_hosts("nonsense").is_err());
    }

    #[test]
    fn suggested_range_is_capped() {
        let (s, e) = suggested_range("10.0.0.0/16").unwrap();
        assert_eq!(s, Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(e, Ipv4Addr::new(10, 0, 4, 0));
    }

    #[test]
    fn ranges_are_validated() {
        assert_eq!(hosts_in_range("10.0.0.1", "10.0.0.3").unwrap().len(), 3);
        assert_eq!(hosts_in_range("10.0.0.3", "10.0.0.1"), Err(ScanError::Reversed));
        assert!(matches!(
            hosts_in_range("10.0.0.0", "10.0.8.0"),
            Err(ScanError::TooLarge(_))
        ));
        assert!(matches!(hosts_in_range("x", "10.0.0.1"), Err(ScanError::BadIp(_))));
        assert_eq!(hosts_in_range("10.0.0.3/24", "").unwrap().len(), 254);
        assert_eq!(parse_target("10.0.0.1-50").unwrap().len(), 50);
        assert_eq!(parse_target(" 10.0.0.250 - 10.0.1.2 ").unwrap().len(), 9);
        assert_eq!(parse_target("10.0.0.9").unwrap(), vec![Ipv4Addr::new(10, 0, 0, 9)]);
        assert_eq!(parse_target("10.0.0.9-3"), Err(ScanError::Reversed));
        assert!(parse_target("10.0.0.1-").is_err());
        assert!(parse_target("").is_err());
        assert_eq!(
            hosts_in_range("10.0.0.3", "").unwrap(),
            vec![Ipv4Addr::new(10, 0, 0, 3)]
        );
        assert!(matches!(hosts_in_range("10.0.0.0/8", ""), Err(ScanError::TooLarge(_))));
    }

    #[test]
    fn arp_output_of_windows_and_unix_is_parsed() {
        let win = "Interface: 192.168.1.5 --- 0x4\n  Internet Address      Physical Address      Type\n  192.168.1.1           20-97-27-aa-bb-cc     dynamic\n";
        assert_eq!(
            parse_arp(win),
            vec![(Ipv4Addr::new(192, 168, 1, 1), "20-97-27-aa-bb-cc".to_owned())]
        );
        let unix = "? (192.168.1.1) at 20:97:27:AA:BB:CC on en0 ifscope [ethernet]\n";
        assert_eq!(parse_arp(unix)[0].1, "20-97-27-aa-bb-cc");
    }

    #[test]
    fn ipconfig_gives_subnets_and_handles_link_local() {
        let out = "Ethernet adapter Ethernet:\r\n\r\n   IPv4 Address. . . . . . . . . . . : 192.168.50.23\r\n   Subnet Mask . . . . . . . . . . . : 255.255.255.0\r\n\r\nEthernet adapter Direkt:\r\n\r\n   IPv4-Adresse  . . . . . . . . . . : 169.254.7.9(Bevorzugt)\r\n   Subnetzmaske  . . . . . . . . . . : 255.255.0.0\r\n";
        assert_eq!(parse_ipconfig(out), vec!["192.168.50.0/24", "169.254.7.0/24"]);
    }
}
