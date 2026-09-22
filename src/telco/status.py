from typing import Any

from pytonika import Router
from rich.table import Table


def get_status(router: Router) -> tuple[dict[str, Any], dict[str, Any], list[dict[str, Any]]]:
    firmware = router.firmware.get_firmware_device_status()
    interfaces = router.interfaces.get_interfaces_status()
    wireguard = get_wireguard_status(router)
    return firmware, interfaces, wireguard


def get_wireguard_status(router: Router) -> list[dict[str, Any]]:
    """Konfigurierte WireGuard-Interfaces + Peers. RutOS bietet über die REST-API keinen
    Tunnel-Status (Handshake, echter Durchsatz) an, daher zeigen wir nur die Konfiguration."""
    config = router.wireguard.get_wireguard_config()

    result = []
    for entry in config.get("data", []):
        wg_id = entry.get("id")
        peers = router.wireguard.get_wireguard_peers_config(wg_id)
        result.append(
            {
                "id": wg_id,
                "enabled": entry.get("enabled") == "1",
                "addresses": entry.get("addresses", []),
                "listen_port": entry.get("listen_port"),
                "peers": peers.get("data", []),
            }
        )
    return result


def firmware_table(firmware: dict[str, Any]) -> Table:
    data = firmware.get("data", {})
    table = Table(title="Firmware", show_header=False)
    table.add_column("Feld", style="bold")
    table.add_column("Wert")
    table.add_row("Version", str(data.get("version", "-")))
    table.add_row("Build Date", str(data.get("build_date", "-")))
    table.add_row("Kernel", str(data.get("kernel_version", "-")))
    return table


def interfaces_table(interfaces: dict[str, Any]) -> Table:
    table = Table(title="Interfaces")
    table.add_column("Name")
    table.add_column("Status")
    table.add_column("Proto")
    table.add_column("Typ")
    table.add_column("IP-Adressen")

    for entry in interfaces.get("data", []):
        status = "[green]up[/green]" if entry.get("up") else "[red]down[/red]"
        ips = ", ".join(entry.get("ipaddrs", [])) or "-"
        table.add_row(
            str(entry.get("name") or entry.get("id") or "-"),
            status,
            str(entry.get("proto", "-")),
            str(entry.get("typename", "-")),
            ips,
        )

    return table


def wireguard_table(wireguard: list[dict[str, Any]]) -> Table:
    table = Table(title="WireGuard (Konfiguration)")
    table.add_column("Interface")
    table.add_column("Aktiv")
    table.add_column("Adressen")
    table.add_column("Port")
    table.add_column("Peer")
    table.add_column("Allowed IPs")
    table.add_column("Endpoint")

    if not wireguard:
        table.add_row("-", "-", "-", "-", "-", "-", "-")
        return table

    for entry in wireguard:
        enabled = "[green]ja[/green]" if entry.get("enabled") else "[red]nein[/red]"
        addresses = ", ".join(entry["addresses"]) or "-"
        port = str(entry.get("listen_port") or "-")
        peers = entry["peers"] or [{}]

        for index, peer in enumerate(peers):
            endpoint_host = peer.get("endpoint_host")
            endpoint = f"{endpoint_host}:{peer.get('endpoint_port', '-')}" if endpoint_host else "-"
            table.add_row(
                entry["id"] if index == 0 else "",
                enabled if index == 0 else "",
                addresses if index == 0 else "",
                port if index == 0 else "",
                str(peer.get("id", "-")),
                ", ".join(peer.get("allowed_ips", [])) or "-",
                endpoint,
            )

    return table
