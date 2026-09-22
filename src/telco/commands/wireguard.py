import argparse
import getpass
import sys
from pathlib import Path

from telco.config import describe_router, get_router
from telco.gui import confirm_wireguard_import
from telco.router_client import connected_router
from telco.wireguard import (
    NameCollisionError,
    RouterApiError,
    apply_wireguard_import,
    check_interface_available,
    parse_wireguard_conf,
    validate_interface_name,
)


def run(args: argparse.Namespace) -> None:
    conf_file: Path = args.conf_file
    if not conf_file.is_file():
        print(f"Datei nicht gefunden: {conf_file}")
        sys.exit(1)

    interface_name = args.name or conf_file.stem
    try:
        validate_interface_name(interface_name)
    except ValueError as error:
        print(f"Fehler: {error}")
        sys.exit(1)

    interface, peers = parse_wireguard_conf(conf_file)
    router_config = get_router(args.router)
    password = getpass.getpass(f"Passwort für '{describe_router(router_config)}': ")

    with connected_router(router_config, password) as router:
        existing = router.wireguard.get_wireguard_config()
        try:
            check_interface_available(existing.get("data", []), interface_name)
        except NameCollisionError as error:
            print(f"Fehler: {error}")
            sys.exit(1)

        if not confirm_wireguard_import(interface_name, interface, peers):
            print("Abgebrochen.")
            return

        try:
            apply_wireguard_import(router, interface_name, interface, peers, interface_name)
        except RouterApiError as error:
            print(f"FEHLER bei {error.action}: {error.details}")
            sys.exit(1)

        print(f"Fertig: '{interface_name}' mit {len(peers)} Peer(s) auf dem Router eingespielt.")
