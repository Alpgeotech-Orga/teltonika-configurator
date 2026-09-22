import argparse
import getpass

from rich.console import Console

from telco.config import describe_router, get_router
from telco.router_client import connected_router
from telco.status import firmware_table, get_status, interfaces_table, wireguard_table


def run(args: argparse.Namespace) -> None:
    router_config = get_router(args.router)
    password = getpass.getpass(f"Passwort für '{describe_router(router_config)}': ")

    with connected_router(router_config, password) as router:
        firmware, interfaces, wireguard = get_status(router)

    console = Console()
    console.print(firmware_table(firmware))
    console.print(interfaces_table(interfaces))
    console.print(wireguard_table(wireguard))
