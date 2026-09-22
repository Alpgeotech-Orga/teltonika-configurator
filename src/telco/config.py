import json
import sys
import tomllib
from dataclasses import dataclass, fields
from datetime import datetime
from pathlib import Path

ROUTERS_FILE = Path("routers.toml")
STATE_FILE = Path(".telco_state.toml")


@dataclass
class RouterConfig:
    name: str
    host: str
    username: str
    verify_ssl: bool = False
    mac: str | None = None
    device_name: str | None = None
    last_connected: str | None = None


_ROUTER_CONFIG_FIELDS = {f.name for f in fields(RouterConfig)}


def describe_router(router: RouterConfig) -> str:
    """Anzeige-Text für einen Router: Gerätename/IP/MAC statt des frei gewählten Namens."""
    parts = [router.device_name] if router.device_name else []
    parts.append(router.host)
    if router.mac:
        parts.append(router.mac)
    return " / ".join(parts)


CONNECTION_COLUMNS = [
    ("Zeitpunkt", 19),
    ("IP", 15),
    ("User", 10),
    ("Gerät", 10),
    ("MAC", 17),
]


def format_connection_header() -> str:
    return "  ".join(title.ljust(width) for title, width in CONNECTION_COLUMNS)


def format_connection_row(router: RouterConfig) -> str:
    values = [
        router.last_connected or "nie verbunden",
        router.host,
        router.username,
        router.device_name or "?",
        router.mac or "?",
    ]
    return "  ".join(value.ljust(width) for value, (_, width) in zip(values, CONNECTION_COLUMNS))


def _router_from_entry(entry: dict) -> RouterConfig:
    # Ignoriert unbekannte Felder (z.B. ein altes "password" aus einer routers.toml
    # von vor der Umstellung auf interaktive Passwortabfrage).
    return RouterConfig(**{k: v for k, v in entry.items() if k in _ROUTER_CONFIG_FIELDS})


def load_routers(path: Path = ROUTERS_FILE) -> list[RouterConfig]:
    if not path.is_file():
        print(
            f"Konfigurationsdatei '{path}' nicht gefunden. "
            f"Kopiere 'routers.example.toml' zu '{path}' und trage die echten Router-Daten ein."
        )
        sys.exit(1)

    with path.open("rb") as f:
        data = tomllib.load(f)

    routers = [_router_from_entry(entry) for entry in data.get("routers", [])]

    if not routers:
        print(f"Keine Router in '{path}' definiert.")
        sys.exit(1)

    return routers


def get_router(name: str | None, path: Path = ROUTERS_FILE) -> RouterConfig:
    routers = load_routers(path)

    if name is None:
        if len(routers) == 1:
            return routers[0]
        names = ", ".join(r.name for r in routers)
        print(f"Mehrere Router konfiguriert, bitte --router angeben. Verfügbar: {names}")
        sys.exit(1)

    for router in routers:
        if router.name == name:
            return router

    names = ", ".join(r.name for r in routers)
    print(f"Router '{name}' nicht gefunden. Verfügbar: {names}")
    sys.exit(1)


def _write_routers(routers: list[RouterConfig], path: Path) -> None:
    blocks = []
    for r in routers:
        lines = [
            "[[routers]]\n",
            f"name = {json.dumps(r.name)}\n",
            f"host = {json.dumps(r.host)}\n",
            f"username = {json.dumps(r.username)}\n",
            f"verify_ssl = {'true' if r.verify_ssl else 'false'}\n",
        ]
        if r.mac:
            lines.append(f"mac = {json.dumps(r.mac)}\n")
        if r.device_name:
            lines.append(f"device_name = {json.dumps(r.device_name)}\n")
        if r.last_connected:
            lines.append(f"last_connected = {json.dumps(r.last_connected)}\n")
        blocks.append("".join(lines))
    path.write_text("\n".join(blocks) + ("\n" if blocks else ""), encoding="utf-8")


def _read_routers_or_empty(path: Path) -> list[RouterConfig]:
    if not path.is_file():
        return []
    with path.open("rb") as f:
        data = tomllib.load(f)
    return [_router_from_entry(entry) for entry in data.get("routers", [])]


