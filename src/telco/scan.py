import re
import subprocess
from concurrent.futures import ThreadPoolExecutor
from ipaddress import IPv4Network, ip_address, ip_network

TELTONIKA_OUI_PREFIXES = ("00-1e-42", "20-97-27")
MAX_SCAN_HOSTS = 1024  # entspricht max. einem /22

_ARP_LINE_RE = re.compile(r"^\s*(\d+\.\d+\.\d+\.\d+)\s+([0-9a-fA-F-]{17})\s+\w+", re.MULTILINE)
_IPV4_LINE_RE = re.compile(r"IPv4[-\s]?(?:Address|Adresse)[.\s]*:\s*([\d.]+)", re.IGNORECASE)
_MASK_LINE_RE = re.compile(r"(?:Subnet Mask|Subnetzmaske)[.\s]*:\s*([\d.]+)", re.IGNORECASE)


def get_local_subnets() -> list[str]:
    """Eigene IPv4-Subnetze (per ipconfig) für einen Scan-Vorschlag, ohne Loopback.

    Link-Local-Adressen (169.254.x.x) werden bewusst mit vorgeschlagen: bei einer
    Direktverbindung zum Router ohne funktionierenden DHCP (z.B. Router ohne Internet)
    landet man oft genau in diesem Bereich. Windows meldet dafür immer eine /16-Maske
    (65536 Adressen) - viel zu groß für unser Host-Limit -, deshalb wird stattdessen ein
    /24 um die eigene Adresse herum vorgeschlagen.
    """
    try:
        output = subprocess.run(["ipconfig"], capture_output=True, text=True, timeout=5).stdout
    except Exception:
        return []

    subnets: list[str] = []
    for block in output.split("\n\n"):
        ip_match = _IPV4_LINE_RE.search(block)
        mask_match = _MASK_LINE_RE.search(block)
        if not ip_match or not mask_match:
            continue
        ip = ip_match.group(1)
        if ip == "127.0.0.1":
            continue
        try:
            if ip.startswith("169.254."):
                network = IPv4Network(f"{ip}/24", strict=False)
            else:
                network = IPv4Network(f"{ip}/{mask_match.group(1)}", strict=False)
        except ValueError:
            continue
        cidr = str(network)
        if cidr not in subnets:
            subnets.append(cidr)
    return subnets


def _ping(ip: str) -> None:
    subprocess.run(
        ["ping", "-n", "1", "-w", "300", ip],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def _ping_sweep_hosts(hosts: list[str], max_workers: int = 64) -> None:
    with ThreadPoolExecutor(max_workers=max_workers) as executor:
        list(executor.map(_ping, hosts))


def ping_sweep(cidr: str, max_workers: int = 64) -> None:
    hosts = [str(ip) for ip in ip_network(cidr, strict=False).hosts()]
    _ping_sweep_hosts(hosts, max_workers)


def read_arp_table() -> dict[str, str]:
    output = subprocess.run(["arp", "-a"], capture_output=True, text=True).stdout
    return {ip: mac.lower() for ip, mac in _ARP_LINE_RE.findall(output)}


def is_teltonika_mac(mac: str) -> bool:
    normalized = mac.lower().replace(":", "-")
    return normalized.startswith(TELTONIKA_OUI_PREFIXES)


def scan_for_teltonika_routers(cidr: str) -> list[tuple[str, str]]:
    network = ip_network(cidr, strict=False)
    if network.num_addresses > MAX_SCAN_HOSTS:
        raise ValueError(
            f"Bereich zu groß ({network.num_addresses} Adressen). "
            f"Bitte einen Bereich mit maximal {MAX_SCAN_HOSTS} Adressen angeben (z.B. ein /22 oder kleiner)."
        )

    ping_sweep(cidr)
    arp_table = read_arp_table()

    return sorted(
        (ip, mac)
        for ip, mac in arp_table.items()
        if ip_address(ip) in network and is_teltonika_mac(mac)
    )


def suggested_range(cidr: str, max_hosts: int = MAX_SCAN_HOSTS) -> tuple[str, str]:
    """Start-/End-Host-IP für ein CIDR, bei Bedarf auf max_hosts begrenzt (Vorbefüllung der Scan-Felder)."""
    network = ip_network(cidr, strict=False)
    hosts = list(network.hosts()) or [network.network_address]
    if len(hosts) > max_hosts:
        hosts = hosts[:max_hosts]
    return str(hosts[0]), str(hosts[-1])


def hosts_in_range(start_ip: str, end_ip: str, max_hosts: int = MAX_SCAN_HOSTS) -> list[str]:
    start = int(ip_address(start_ip))
    end = int(ip_address(end_ip))
    if end < start:
        raise ValueError("End-IP muss größer oder gleich der Start-IP sein.")

    count = end - start + 1
    if count > max_hosts:
        raise ValueError(f"Bereich zu groß ({count} Adressen). Bitte maximal {max_hosts} Adressen angeben.")

    return [str(ip_address(value)) for value in range(start, end + 1)]


def scan_ip_range(start_ip: str, end_ip: str) -> list[tuple[str, str]]:
    hosts = hosts_in_range(start_ip, end_ip)
    start, end = int(ip_address(start_ip)), int(ip_address(end_ip))

    _ping_sweep_hosts(hosts)
    arp_table = read_arp_table()

    return sorted(
        (ip, mac)
        for ip, mac in arp_table.items()
        if start <= int(ip_address(ip)) <= end and is_teltonika_mac(mac)
    )
