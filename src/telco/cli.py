import argparse
import sys
from pathlib import Path

from telco.commands import routers, status, wireguard


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="telco", description="Remote-Konfiguration von Teltonika-Routern.")
    subparsers = parser.add_subparsers(dest="command", required=True)

    routers_parser = subparsers.add_parser("routers", help="Konfigurierte Router verwalten")
    routers_subparsers = routers_parser.add_subparsers(dest="routers_command", required=True)
    routers_list_parser = routers_subparsers.add_parser("list", help="Konfigurierte Router auflisten")
    routers_list_parser.set_defaults(func=routers.run)

    routers_scan_parser = routers_subparsers.add_parser("scan", help="Netzwerk nach Teltonika-Routern scannen")
    routers_scan_parser.add_argument("cidr", help="CIDR-Bereich, z.B. 192.168.50.0/24")
    routers_scan_parser.set_defaults(func=routers.run_scan)

    status_parser = subparsers.add_parser("status", help="Firmware- und Interface-Status abfragen")
    status_parser.add_argument("--router", help="Name des Ziel-Routers aus routers.toml")
    status_parser.set_defaults(func=status.run)

    wireguard_parser = subparsers.add_parser("wireguard", help="WireGuard-Konfiguration verwalten")
    wireguard_subparsers = wireguard_parser.add_subparsers(dest="wireguard_command", required=True)
    wireguard_import_parser = wireguard_subparsers.add_parser("import", help="WireGuard-.conf-Datei einspielen")
    wireguard_import_parser.add_argument("conf_file", type=Path, help="Pfad zur WireGuard-.conf-Datei")
    wireguard_import_parser.add_argument("--router", help="Name des Ziel-Routers aus routers.toml")
    wireguard_import_parser.add_argument("--name", help="Name des WireGuard-Interfaces (Default: Dateiname ohne Endung)")
    wireguard_import_parser.set_defaults(func=wireguard.run)

    return parser


def main() -> None:
    if len(sys.argv) == 1:
        from telco.tui import run_tui

        run_tui()
        return

    parser = build_parser()
    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