def upsert_router_by_host(router: RouterConfig, path: Path = ROUTERS_FILE) -> bool:
    """Fügt einen Router hinzu, oder überschreibt den bestehenden Eintrag mit gleichem Host
    (Name/MAC/Gerätename/letzte Verbindung des bestehenden Eintrags bleiben erhalten). Gibt True
    zurück, wenn ein bestehender Eintrag überschrieben wurde, False bei einem neuen Eintrag."""
    routers = _read_routers_or_empty(path)

    for index, existing in enumerate(routers):
        if existing.host == router.host:
            routers[index] = RouterConfig(
                name=existing.name,
                host=existing.host,
                username=router.username,
                verify_ssl=existing.verify_ssl,
                mac=router.mac or existing.mac,
                device_name=existing.device_name,
                last_connected=existing.last_connected,
            )
            _write_routers(routers, path)
            return True

    routers.append(router)
    _write_routers(routers, path)
    return False


def get_router_by_host(host: str, path: Path = ROUTERS_FILE) -> RouterConfig | None:
    for router in _read_routers_or_empty(path):
        if router.host == host:
            return router
    return None


MAX_CIDR_HISTORY = 5


def _read_state(path: Path = STATE_FILE) -> dict:
    if not path.is_file():
        return {}
    with path.open("rb") as f:
        return tomllib.load(f)


def _write_state(data: dict, path: Path = STATE_FILE) -> None:
    lines = []
    if "active_host" in data:
        lines.append(f"active_host = {json.dumps(data['active_host'])}\n")
    if "cidr_history" in data:
        entries = ", ".join(json.dumps(c) for c in data["cidr_history"])
        lines.append(f"cidr_history = [{entries}]\n")
    if "scan_start_ip" in data:
        lines.append(f"scan_start_ip = {json.dumps(data['scan_start_ip'])}\n")
    if "scan_end_ip" in data:
        lines.append(f"scan_end_ip = {json.dumps(data['scan_end_ip'])}\n")
    path.write_text("".join(lines), encoding="utf-8")


def set_active_router(host: str, path: Path = STATE_FILE) -> None:
    """Merkt sich den aktiven Router für die TUI, dauerhaft über Sitzungen hinweg."""
    data = _read_state(path)
    data["active_host"] = host
    _write_state(data, path)


def get_active_router(state_path: Path = STATE_FILE, routers_path: Path = ROUTERS_FILE) -> RouterConfig | None:
    host = _read_state(state_path).get("active_host")
    if not host:
        return None
    return get_router_by_host(host, routers_path)


def get_cidr_history(path: Path = STATE_FILE) -> list[str]:
    """Zuletzt gescannte CIDR-Bereiche, neuester zuerst."""
    return _read_state(path).get("cidr_history", [])


def add_cidr_to_history(cidr: str, path: Path = STATE_FILE) -> None:
    data = _read_state(path)
    history = [c for c in data.get("cidr_history", []) if c != cidr]
    history.insert(0, cidr)
    data["cidr_history"] = history[:MAX_CIDR_HISTORY]
    _write_state(data, path)


def get_last_scan_range(path: Path = STATE_FILE) -> tuple[str, str] | None:
    """Zuletzt genutzter (ggf. von Hand angepasster) Start-/End-IP-Bereich beim Scannen."""
    data = _read_state(path)
    start, end = data.get("scan_start_ip"), data.get("scan_end_ip")
    return (start, end) if start and end else None


def set_last_scan_range(start_ip: str, end_ip: str, path: Path = STATE_FILE) -> None:
    data = _read_state(path)
    data["scan_start_ip"] = start_ip
    data["scan_end_ip"] = end_ip
    _write_state(data, path)


def record_connection_info(name: str, mac: str | None, device_name: str | None, path: Path = ROUTERS_FILE) -> None:
    """Aktualisiert MAC/internen Gerätenamen/Zeitstempel eines Routers nach einer erfolgreichen Verbindung."""
    routers = _read_routers_or_empty(path)
    timestamp = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    for index, router in enumerate(routers):
        if router.name == name:
            routers[index] = RouterConfig(
                name=router.name,
                host=router.host,
                username=router.username,
                verify_ssl=router.verify_ssl,
                mac=mac or router.mac,
                device_name=device_name or router.device_name,
                last_connected=timestamp,
            )
            _write_routers(routers, path)
            return
