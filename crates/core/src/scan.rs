//! Pure helpers for finding Teltonika routers: address ranges and parsing of `arp`/`ipconfig` output.

use std::net::Ipv4Addr;

/// Teltonika's MAC prefixes (since 2023, and older), lower-case with `-`.
pub const TELTONIKA_OUI_PREFIXES: [&str; 2] = ["00-1e-42", "20-97-27"];
/// At most one /22.
/// How many addresses one scan covers unless the user raises or lowers the limit.
pub const DEFAULT_SCAN_LIMIT: usize = 1024;
/// The largest limit that can be entered (a /16).
pub const MAX_SCAN_LIMIT: usize = 65_536;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ScanError {
    #[error("Ungültige IP-Adresse: '{0}'")]
    BadIp(String),
    #[error("Ungültiger CIDR-Bereich: '{0}'")]
    BadCidr(String),
    #[error("End-IP muss größer oder gleich der Start-IP sein.")]
    Reversed,
    #[error("Bereich zu groß ({0} Adressen, Limit {1}). Das Limit lässt sich im Feld \"Limit\" ändern.")]
    TooLarge(u64, usize),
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

/// First and last host of `cidr`, shortened to `limit` addresses (to prefill the range field).
pub fn suggested_range(cidr: &str, limit: usize) -> Result<(Ipv4Addr, Ipv4Addr), ScanError> {
    let hosts = cidr_hosts(cidr)?;
    let hosts = &hosts[..hosts.len().min(limit.max(1))];
    Ok((hosts[0], hosts[hosts.len() - 1]))
}

/// What to scan, as typed by the user: a CIDR block (`10.0.0.0/24`), a range (`10.0.0.1-50` or
/// `10.0.0.1-10.0.1.20`) or a start address (`10.0.0.3`), which stands for `limit` addresses from
/// there on.
pub fn parse_target(text: &str, limit: usize) -> Result<Vec<Ipv4Addr>, ScanError> {
    let text = text.trim();
    if let Some((_, prefix)) = text.split_once('/') {
        // Reject huge blocks before allocating them.
        if let Ok(p @ 0..=32) = prefix.trim().parse::<u32>() {
            let count = 1u64 << (32 - p);
            if count > limit as u64 + 2 {
                return Err(ScanError::TooLarge(count, limit));
            }
        }
        return cidr_hosts(text);
    }
    let Some((first, last)) = text.split_once('-') else {
        // A bare address is where to start: scan `limit` addresses upwards (a limit of 1 is just it).
        let first = parse_ip(text)?;
        let last = u32::from(first).saturating_add(limit.saturating_sub(1).try_into().unwrap_or(u32::MAX));
        return range_hosts(first, Ipv4Addr::from(last), limit);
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
    range_hosts(first, last, limit)
}

fn range_hosts(first: Ipv4Addr, last: Ipv4Addr, limit: usize) -> Result<Vec<Ipv4Addr>, ScanError> {
    let (s, e) = (u32::from(first), u32::from(last));
    if e < s {
        return Err(ScanError::Reversed);
    }
    let count = u64::from(e) - u64::from(s) + 1;
    if count > limit as u64 {
        return Err(ScanError::TooLarge(count, limit));
    }
    Ok((s..=e).map(Ipv4Addr::from).collect())
}

/// A one-line summary of what [`parse_target`] makes of `text`, shown to the user while typing:
/// the network a CIDR block stands for, the first and last address and how many there are.
pub fn describe_target(text: &str, limit: usize) -> Result<String, ScanError> {
    let hosts = parse_target(text, limit)?;
    let (first, last) = (hosts[0], hosts[hosts.len() - 1]);
    let count = hosts.len();
    let range = if count == 1 {
        format!("{first} (1 Adresse)")
    } else {
        format!("{first} – {last} ({count} Adressen)")
    };
    let Some((ip, prefix)) = text.trim().split_once('/') else {
        let from_start = !text.contains('-') && count > 1;
        return Ok(if from_start {
            format!("{range}, ab der Start-IP aufwärts")
        } else {
            range
        });
    };
    // `parse_target` has validated both parts.
    let (ip, prefix) = (u32::from(parse_ip(ip)?), prefix.trim().parse::<u32>().unwrap_or(32));
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    Ok(format!("Netz {}/{prefix}: {range}", Ipv4Addr::from(ip & mask)))
}

/// Hosts to scan. An empty `end` means `start` is a [`parse_target`] expression; otherwise `start`
/// and `end` are the two ends of a range.
pub fn hosts_in_range(start: &str, end: &str, limit: usize) -> Result<Vec<Ipv4Addr>, ScanError> {
    if end.trim().is_empty() {
        return parse_target(start, limit);
    }
    range_hosts(parse_ip(start)?, parse_ip(end)?, limit)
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

/// Directly reachable networks from `route print -4` (Windows): the on-link routes, which include the
/// networks behind a VPN tunnel (whose own address is a /32 and so invisible in `ipconfig`).
/// A network too big to scan (more than [`DEFAULT_SCAN_LIMIT`] hosts) is replaced by the /24 around the interface address.
pub fn parse_routes(output: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let [dest, mask, gateway, iface, _metric] = tokens[..] else {
            continue;
        };
        let (Ok(dest), Ok(mask), Ok(iface)) = (
            dest.parse::<Ipv4Addr>(),
            mask.parse::<Ipv4Addr>(),
            iface.parse::<Ipv4Addr>(),
        ) else {
            continue;
        };
        let bits = u32::from(mask);
        let o = dest.octets();
        let usable = gateway.eq_ignore_ascii_case("on-link")
            && bits.leading_ones() + bits.trailing_zeros() == 32 // a real prefix
            && bits != u32::MAX // not a single host
            && bits != 0
            && o[0] != 0
            && o[0] != 127
            && o[0] < 224
            && !(o[0] == 169 && o[1] == 254);
        if !usable {
            continue;
        }
        let prefix = bits.leading_ones();
        let cidr = if prefix >= 22 {
            format!("{dest}/{prefix}")
        } else {
            let i = iface.octets();
            format!("{}.{}.{}.0/24", i[0], i[1], i[2])
        };
        if !found.contains(&cidr) {
            found.push(cidr);
        }
    }
    found
}

/// Whether the CIDR block `outer` contains the whole block `inner` (both as `a.b.c.d/n`).
pub fn covers(outer: &str, inner: &str) -> bool {
    let parse = |text: &str| -> Option<(u32, u32)> {
        let (ip, prefix) = text.split_once('/')?;
        let (ip, prefix) = (u32::from(ip.parse::<Ipv4Addr>().ok()?), prefix.parse::<u32>().ok()?);
        (prefix <= 32).then_some((ip, prefix))
    };
    let (Some((o_ip, o_len)), Some((i_ip, i_len))) = (parse(outer), parse(inner)) else {
        return false;
    };
    let mask = if o_len == 0 { 0 } else { u32::MAX << (32 - o_len) };
    o_len <= i_len && (o_ip & mask) == (i_ip & mask)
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
    fn routes_give_the_networks_behind_a_tunnel() {
        let table = "\
          10.111.0.0      255.255.0.0         On-link        10.111.3.3      5
          10.111.3.3  255.255.255.255         On-link        10.111.3.3    261
      10.111.255.255  255.255.255.255         On-link        10.111.3.3    261
        127.0.0.0        255.0.0.0         On-link         127.0.0.1    331
      172.21.16.0    255.255.240.0         On-link       172.21.16.1   5256
      192.168.1.0    255.255.255.0         On-link        10.111.3.3      5
    192.168.178.0    255.255.255.0         On-link    192.168.178.77    291
        224.0.0.0        240.0.0.0         On-link    192.168.178.77    291
          0.0.0.0          0.0.0.0      192.168.178.1  192.168.178.77     50
";
        assert_eq!(
            parse_routes(table),
            ["10.111.3.0/24", "172.21.16.0/24", "192.168.1.0/24", "192.168.178.0/24"]
        );
    }

    #[test]
    fn typing_a_block_explains_the_network() {
        let d = |t: &str| describe_target(t, DEFAULT_SCAN_LIMIT);
        assert_eq!(
            d("10.111.4.20/24").unwrap(),
            "Netz 10.111.4.0/24: 10.111.4.1 – 10.111.4.254 (254 Adressen)"
        );
        assert_eq!(d("10.0.0.7/32").unwrap(), "Netz 10.0.0.7/32: 10.0.0.7 (1 Adresse)");
        assert_eq!(d("10.0.0.1-50").unwrap(), "10.0.0.1 – 10.0.0.50 (50 Adressen)");
        assert_eq!(describe_target("10.0.0.9", 1).unwrap(), "10.0.0.9 (1 Adresse)");
        assert_eq!(
            describe_target("10.0.0.9", 5).unwrap(),
            "10.0.0.9 – 10.0.0.13 (5 Adressen), ab der Start-IP aufwärts"
        );
        assert!(matches!(d("10.111.0.0/16"), Err(ScanError::TooLarge(..))));
        assert!(d("nonsense").is_err());
    }

    #[test]
    fn a_start_address_scans_upwards_by_the_limit() {
        let hosts = parse_target("10.111.4.20", 1024).unwrap();
        assert_eq!(hosts.len(), 1024);
        assert_eq!(hosts[0], Ipv4Addr::new(10, 111, 4, 20));
        assert_eq!(hosts[1023], Ipv4Addr::new(10, 111, 8, 19));
        assert_eq!(parse_target("10.0.0.250", 10).unwrap().len(), 10);
        // The top of the address space ends the range instead of wrapping around.
        assert_eq!(parse_target("255.255.255.250", 100).unwrap().len(), 6);
    }

    #[test]
    fn a_block_covers_its_parts_only() {
        assert!(covers("172.21.16.0/20", "172.21.16.0/24"));
        assert!(covers("10.0.0.0/24", "10.0.0.0/24"));
        assert!(!covers("172.21.16.0/24", "172.21.16.0/20"));
        assert!(!covers("10.0.0.0/24", "10.0.1.0/24"));
        assert!(!covers("nonsense", "10.0.0.0/24"));
    }

    #[test]
    fn suggested_range_is_capped() {
        let (s, e) = suggested_range("10.0.0.0/16", DEFAULT_SCAN_LIMIT).unwrap();
        assert_eq!(s, Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(e, Ipv4Addr::new(10, 0, 4, 0));
    }

    #[test]
    fn ranges_are_validated() {
        assert_eq!(
            hosts_in_range("10.0.0.1", "10.0.0.3", DEFAULT_SCAN_LIMIT)
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            hosts_in_range("10.0.0.3", "10.0.0.1", DEFAULT_SCAN_LIMIT),
            Err(ScanError::Reversed)
        );
        assert!(matches!(
            hosts_in_range("10.0.0.0", "10.0.8.0", DEFAULT_SCAN_LIMIT),
            Err(ScanError::TooLarge(..))
        ));
        assert!(matches!(
            hosts_in_range("x", "10.0.0.1", DEFAULT_SCAN_LIMIT),
            Err(ScanError::BadIp(_))
        ));
        assert_eq!(
            hosts_in_range("10.0.0.3/24", "", DEFAULT_SCAN_LIMIT).unwrap().len(),
            254
        );
        assert_eq!(parse_target("10.0.0.1-50", DEFAULT_SCAN_LIMIT).unwrap().len(), 50);
        assert_eq!(
            parse_target(" 10.0.0.250 - 10.0.1.2 ", DEFAULT_SCAN_LIMIT)
                .unwrap()
                .len(),
            9
        );
        assert_eq!(parse_target("10.0.0.9", 1).unwrap(), vec![Ipv4Addr::new(10, 0, 0, 9)]);
        assert_eq!(parse_target("10.0.0.9-3", DEFAULT_SCAN_LIMIT), Err(ScanError::Reversed));
        assert!(parse_target("10.0.0.1-", DEFAULT_SCAN_LIMIT).is_err());
        assert!(parse_target("", DEFAULT_SCAN_LIMIT).is_err());
        assert_eq!(
            hosts_in_range("10.0.0.3", "", 1).unwrap(),
            vec![Ipv4Addr::new(10, 0, 0, 3)]
        );
        assert!(matches!(
            hosts_in_range("10.0.0.0/8", "", DEFAULT_SCAN_LIMIT),
            Err(ScanError::TooLarge(..))
        ));
        // The limit is the user's to change.
        assert_eq!(hosts_in_range("10.0.0.0/22", "", 2000).unwrap().len(), 1022);
        assert!(matches!(
            hosts_in_range("10.0.0.0/24", "", 100),
            Err(ScanError::TooLarge(256, 100))
        ));
        assert_eq!(hosts_in_range("10.0.0.1", "10.0.0.50", 50).unwrap().len(), 50);
        assert!(hosts_in_range("10.0.0.1", "10.0.0.51", 50).is_err());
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
