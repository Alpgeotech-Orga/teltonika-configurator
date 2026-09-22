import tkinter as tk
from tkinter import ttk


def _field_row(parent: tk.Widget, row: int, label: str, value: str) -> None:
    ttk.Label(parent, text=label, font=("", 9, "bold")).grid(row=row, column=0, sticky="ne", padx=(0, 8), pady=2)
    ttk.Label(parent, text=value or "-", wraplength=420, justify="left").grid(row=row, column=1, sticky="nw", pady=2)


def confirm_wireguard_import(
    interface_name: str,
    interface: dict[str, str],
    peers: list[dict[str, str]],
) -> bool:
    result = {"confirmed": False}

    root = tk.Tk()
    root.title("WireGuard Import – Vorschau")
    root.resizable(False, False)

    container = ttk.Frame(root, padding=16)
    container.grid(sticky="nsew")

    ttk.Label(container, text=f"Interface '{interface_name}'", font=("", 11, "bold")).grid(
        row=0, column=0, sticky="w", pady=(0, 10)
    )

    iface_frame = ttk.LabelFrame(container, text="Interface", padding=10)
    iface_frame.grid(row=1, column=0, sticky="ew", pady=(0, 10))
    _field_row(iface_frame, 0, "PrivateKey", interface.get("PrivateKey", ""))
    _field_row(iface_frame, 1, "Address", interface.get("Address", ""))
    _field_row(iface_frame, 2, "ListenPort", interface.get("ListenPort", ""))
    _field_row(iface_frame, 3, "DNS", interface.get("DNS", ""))

    peers_frame = ttk.LabelFrame(container, text=f"Peers ({len(peers)})", padding=10)
    peers_frame.grid(row=2, column=0, sticky="ew", pady=(0, 14))

    for index, peer in enumerate(peers):
        peer_frame = ttk.Frame(peers_frame, padding=(0, 4))
        peer_frame.grid(row=index, column=0, sticky="ew")
        if index > 0:
            ttk.Separator(peers_frame, orient="horizontal").grid(row=index, column=0, sticky="ew", pady=4)
            peer_frame.grid(row=index, column=0, sticky="ew", pady=(8, 0))

        ttk.Label(peer_frame, text=f"Peer {index + 1}", font=("", 9, "bold", "italic")).grid(
            row=0, column=0, columnspan=2, sticky="w"
        )
        _field_row(peer_frame, 1, "PublicKey", peer.get("PublicKey", ""))
        _field_row(peer_frame, 2, "AllowedIPs", peer.get("AllowedIPs", ""))
        _field_row(peer_frame, 3, "Endpoint", peer.get("Endpoint", ""))
        _field_row(peer_frame, 4, "PersistentKeepalive", peer.get("PersistentKeepalive", ""))
        _field_row(peer_frame, 5, "PresharedKey", "gesetzt" if peer.get("PresharedKey") else "-")

    def on_confirm() -> None:
        result["confirmed"] = True
        root.destroy()

    def on_cancel() -> None:
        result["confirmed"] = False
        root.destroy()

    button_row = ttk.Frame(container)
    button_row.grid(row=3, column=0, sticky="e")
    ttk.Button(button_row, text="Abbrechen", command=on_cancel).grid(row=0, column=0, padx=(0, 8))
    ttk.Button(button_row, text="Einspielen", command=on_confirm).grid(row=0, column=1)

    root.protocol("WM_DELETE_WINDOW", on_cancel)
    root.eval("tk::PlaceWindow . center")
    root.mainloop()

    return result["confirmed"]
