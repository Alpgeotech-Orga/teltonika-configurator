from contextlib import contextmanager
from typing import Iterator

from pytonika import Router

from telco.config import RouterConfig, record_connection_info
from telco.device_info import get_device_info


@contextmanager
def connected_router(config: RouterConfig, password: str) -> Iterator[Router]:
    # RutOS redirects plain HTTP to HTTPS and uses a self-signed certificate,
    # so https:// + verify_ssl=False is required (not http://).
    router = Router(f"https://{config.host}/", verify=config.verify_ssl)
    router.authentication.login(config.username, password)
    try:
        try:
            mac, device_name = get_device_info(router)
            record_connection_info(config.name, mac, device_name)
        except Exception:
            pass  # Geräte-Info ist nur "nice to have", darf die eigentliche Aktion nicht blockieren.
        yield router
    finally:
        router.authentication.logout()
