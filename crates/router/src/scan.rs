//! Finds Teltonika routers: a ping sweep fills the ARP table, which is then filtered by MAC prefix.
//! Uses the system's `ping`, `arp` and `ipconfig`, so no extra dependency and no raw sockets.

use std::net::Ipv4Addr;
use std::process::{Command, Stdio};

use telco_core::scan::{hosts_in_range, is_teltonika_mac, parse_arp, parse_ipconfig};

use crate::Error;

const WORKERS: usize = 64;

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

/// Own IPv4 subnets (for scan suggestions); empty where `ipconfig` does not exist.
pub fn local_subnets() -> Vec<String> {
    command("ipconfig")
        .output()
        .map(|o| parse_ipconfig(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

fn ping(ip: Ipv4Addr) {
    let mut cmd = command("ping");
    if cfg!(windows) {
        cmd.args(["-n", "1", "-w", "300"]);
    } else {
        cmd.args(["-c", "1", "-W", "1"]);
    }
    let _ = cmd
        .arg(ip.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// `(ip, mac)` of the Teltonika devices in `start..=end` that answered.
///
/// Sends real ARP requests on every local interface whose subnet contains addresses of the range
/// (all requests go out at once, so a /22 takes about two seconds). That needs Npcap on
/// Windows; without it the scan falls back to a ping sweep and the system's ARP table.
pub fn scan_ip_range(start: &str, end: &str) -> Result<(Vec<(Ipv4Addr, String)>, Method), Error> {
    let hosts = hosts_in_range(start, end).map_err(|e| Error::Scan(e.to_string()))?;
    let (mut found, method) = match arp::scan(&hosts) {
        Ok(found) => (found, Method::Arp),
        // no raw access (no Npcap / no rights): use the slow way
        Err(_) => (fallback_scan(&hosts), Method::Ping),
    };
    found.retain(|(_, mac)| is_teltonika_mac(mac));
    found.sort();
    Ok((found, method))
}

/// How a scan found its devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Real ARP requests (fast).
    Arp,
    /// Ping sweep plus the system's ARP table (slow).
    Ping,
}

/// Whether the fast ARP scan can run: always true off Windows, on Windows only with Npcap installed
/// (in its WinPcap-compatible mode).
pub fn arp_available() -> bool {
    arp::npcap_installed()
}

fn fallback_scan(hosts: &[Ipv4Addr]) -> Vec<(Ipv4Addr, String)> {
    let chunk = hosts.len().div_ceil(WORKERS).max(1);
    std::thread::scope(|scope| {
        for part in hosts.chunks(chunk) {
            scope.spawn(move || part.iter().for_each(|ip| ping(*ip)));
        }
    });
    let arp = if cfg!(windows) {
        command("arp").arg("-a").output()
    } else {
        command("arp").arg("-an").output()
    };
    arp.map(|o| parse_arp(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
        .into_iter()
        .filter(|(ip, _)| hosts.contains(ip))
        .collect()
}

mod arp {
    //! ARP requests over `pnet`.

    use std::collections::HashMap;
    use std::net::Ipv4Addr;
    use std::time::{Duration, Instant};

    use pnet::datalink::{self, Channel, Config, NetworkInterface};
    use pnet::packet::Packet;
    use pnet::packet::arp::{ArpHardwareTypes, ArpOperations, ArpPacket, MutableArpPacket};
    use pnet::packet::ethernet::{EtherTypes, EthernetPacket, MutableEthernetPacket};
    use pnet::util::MacAddr;

    const FRAME_LEN: usize = 42;
    /// Two rounds: a request or reply lost the first time gets a second chance.
    const ROUNDS: usize = 2;
    const ROUND_TIME: Duration = Duration::from_millis(900);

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

    pub fn scan(hosts: &[Ipv4Addr]) -> Result<Vec<(Ipv4Addr, String)>, String> {
        if !npcap_installed() {
            return Err("Npcap is not installed".into());
        }
        let mut found: HashMap<Ipv4Addr, MacAddr> = HashMap::new();
        let mut reachable = false;
        for iface in datalink::interfaces() {
            let (Some(mac), true) = (iface.mac, iface.is_up() && !iface.is_loopback()) else {
                continue;
            };
            let Some(net) = iface.ips.iter().find_map(|n| match n.ip() {
                std::net::IpAddr::V4(ip) if n.is_ipv4() => Some((ip, *n)),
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
            reachable = true;
            scan_interface(&iface, mac, net.0, &targets, &mut found)?;
        }
        if !reachable {
            return Err("Der Bereich liegt in keinem lokalen Subnetz".into());
        }
        Ok(found.into_iter().map(|(ip, mac)| (ip, mac.to_string())).collect())
    }

    fn scan_interface(
        iface: &NetworkInterface,
        mac: MacAddr,
        own_ip: Ipv4Addr,
        targets: &[Ipv4Addr],
        found: &mut HashMap<Ipv4Addr, MacAddr>,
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
            for target in targets.iter().filter(|t| !found.contains_key(t)) {
                if let Some(Err(e)) = tx.send_to(&request(mac, own_ip, *target), None) {
                    return Err(e.to_string());
                }
            }
            let deadline = Instant::now() + ROUND_TIME;
            while Instant::now() < deadline {
                let Ok(frame) = rx.next() else { continue }; // read timeout: look at the clock again
                if let Some((ip, sender)) = reply(frame).filter(|(ip, _)| targets.contains(ip)) {
                    found.insert(ip, sender);
                }
            }
            if targets.iter().all(|t| found.contains_key(t)) {
                break;
            }
        }
        Ok(())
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
