from pytonika import Router


def get_device_info(router: Router) -> tuple[str | None, str | None]:
    """Liest MAC-Adresse und internen Gerätenamen des Routers (z.B. 'RUT260')."""
    response = router.firmware._api_client.get("/system/device/status")
    data = response.get("data", {})

    device_name = data.get("static", {}).get("device_name")

    raw_mac = data.get("mnfinfo", {}).get("mac")
    mac = ":".join(raw_mac[i : i + 2] for i in range(0, len(raw_mac), 2)) if raw_mac else None

    return mac, device_name
