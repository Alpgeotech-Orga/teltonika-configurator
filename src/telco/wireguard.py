from pathlib import Path
from typing import Any

from pytonika import Router


MAX_INTERFACE_ID_LENGTH = 8


class RouterApiError(Exception):
    def __init__(self, action: str, details: Any) -> None:
        self.action = action
        self.details = details
        super().__init__(f"{action}: {details}")


class NameCollisionError(Exception):
    """Der gewählte Tunnel-Name existiert bereits am Router — es wird nichts überschrieben."""


def validate_interface_name(name: str) -> None:
    """RutOS speichert das Interface als UCI-Section, deren Name max. 8 Zeichen lang sein darf."""
    if len(name) > MAX_INTERFACE_ID_LENGTH:
        raise ValueError(
            f"Interface-Name '{name}' ist zu lang ({len(name)} Zeichen). "
            f"RutOS erlaubt maximal {MAX_INTERFACE_ID_LENGTH} Zeichen (z.B. 'wg0')."
        )


def parse_wireguard_conf(path: Path) -> tuple[dict[str, str], list[dict[str, str]]]:
    interface: dict[str, str] = {}
    peers: list[dict[str, str]] = []
    current: dict[str, str] | None = None

    for raw_line in path.read_text().splitlines():
        line = raw_line.split("#", 1)[0].split(";", 1)[0].strip()
        if not line:
            continue

        if line.lower() == "[interface]":
            current = interface
            continue
        if line.lower() == "[peer]":
            current = {}
            peers.append(current)
            continue

        if current is None or "=" not in line:
            continue

        key, value = line.split("=", 1)
        current[key.strip()] = value.strip()

    if not interface.get("PrivateKey"):
        raise ValueError("Keine [Interface]-Sektion mit PrivateKey in der Datei gefunden.")
    if not peers:
        raise ValueError("Keine [Peer]-Sektion in der Datei gefunden.")

    return interface, peers


def split_list(value: str | None) -> list[str]:
    if not value:
        return []
    return [item.strip() for item in value.split(",") if item.strip()]


def build_interface_payload(name: str, interface: dict[str, str]) -> dict[str, Any]:
    payload: dict[str, Any] = {
        "private_key": interface["PrivateKey"],
        "addresses": split_list(interface.get("Address")),
        "enabled": "1",
        "id": name,
    }
    if interface.get("ListenPort"):
        payload["listen_port"] = interface["ListenPort"]
    if interface.get("DNS"):
        payload["dns"] = split_list(interface["DNS"])
    return payload


def build_peer_payload(peer: dict[str, str], peer_id: str) -> dict[str, Any]:
    if not peer.get("PublicKey"):
        raise ValueError("Ein [Peer]-Block hat keinen PublicKey.")

    payload: dict[str, Any] = {
        "id": peer_id,
        "public_key": peer["PublicKey"],
        "allowed_ips": split_list(peer.get("AllowedIPs")),
        # Entspricht dem impliziten Routenverhalten von wg-quick: Traffic zu AllowedIPs
        # wird automatisch über das WireGuard-Interface geroutet.
        "route_allowed_ips": "1",
    }
    if peer.get("PresharedKey"):
        payload["preshared_key"] = peer["PresharedKey"]
    if peer.get("PersistentKeepalive"):
        payload["persistent_keepalive"] = peer["PersistentKeepalive"]

    endpoint = peer.get("Endpoint")
    if endpoint:
        host, _, port = endpoint.rpartition(":")
        payload["endpoint_host"] = host or endpoint
        if port:
            payload["endpoint_port"] = port

    return payload


def find_existing_id(config_list: list[dict[str, Any]], name: str) -> str | None:
    for entry in config_list:
        if entry.get("id") == name:
            return str(entry["id"])
    return None


def _require_success(response: dict[str, Any], action: str) -> None:
    if not response.get("success"):
        raise RouterApiError(action, response.get("errors", response))


def check_interface_available(existing_config_list: list[dict[str, Any]], tunnel_name: str) -> None:
    """Bricht ab, wenn der Tunnel-Name schon am Router existiert - es wird nie überschrieben,
    unabhängig davon, ob die Kollision von einem früheren Import mit demselben Namen stammt."""
    if find_existing_id(existing_config_list, tunnel_name) is not None:
        raise NameCollisionError(
            f"Tunnel-Name '{tunnel_name}' existiert bereits am Router — nichts wurde geändert."
        )


def apply_wireguard_import(
    router: Router,
    interface_name: str,
    interface: dict[str, str],
    peers: list[dict[str, str]],
    peer_base_name: str,
) -> None:
    interface_payload = build_interface_payload(interface_name, interface)
    response = router.wireguard.create_wireguard_config(interface_payload)
    _require_success(response, f"Interface '{interface_name}' anlegen")
    wireguard_id = str(response["data"].get("id") or interface_name)

    for index, peer in enumerate(peers, start=1):
        peer_id = peer_base_name if len(peers) == 1 else f"{peer_base_name}_{index}"
        peer_payload = build_peer_payload(peer, peer_id)
        response = router.wireguard.create_wireguard_peers_config(wireguard_id, peer_payload)
        _require_success(response, f"Peer {index}/{len(peers)} anlegen")
