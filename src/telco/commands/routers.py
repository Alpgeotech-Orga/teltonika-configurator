import argparse

from telco.config import RouterConfig, format_connection_header, format_connection_row, load_routers, upsert_router_by_host
from telco.scan import scan_for_teltonika_routers


def run(args: argparse.Namespace) -> None:
    routers = sorted(load_routers(), key=lambda r: r.last_connected or "", reverse=True)
    print(format_connection_header())
    for router in routers:
        print(format_connection_row(router))


def run_scan(args: argparse.Namespace) -> None:
    print(f"Scanne {args.cidr} ...")
    try:
        found = scan_for_teltonika_routers(args.cidr)
    except ValueError as error:
        print(f"Fehler: {error}")
        return

    if not found:
        print("Keine Teltonika-Router gefunden.")
        return

    for index, (ip, mac) in enumerate(found, start=1):
        print(f"{index}) {ip}  ({mac})")

    choice = input("Nummer zum Hinzufügen wählen (Enter zum Abbrechen): ").strip()
    if not choice:
        return

    try:
        ip, mac = found[int(choice) - 1]
    except (ValueError, IndexError):
        print("Ungültige Auswahl.")
        return

    username = input("Username [admin]: ").strip() or "admin"

    overwritten = upsert_router_by_host(RouterConfig(name=ip, host=ip, username=username, mac=mac))
    if overwritten:
        print(f"'{ip}' war bereits konfiguriert – Eintrag überschrieben (Username aktualisiert).")
    else:
        print(f"'{ip}' zu routers.toml hinzugefügt.")
