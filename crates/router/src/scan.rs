//! Finds Teltonika routers: a ping sweep fills the ARP table, which is then filtered by MAC prefix.
//! Uses the system's `ping`, `arp` and `ipconfig`, so no extra dependency and no raw sockets.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use telco_core::scan::{covers, hosts_in_range, is_teltonika_mac, parse_arp, parse_ipconfig, parse_routes};

use crate::Error;
use crate::client::is_rutos;

const WORKERS: usize = 64;
/// HTTPS probes wait for connections, so many can run at once.
const PROBE_WORKERS: usize = 128;

fn command(program: &str) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up per ping
    }
    cmd
}

/// Own IPv4 subnets (for scan suggestions), including the networks behind a VPN tunnel; empty where
/// neither `ipconfig` nor `route` exist.
pub fn local_subnets() -> Vec<String> {
    let mut subnets = command("ipconfig")
        .output()
        .map(|o| parse_ipconfig(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    // A /31 or /32 is just the interface's own address (a VPN tunnel), not a network to scan.
    subnets.retain(|cidr| {
        cidr.rsplit_once('/')
            .and_then(|(_, prefix)| prefix.parse::<u8>().ok())
            .is_some_and(|prefix| prefix <= 30)
    });
    if cfg!(windows) {
        let routes = command("route")
            .args(["print", "-4"])
            .output()
            .map(|o| parse_routes(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default();
        for cidr in routes {
            if !subnets.iter().any(|known| covers(known, &cidr)) {
                subnets.push(cidr);
            }
        }
    }
    subnets
}

fn ping(ip: Ipv4Addr) {
    let mut cmd = command("ping");
    if cfg!(windows) {
        cmd.args(["-n", "1", "-w", "300"]);
    } else {
        cmd.args(["-c", "1", "-W", "1"]);
    }
    let answered = cmd
        .arg(ip.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    crate::trace!("ping {ip}: {}", if answered { "Antwort" } else { "keine Antwort" });
}

/// `(ip, mac)` of the Teltonika devices in `start..=end` that answered. The MAC is empty when it could
/// not be seen (a router behind a VPN).
///
/// `cancel` stops the scan early; what was found by then is still returned.
///
/// Sends real ARP requests on every local interface whose subnet contains addresses of the range
/// (all requests go out at once, so a /22 takes about two seconds). That needs Npcap on
/// Windows; without it the scan falls back to a ping sweep and the system's ARP table.
pub fn scan_ip_range(
    start: &str,
    end: &str,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<(Vec<(Ipv4Addr, String)>, Method), Error> {
    let hosts = hosts_in_range(start, end, limit).map_err(|e| Error::Scan(e.to_string()))?;
    crate::trace!("Scan {start}: {} Adressen (Limit {limit})", hosts.len());
    let (seen, method) = match arp::scan(&hosts, cancel) {
        Ok(found) => (found, Method::Arp),
        // no raw access (no Npcap / no rights) or a routed range: use the slow way
        // Behind a router or a VPN there is no ARP and no MAC: pinging would only cost time.
        Err(why) if why == arp::NOT_LOCAL => {
            crate::trace!("Bereich liegt hinter einem Router oder VPN: nur HTTPS-Erkennung");
            (Vec::new(), Method::Https)
        }
        Err(why) => {
            crate::trace!("ARP nicht möglich ({why}): Ping-Sweep und ARP-Tabelle");
            (fallback_scan(&hosts, cancel), Method::Ping)
        }
    };
    for (ip, mac) in &seen {
        crate::trace!(
            "{ip} hat MAC {mac}: {}",
            if is_teltonika_mac(mac) {
                "Teltonika"
            } else {
                "kein Teltonika-Präfix"
            }
        );
    }
    let macs: HashMap<Ipv4Addr, String> = seen.iter().cloned().collect();
    let mut found: Vec<(Ipv4Addr, String)> = seen.into_iter().filter(|(_, mac)| is_teltonika_mac(mac)).collect();
    // The MAC says nothing across a VPN or a router, and new devices use other prefixes:
    // ask everything else for the RutOS REST API.
    // In a local network only hosts that answered ARP exist, so only they are asked; behind a router
    // or VPN every address has to be tried.
    let rest: Vec<Ipv4Addr> = hosts
        .iter()
        .copied()
        .filter(|ip| !found.iter().any(|(f, _)| f == ip))
        .filter(|ip| method == Method::Https || macs.contains_key(ip))
        .collect();
    crate::trace!("HTTPS-Erkennung für {} weitere Adressen", rest.len());
    for ip in probe_rutos(&rest, cancel) {
        found.push((ip, macs.get(&ip).cloned().unwrap_or_default()));
    }
    found.sort();
    crate::trace!("Scan fertig: {} Router gefunden", found.len());
    Ok((found, method))
}

/// How a scan found its devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Real ARP requests (fast).
    Arp,
    /// Ping sweep plus the system's ARP table (slow).
    Ping,
    /// Only the HTTPS check: the range lies behind a router or a VPN, where no MAC is visible.
    Https,
}

/// Whether the fast ARP scan can run: always true off Windows, on Windows only with Npcap installed
/// (in its WinPcap-compatible mode).
pub fn arp_available() -> bool {
    arp::npcap_installed()
}

/// The hosts of `hosts` that answer like a RutOS router, asked in parallel.
fn probe_rutos(hosts: &[Ipv4Addr], cancel: &AtomicBool) -> Vec<Ipv4Addr> {
    let chunk = hosts.len().div_ceil(PROBE_WORKERS).max(1);
    let hits = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for part in hosts.chunks(chunk) {
            let hits = &hits;
            scope.spawn(move || {
                for ip in part {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if is_rutos(&ip.to_string()) {
                        hits.lock().unwrap_or_else(PoisonError::into_inner).push(*ip);
                    }
                }
            });
        }
    });
    hits.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn fallback_scan(hosts: &[Ipv4Addr], cancel: &AtomicBool) -> Vec<(Ipv4Addr, String)> {
    let chunk = hosts.len().div_ceil(WORKERS).max(1);
    std::thread::scope(|scope| {
        for part in hosts.chunks(chunk) {
            scope.spawn(move || {
                for ip in part {
                    if !cancel.load(Ordering::Relaxed) {
                        ping(*ip);
                    }
                }
            });
        }
    });
    let arp = if cfg!(windows) {
        command("arp").arg("-a").output()
    } else {
        command("arp").arg("-an").output()
    };
    let table: Vec<(Ipv4Addr, String)> = arp
        .map(|o| parse_arp(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
        .into_iter()
        .filter(|(ip, _)| hosts.contains(ip))
        .collect();
    crate::trace!("arp -a: {} Einträge im Bereich", table.len());
    table
}

mod arp {
    //! ARP requests over `pnet`.

    use std::collections::HashMap;
    use std::net::Ipv4Addr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use pnet::datalink::{self, Channel, Config, DataLinkReceiver, NetworkInterface};
    use pnet::packet::Packet;
    use pnet::packet::arp::{ArpHardwareTypes, ArpOperations, ArpPacket, MutableArpPacket};
    use pnet::packet::ethernet::{EtherTypes, EthernetPacket, MutableEthernetPacket};
    use pnet::util::MacAddr;

    const FRAME_LEN: usize = 42;
    /// Two rounds: a request or reply lost the first time gets a second chance.
    const ROUNDS: usize = 3;
    /// Requests sent in one go, then a short pause.
    const BATCH: usize = 16;
    const BATCH_PAUSE: Duration = Duration::from_millis(15);
    const ROUND_TIME: Duration = Duration::from_millis(600);

    /// Whether Npcap's `Packet.dll` can be loaded. The program links it lazily, so a PC
    /// without Npcap starts fine and just uses the ping fallback.
    #[cfg(windows)]
    pub fn npcap_installed() -> bool {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let system32 = std::path::Path::new(&root).join("System32");
        system32.join("Packet.dll").exists() && system32.join("wpcap.dll").exists()
    }

    #[cfg(not(windows))]
    pub fn npcap_installed() -> bool {
        true
    }

    /// The error of [`scan`] for a range that no local network contains.
    pub const NOT_LOCAL: &str = "Der Bereich liegt in keinem lokalen Subnetz";

    pub fn scan(hosts: &[Ipv4Addr], cancel: &AtomicBool) -> Result<Vec<(Ipv4Addr, String)>, String> {
        if !npcap_installed() {
            return Err("Npcap is not installed".into());
        }
        let mut found: HashMap<Ipv4Addr, MacAddr> = HashMap::new();
        let mut reachable = false;
        let mut failure: Option<String> = None;
        for iface in datalink::interfaces() {
            // Npcap reports every adapter on Windows as "not up", so the flag only counts elsewhere.
            // Virtual adapters (WireGuard, OpenVPN) have an all-zero MAC and no ARP.
            let usable = (cfg!(windows) || iface.is_up()) && !iface.is_loopback();
            let (Some(mac), true) = (iface.mac.filter(|m| *m != MacAddr::zero()), usable) else {
                crate::trace!("Schnittstelle {} ({}) übersprungen", iface.name, iface.description);
                continue;
            };
            // An adapter without an address (0.0.0.0/0, e.g. Bluetooth) would match every host.
            let Some(net) = iface.ips.iter().find_map(|n| match n.ip() {
                std::net::IpAddr::V4(ip) if n.is_ipv4() && !ip.is_unspecified() && n.prefix() > 0 => Some((ip, *n)),
                _ => None,
            }) else {
                continue;
            };
            let targets: Vec<Ipv4Addr> = hosts
                .iter()
                .copied()
                .filter(|h| net.1.contains((*h).into()) && *h != net.0)
                .collect();
            if targets.is_empty() {
                continue;
            }
            crate::trace!(
                "ARP über {} ({}, MAC {mac}): {} Adressen",
                iface.name,
                net.0,
                targets.len()
            );
            // One adapter failing (cable out, no rights) must not stop the others.
            match scan_interface(&iface, mac, net.0, &targets, &mut found, cancel) {
                Ok(()) => reachable = true,
                Err(why) => {
                    crate::trace!("ARP über {} fehlgeschlagen: {why}", iface.name);
                    failure = Some(why);
                }
            }
        }
        if !reachable {
            return Err(failure.unwrap_or_else(|| NOT_LOCAL.to_owned()));
        }
        Ok(found.into_iter().map(|(ip, mac)| (ip, mac.to_string())).collect())
    }

    fn scan_interface(
        iface: &NetworkInterface,
        mac: MacAddr,
        own_ip: Ipv4Addr,
        targets: &[Ipv4Addr],
        found: &mut HashMap<Ipv4Addr, MacAddr>,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let config = Config {
            read_timeout: Some(Duration::from_millis(50)),
            ..Config::default()
        };
        let (mut tx, mut rx) = match datalink::channel(iface, config) {
            Ok(Channel::Ethernet(tx, rx)) => (tx, rx),
            Ok(_) => return Err("unsupported channel type".into()),
            Err(e) => return Err(e.to_string()),
        };
        for _ in 0..ROUNDS {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let pending: Vec<Ipv4Addr> = targets.iter().copied().filter(|t| !found.contains_key(t)).collect();
            // Small batches with a short pause: a burst of hundreds of broadcasts is partly lost on
            // Wi-Fi. The driver keeps the replies meanwhile, they are read after the last batch.
            for batch in pending.chunks(BATCH) {
                for target in batch {
                    if let Some(Err(e)) = tx.send_to(&request(mac, own_ip, *target), None) {
                        return Err(e.to_string());
                    }
                }
                std::thread::sleep(BATCH_PAUSE);
            }
            drain(rx.as_mut(), Instant::now() + ROUND_TIME, targets, found, cancel);
            if targets.iter().all(|t| found.contains_key(t)) {
                break;
            }
        }
        Ok(())
    }

    /// Reads frames until `until`, keeping the ARP replies of `targets`.
    fn drain(
        rx: &mut dyn DataLinkReceiver,
        until: Instant,
        targets: &[Ipv4Addr],
        found: &mut HashMap<Ipv4Addr, MacAddr>,
        cancel: &AtomicBool,
    ) {
        while Instant::now() < until && !cancel.load(Ordering::Relaxed) {
            let Ok(frame) = rx.next() else { continue }; // read timeout: look at the clock again
            if let Some((ip, sender)) = reply(frame).filter(|(ip, _)| targets.contains(ip))
                && found.insert(ip, sender).is_none()
            {
                crate::trace!("ARP-Antwort {ip} = {sender}");
            }
        }
    }

    fn request(src_mac: MacAddr, src_ip: Ipv4Addr, target: Ipv4Addr) -> [u8; FRAME_LEN] {
        let mut buf = [0u8; FRAME_LEN];
        if let Some(mut eth) = MutableEthernetPacket::new(&mut buf) {
            eth.set_destination(MacAddr::broadcast());
            eth.set_source(src_mac);
            eth.set_ethertype(EtherTypes::Arp);
        }
        if let Some(mut arp) = MutableArpPacket::new(&mut buf[14..]) {
            arp.set_hardware_type(ArpHardwareTypes::Ethernet);
            arp.set_protocol_type(EtherTypes::Ipv4);
            arp.set_hw_addr_len(6);
            arp.set_proto_addr_len(4);
            arp.set_operation(ArpOperations::Request);
            arp.set_sender_hw_addr(src_mac);
            arp.set_sender_proto_addr(src_ip);
            arp.set_target_hw_addr(MacAddr::zero());
            arp.set_target_proto_addr(target);
        }
        buf
    }

    fn reply(frame: &[u8]) -> Option<(Ipv4Addr, MacAddr)> {
        let eth = EthernetPacket::new(frame).filter(|e| e.get_ethertype() == EtherTypes::Arp)?;
        let arp = ArpPacket::new(eth.payload()).filter(|a| a.get_operation() == ArpOperations::Reply)?;
        Some((arp.get_sender_proto_addr(), arp.get_sender_hw_addr()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_built_request_is_a_broadcast_arp_request_that_parses_back() {
            let src = MacAddr::new(1, 2, 3, 4, 5, 6);
            let frame = request(src, Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::new(10, 0, 0, 9));
            let eth = EthernetPacket::new(&frame).unwrap();
            assert_eq!(eth.get_destination(), MacAddr::broadcast());
            let arp = ArpPacket::new(eth.payload()).unwrap();
            assert_eq!(arp.get_operation(), ArpOperations::Request);
            assert_eq!(arp.get_target_proto_addr(), Ipv4Addr::new(10, 0, 0, 9));
            assert!(reply(&frame).is_none(), "a request is not a reply");
        }

        #[test]
        fn a_reply_gives_sender_ip_and_mac() {
            let mut frame = request(
                MacAddr::new(0x20, 0x97, 0x27, 1, 2, 3),
                Ipv4Addr::new(10, 0, 0, 1),
                Ipv4Addr::new(10, 0, 0, 2),
            );
            MutableArpPacket::new(&mut frame[14..])
                .unwrap()
                .set_operation(ArpOperations::Reply);
            let (ip, mac) = reply(&frame).unwrap();
            assert_eq!(ip, Ipv4Addr::new(10, 0, 0, 1));
            assert_eq!(mac.to_string(), "20:97:27:01:02:03");
        }
    }
}

/// What a ping test found out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PingReport {
    pub sent: u32,
    pub received: u32,
    /// Mean answer time of the pings that came back.
    pub average_ms: Option<f32>,
}

/// The answer time in a line of `ping` output ("Zeit=2ms", "time=0.52 ms", "Zeit<1ms"), whatever
/// the language of the system.
pub fn parse_ping_time(output: &str) -> Option<f32> {
    let line = output.lines().find(|l| l.contains("TTL") || l.contains("ttl"))?;
    let before = &line[..line.find("ms")?];
    let at = before.rfind(['=', '<'])?;
    before[at + 1..].trim().replace(',', ".").parse().ok()
}

/// Pings `host` `count` times, one after the other, with the system's `ping`. Fails only for a
/// name that cannot be a host.
pub fn ping_host(host: &str, count: u32) -> Result<PingReport, String> {
    let host = host.trim();
    if host.is_empty() || host.starts_with('-') || host.contains(char::is_whitespace) {
        return Err("Das ist keine gültige Adresse.".into());
    }
    let (mut received, mut total) = (0, 0.0_f32);
    for _ in 0..count {
        let mut cmd = command("ping");
        if cfg!(windows) {
            cmd.args(["-n", "1", "-w", "1000"]);
        } else {
            cmd.args(["-c", "1", "-W", "1"]);
        }
        let Ok(out) = cmd.arg(host).stderr(Stdio::null()).output() else {
            return Err("Das Programm 'ping' lässt sich nicht starten.".into());
        };
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() {
            received += 1;
            total += parse_ping_time(&text).unwrap_or(0.0);
        }
    }
    Ok(PingReport {
        sent: count,
        received,
        average_ms: (received > 0).then(|| total / received as f32),
    })
}

#[cfg(test)]
mod ping_tests {
    use super::parse_ping_time;

    #[test]
    fn reads_the_time_in_any_language() {
        assert_eq!(
            parse_ping_time("Antwort von 192.168.1.1: Bytes=32 Zeit=2ms TTL=64"),
            Some(2.0)
        );
        assert_eq!(
            parse_ping_time("Reply from 10.0.0.1: bytes=32 time<1ms TTL=64"),
            Some(1.0)
        );
        assert_eq!(
            parse_ping_time("64 bytes from 10.0.0.1: icmp_seq=1 ttl=64 time=0.52 ms"),
            Some(0.52)
        );
        assert_eq!(parse_ping_time("Zielhost nicht erreichbar."), None);
    }
}
