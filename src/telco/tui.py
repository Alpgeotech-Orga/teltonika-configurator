import io
import tkinter as tk
from contextlib import redirect_stdout
from ipaddress import ip_network
from pathlib import Path
from tkinter import filedialog

from rich.console import Group
from rich.table import Table
from textual import events, on, work
from textual.app import App, ComposeResult
from textual.binding import Binding
from textual.containers import Horizontal, Vertical, VerticalScroll
from textual.screen import ModalScreen, Screen
from textual.widgets import Button, Footer, Header, Input, Label, ListItem, ListView, Static

from telco.config import (
    RouterConfig,
    describe_router,
    format_connection_header,
    format_connection_row,
    get_active_router,
    get_cidr_history,
    get_last_scan_range,
    get_router_by_host,
    load_routers,
    set_active_router,
    set_last_scan_range,
    upsert_router_by_host,
)
from telco.router_client import connected_router
from telco.scan import get_local_subnets, scan_ip_range, suggested_range
from telco.status import firmware_table, get_status, interfaces_table, wireguard_table
from telco.wireguard import (
    NameCollisionError,
    RouterApiError,
    apply_wireguard_import,
    check_interface_available,
    parse_wireguard_conf,
    validate_interface_name,
)

BACK_BINDING = Binding("escape", "app.pop_screen", "Zurück")


def _read_system_clipboard() -> str:
    """Liest den OS-Zwischenspeicher (nicht den internen Textual-Clipboard) für Rechtsklick-Einfügen."""
    root = tk.Tk()
    root.withdraw()
    try:
        return root.clipboard_get()
    except tk.TclError:
        return ""
    finally:
        root.destroy()


def _pick_conf_file() -> str:
    """Öffnet den nativen Windows-Dateidialog zur Auswahl einer WireGuard-.conf-Datei."""
    root = tk.Tk()
    root.withdraw()
    root.attributes("-topmost", True)
    root.update()
    try:
        return filedialog.askopenfilename(
            parent=root,
            title="WireGuard-Konfiguration wählen",
            filetypes=[("WireGuard-Konfiguration", "*.conf"), ("Alle Dateien", "*.*")],
        )
    finally:
        root.destroy()


def hint_bar(text: str) -> Static:
    """Voller, farbig hinterlegter Hinweis-Balken (z.B. 'was macht dieser Screen'), einheitlich
    auf allen Unterfenstern verwendet."""
    return Static(f"●  {text}", classes="hint-bar")


def _load_routers_safe(app: App) -> list[RouterConfig] | None:
    buffer = io.StringIO()
    try:
        with redirect_stdout(buffer):
            return load_routers()
    except SystemExit:
        app.notify(buffer.getvalue().strip() or "routers.toml fehlt oder ist leer.", severity="error")
        return None


class ActiveRouterBar(Static):
    """Balken am unteren Bildschirmrand mit dem aktiven Router, wiederverwendet auf mehreren Screens."""

    DEFAULT_CSS = """
    ActiveRouterBar {
        height: 1;
        padding: 0 2;
        content-align: left middle;
        color: black;
        text-style: bold;
    }
    """

    def __init__(self, router: RouterConfig | None = None) -> None:
        super().__init__("")
        self._router = router

    def on_mount(self) -> None:
        self.refresh_router(self._router)

    def refresh_router(self, router: RouterConfig | None) -> None:
        self._router = router
        if router:
            self.update(
                f"●  Aktiver Router:  {router.device_name or '?'}   "
                f"IP: {router.host}   MAC: {router.mac or '?'}"
            )
            self.styles.background = "green"
        else:
            self.update("●  Kein aktiver Router — unter 'Letzte Verbindungen' oder 'Router scannen' einen auswählen.")
            self.styles.background = "darkorange"


class BottomBar(Vertical):
    """Dockt Footer + ActiveRouterBar zusammen an den unteren Rand, damit sie sich nicht überlappen
    (mehrere einzeln 'dock: bottom'-gesetzte Widgets landen in Textual sonst exakt übereinander)."""

    DEFAULT_CSS = """
    BottomBar {
        dock: bottom;
        height: auto;
    }
    """


class PasswordPromptScreen(ModalScreen[str | None]):
    # Eigene Escape-Bindung statt der generischen BACK_BINDING ("app.pop_screen"): diese
    # ModalScreen liefert ihr Ergebnis nur über dismiss() an den wartenden Aufrufer zurück.
    # "app.pop_screen" entfernt den Screen zwar auch, ruft dismiss()/den Callback aber NIE auf
    # — der Aufrufer (z.B. StatusScreen._got_password) hätte dann nie erfahren, dass
    # abgebrochen wurde, und wäre auf "Lade..." hängen geblieben.
    BINDINGS = [Binding("escape", "cancel", "Zurück")]

    DEFAULT_CSS = """
    PasswordPromptScreen #router-info {
        border: round $primary;
        padding: 1 2;
        margin-bottom: 1;
        width: auto;
    }
    PasswordPromptScreen #password-input {
        width: 30;
        margin-bottom: 1;
    }
    """

    def __init__(self, router_label: str) -> None:
        super().__init__()
        self.router_label = router_label

    def compose(self) -> ComposeResult:
        yield Vertical(
            Static(f"[b]Router[/b]  {self.router_label}", id="router-info"),
            Label("Passwort:"),
            Input(password=True, id="password-input"),
            Horizontal(
                Button("Abbrechen", id="cancel"),
                Button("OK", id="ok", variant="success"),
            ),
        )
        yield BottomBar(Footer(), ActiveRouterBar(self.app.active_router))

    def action_cancel(self) -> None:
        self.dismiss(None)

    def on_input_submitted(self, event: Input.Submitted) -> None:
        self.dismiss(event.value)

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "ok":
            self.dismiss(self.query_one("#password-input", Input).value)
        else:
            self.dismiss(None)


class HoverListItem(ListItem):
    """ListItem, das per Maus-Hover (nicht nur Pfeiltasten) die Markierung der ListView
    mitzieht. ListItem selbst stoppt Enter/Leave für sein eigenes Hover-Highlight, sie
    bubbeln also nicht zum Screen hoch — deshalb ein eigener, lokaler Handler."""

    @on(events.Enter)
    def _handle_hover(self, event: events.Enter) -> None:
        list_view = self.parent
        if isinstance(list_view, ListView):
            try:
                list_view.index = list_view.children.index(self)
            except ValueError:
                pass


MENU_SECTIONS = [
    (
        "Router-Verwaltung",
        [
            ("scan", "Netzwerk scannen", "magenta", "Netzwerk nach neuen Teltonika-Routern durchsuchen und hinzufügen."),
            ("routers", "Letzte Verbindungen", "cyan", "Bereits bekannte Router auswählen und als aktiven Router setzen."),
        ],
    ),
    (
        "Router-Befehle",
        [
            ("status", "Status", "green", "Firmware- und Interface-Status des aktiven Routers anzeigen."),
            ("wireguard", "WireGuard importieren", "yellow", "Eine WireGuard-.conf-Datei auf den aktiven Router einspielen."),
        ],
    ),
]
QUIT_ITEM = ("quit", "Beenden", "red", "TelCo beenden.")
MENU_ITEMS = [item for _, items in MENU_SECTIONS for item in items] + [QUIT_ITEM]
MENU_INFO = {item_id: (label, color, description) for item_id, label, color, description in MENU_ITEMS}


class MainMenuScreen(Screen):
    DEFAULT_CSS = """
    MainMenuScreen #menu-list {
        width: 38;
        background: $surface;
        padding: 1 0;
    }
    MainMenuScreen #menu-list ListItem {
        padding: 0 2;
    }
    MainMenuScreen #menu-list > ListItem.-highlight {
        background: transparent;
    }
    MainMenuScreen #menu-list:focus > ListItem.-highlight {
        background: $accent;
        color: black;
        text-style: bold;
    }
    MainMenuScreen ListItem.menu-section-label {
        background: $primary;
        color: black;
        text-style: bold;
        margin: 1 0;
    }
    MainMenuScreen #menu-description {
        padding: 1 2;
        border: panel green;
        border-title-align: center;
        border-title-color: black;
        border-title-background: green;
        border-title-style: bold;
        width: 1fr;
        color: $text-muted;
    }
    """

    def compose(self) -> ComposeResult:
        yield Header()
        list_items: list[ListItem] = []
        for section_title, entries in MENU_SECTIONS:
            list_items.append(ListItem(Label(section_title), classes="menu-section-label", disabled=True))
            list_items.extend(
                HoverListItem(Label(f"[{color}]■[/{color}] {label}"), id=item_id)
                for item_id, label, color, _ in entries
            )
        list_items.append(ListItem(Label(""), disabled=True))
        list_items.append(
            HoverListItem(Label(f"[{QUIT_ITEM[2]}]■[/{QUIT_ITEM[2]}] {QUIT_ITEM[1]}"), id=QUIT_ITEM[0])
        )
        yield Horizontal(
            ListView(*list_items, id="menu-list"),
            Static("", id="menu-description"),
        )
        yield BottomBar(Footer(), ActiveRouterBar())

    def on_mount(self) -> None:
        self._refresh_active_router()
        self._update_description(MENU_ITEMS[0][0])

    def on_screen_resume(self) -> None:
        self._refresh_active_router()

    def on_list_view_highlighted(self, event: ListView.Highlighted) -> None:
        if event.item is not None:
            self._update_description(str(event.item.id))

    def _update_description(self, item_id: str) -> None:
        label, color, description = MENU_INFO.get(item_id, ("", "green", ""))
        panel = self.query_one("#menu-description", Static)
        panel.border_title = f" {label} "
        panel.styles.border = ("panel", color)
        panel.styles.border_title_background = color
        panel.update(description)

    def _refresh_active_router(self) -> None:
        self.query_one(ActiveRouterBar).refresh_router(self.app.active_router)

    def on_list_view_selected(self, event: ListView.Selected) -> None:
        item_id = event.item.id
        if item_id == "status":
            self._with_active_router(lambda rc: self.app.push_screen(StatusScreen(rc)))
        elif item_id == "routers":
            self.app.push_screen(RoutersListScreen())
        elif item_id == "scan":
            self.app.push_screen(ScanScreen())
        elif item_id == "wireguard":
            self._with_active_router(lambda rc: self.app.push_screen(WireguardImportScreen(rc)))
        elif item_id == "quit":
            self.app.exit()

    def _with_active_router(self, action) -> None:
        router = self.app.active_router
        if router is None:
            self.app.notify("Bitte zuerst einen Router auswählen (Letzte Verbindungen oder Scannen).", severity="warning")
            return
        action(router)


class RoutersListScreen(Screen):
    BINDINGS = [BACK_BINDING]

    DEFAULT_CSS = """
    RoutersListScreen #routers-header {
        background: $primary;
        color: black;
        text-style: bold;
        padding: 0 1;
    }
    RoutersListScreen ListView ListItem {
        padding: 0 1;
    }
    RoutersListScreen ListView:focus > ListItem.-highlight {
        background: $accent;
        color: black;
        text-style: bold;
    }
    """

    def compose(self) -> ComposeResult:
        yield Header()
        self.routers = sorted(_load_routers_safe(self.app) or [], key=lambda r: r.last_connected or "", reverse=True)
        if self.routers:
            yield hint_bar("Auswahl setzt den Router als aktiven Router für alle Aktionen.")
            yield Static(format_connection_header(), id="routers-header")
            yield ListView(
                *[ListItem(Label(format_connection_row(r)), id=f"router-{i}") for i, r in enumerate(self.routers)]
            )
        else:
            yield Static("Keine Router konfiguriert.")
        yield Footer()

    def on_list_view_selected(self, event: ListView.Selected) -> None:
        index = int(str(event.item.id).removeprefix("router-"))
        router = self.routers[index]
        self.app.active_router = router
        set_active_router(router.host)
        self.app.notify(f"Aktiver Router: {describe_router(router)}")
        self.app.pop_screen()


class StatusScreen(Screen):
    BINDINGS = [BACK_BINDING]

    def __init__(self, router_config: RouterConfig) -> None:
        super().__init__()
        self.router_config = router_config

    def compose(self) -> ComposeResult:
        yield Header()
        yield hint_bar("Firmware-, Interface- und WireGuard-Status des aktiven Routers.")
        yield VerticalScroll(Static("Lade...", id="status-body"))
        yield BottomBar(Footer(), ActiveRouterBar(self.router_config))

    def on_mount(self) -> None:
        cached = self.app.password_cache.get(self.router_config.host)
        if cached:
            self._load(cached)
        else:
            self.app.push_screen(PasswordPromptScreen(describe_router(self.router_config)), self._got_password)

    def _got_password(self, password: str | None) -> None:
        if not password:
            self.app.pop_screen()
            return
        self._load(password)

    @work(thread=True)
    def _load(self, password: str) -> None:
        try:
            with connected_router(self.router_config, password) as router:
                self.app.password_cache[self.router_config.host] = password
                firmware, interfaces, wireguard = get_status(router)
            renderable = Group(firmware_table(firmware), interfaces_table(interfaces), wireguard_table(wireguard))
        except Exception as error:  # Anzeige jedes Verbindungs-/API-Fehlers statt App-Absturz
            self.app.password_cache.pop(self.router_config.host, None)
            renderable = f"Fehler: {error}"
        self.app.call_from_thread(self.query_one("#status-body", Static).update, renderable)


class WireguardImportScreen(Screen):
    BINDINGS = [BACK_BINDING]

    DEFAULT_CSS = """
    WireguardImportScreen #path-input {
        width: 1fr;
    }
    """

    def __init__(self, router_config: RouterConfig) -> None:
        super().__init__()
        self.router_config = router_config

    def compose(self) -> ComposeResult:
        yield Header()
        yield hint_bar("Wähle eine WireGuard-.conf-Datei, um sie auf den aktiven Router zu importieren.")
        yield Vertical(
            Label(f"WireGuard-Import auf '{describe_router(self.router_config)}' – .conf-Datei:"),
            Horizontal(
                Input(placeholder="z.B. wgtest.conf", id="path-input"),
                Button("Durchsuchen...", id="browse"),
            ),
        )
        yield BottomBar(Footer(), ActiveRouterBar(self.router_config))

    def on_input_submitted(self, event: Input.Submitted) -> None:
        self._start(event.value)

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "browse":
            self._browse()

    @work(thread=True)
    def _browse(self) -> None:
        try:
            path_str = _pick_conf_file()
        except Exception as error:
            self.app.call_from_thread(
                self.app.notify, f"Dateidialog fehlgeschlagen: {error}", severity="error"
            )
            return
        self.app.call_from_thread(self._file_picked, path_str)

    def _file_picked(self, path_str: str) -> None:
        if not path_str:
            return
        self.query_one("#path-input", Input).value = path_str
        self._start(path_str)

    def _start(self, path_str: str) -> None:
        path = Path(path_str.strip())
        if not path.is_file():
            self.app.notify(f"Datei nicht gefunden: {path}", severity="error")
            return
        try:
            interface, peers = parse_wireguard_conf(path)
        except ValueError as error:
            self.app.notify(str(error), severity="error")
            return

        self.app.push_screen(WireguardPreviewScreen(interface, peers, self.router_config))


def _format_preview(interface: dict, peers: list) -> Group:
    iface_table = Table(title="Interface", show_header=False, expand=False)
    iface_table.add_column("Feld", style="bold cyan")
    iface_table.add_column("Wert", style="white")
    iface_table.add_row("PrivateKey", interface.get("PrivateKey", "-"))
    iface_table.add_row("Address", interface.get("Address", "-"))
    iface_table.add_row("ListenPort", interface.get("ListenPort", "-"))
    iface_table.add_row("DNS", interface.get("DNS", "-"))

    tables = [iface_table]
    for index, peer in enumerate(peers, start=1):
        peer_table = Table(title=f"Peer {index}", show_header=False, expand=False)
        peer_table.add_column("Feld", style="bold cyan")
        peer_table.add_column("Wert", style="white")
        peer_table.add_row("PublicKey", peer.get("PublicKey", "-"))
        peer_table.add_row("AllowedIPs", peer.get("AllowedIPs", "-"))
        peer_table.add_row("Endpoint", peer.get("Endpoint", "-"))
        peer_table.add_row("PersistentKeepalive", peer.get("PersistentKeepalive", "-"))
        peer_table.add_row(
            "PresharedKey", "[green]gesetzt[/green]" if peer.get("PresharedKey") else "[dim]-[/dim]"
        )
        tables.append(peer_table)

    return Group(*tables)


DEFAULT_TUNNEL_NAME = "Station"
DEFAULT_PEER_NAME = "Cloud"


class WireguardPreviewScreen(Screen):
    # Eigene Bindung statt BACK_BINDING: von hier soll "Zurück" direkt zum Hauptmenü
    # springen, nicht nur einen Schritt zur Dateiauswahl zurück (die überspringen wir).
    BINDINGS = [Binding("escape", "back_to_menu", "Zurück")]

    DEFAULT_CSS = """
    WireguardPreviewScreen #name-inputs Input {
        width: 20;
        margin-right: 2;
    }
    WireguardPreviewScreen #preview-box {
        height: auto;
        max-height: 20;
    }
    """

    def __init__(
        self,
        interface: dict,
        peers: list,
        router_config: RouterConfig,
    ) -> None:
        super().__init__()
        self.interface = interface
        self.peers = peers
        self.router_config = router_config
        self.tunnel_name = DEFAULT_TUNNEL_NAME
        self.peer_name = DEFAULT_PEER_NAME

    def compose(self) -> ComposeResult:
        yield Header()
        yield hint_bar("Namen anpassen und mit 'Einspielen' bestätigen, um die Werte auf den Router anzuwenden.")
        yield Horizontal(
            Vertical(Label("Instanz-Name:"), Input(value=DEFAULT_TUNNEL_NAME, id="tunnel-name-input")),
            Vertical(Label("Peer-Name:"), Input(value=DEFAULT_PEER_NAME, id="client-name-input")),
            id="name-inputs",
        )
        yield VerticalScroll(Static(_format_preview(self.interface, self.peers)), id="preview-box")
        yield Horizontal(
            Button("Abbrechen", id="cancel"),
            Button("Einspielen", id="confirm", variant="success"),
        )
        yield BottomBar(Footer(), ActiveRouterBar(self.router_config))

    def action_back_to_menu(self) -> None:
        self.app.pop_screen()
        self.app.pop_screen()

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "cancel":
            self.action_back_to_menu()
        elif event.button.id == "confirm":
            self._confirm()

    def _confirm(self) -> None:
        tunnel_name = self.query_one("#tunnel-name-input", Input).value.strip()
        peer_name = self.query_one("#client-name-input", Input).value.strip()
        if not tunnel_name or not peer_name:
            self.app.notify("Instanz-Name und Peer-Name dürfen nicht leer sein.", severity="error")
            return
        try:
            validate_interface_name(tunnel_name)
        except ValueError as error:
            self.app.notify(str(error), severity="error")
            return

        self.tunnel_name = tunnel_name
        self.peer_name = peer_name

        cached = self.app.password_cache.get(self.router_config.host)
        if cached:
            self._check_and_apply(cached)
        else:
            self.app.push_screen(PasswordPromptScreen(describe_router(self.router_config)), self._got_password)

    def _got_password(self, password: str | None) -> None:
        if not password:
            self.app.notify("Abgebrochen (kein Passwort).", severity="warning")
            return
        self._check_and_apply(password)

    @work(thread=True)
    def _check_and_apply(self, password: str) -> None:
        try:
            with connected_router(self.router_config, password) as router:
                self.app.password_cache[self.router_config.host] = password
                existing = router.wireguard.get_wireguard_config()
                check_interface_available(existing.get("data", []), self.tunnel_name)
                apply_wireguard_import(router, self.tunnel_name, self.interface, self.peers, self.peer_name)
        except NameCollisionError as error:
            # Kollision ist kein Verbindungsfehler - Passwort bleibt zwischengespeichert.
            self.app.call_from_thread(self.app.notify, str(error), severity="error")
            return
        except RouterApiError as error:
            self.app.call_from_thread(
                self.app.notify, f"Fehler bei {error.action}: {error.details}", severity="error"
            )
            return
        except Exception as error:
            self.app.password_cache.pop(self.router_config.host, None)
            self.app.call_from_thread(self.app.notify, f"Fehler: {error}", severity="error")
            return

        def on_success() -> None:
            self.app.notify(f"'{self.tunnel_name}' mit {len(self.peers)} Peer(s) eingespielt.")
            self.app.pop_screen()
            self.app.pop_screen()

        self.app.call_from_thread(on_success)


class ScanScreen(Screen):
    BINDINGS = [BACK_BINDING]

    DEFAULT_CSS = """
    ScanScreen #cidr-suggestions {
        height: auto;
        margin-bottom: 1;
    }
    ScanScreen #cidr-suggestions Button {
        margin-right: 1;
        min-width: 3;
    }
    ScanScreen #range-inputs {
        height: auto;
    }
    ScanScreen #range-inputs Input {
        width: 1fr;
    }
    """

    def __init__(self) -> None:
        super().__init__()
        self.found: list[tuple[str, str]] = []
        self.suggestions: list[str] = []

    def compose(self) -> ComposeResult:
        yield Header()
        yield hint_bar("Subnetz wählen oder Start-/End-IP anpassen, um nach Teltonika-Routern zu suchen.")
        last_range = get_last_scan_range()
        yield Vertical(
            Horizontal(id="cidr-suggestions"),
            Horizontal(
                Input(
                    placeholder="Start-IP, z.B. 192.168.50.1",
                    id="start-ip-input",
                    value=last_range[0] if last_range else "",
                ),
                Input(
                    placeholder="End-IP, z.B. 192.168.50.254",
                    id="end-ip-input",
                    value=last_range[1] if last_range else "",
                ),
                Button("Scannen", id="scan-button", variant="success"),
                id="range-inputs",
            ),
            ListView(id="scan-results"),
        )
        yield Footer()

    def on_mount(self) -> None:
        self._load_suggestions()

    @work(thread=True)
    def _load_suggestions(self) -> None:
        local_subnets = get_local_subnets()
        known_subnets = self._known_router_subnets()
        history = get_cidr_history()

        # Lokale Subnetze, die schon mal einen Router geliefert haben, zuerst
        # (bei mehreren Netzwerkkarten ist sonst z.B. ein VPN-Adapter der Default).
        proven_local = [c for c in local_subnets if c in known_subnets or c in history]
        ordered_local = proven_local + [c for c in local_subnets if c not in proven_local]

        suggestions: list[str] = []
        for cidr in (*ordered_local, *history, *known_subnets):
            if cidr not in suggestions:
                suggestions.append(cidr)
        suggestions = suggestions[:6]

        self.app.call_from_thread(self._show_suggestions, suggestions, ordered_local)

    def _known_router_subnets(self) -> list[str]:
        subnets: list[str] = []
        for router in _load_routers_safe(self.app) or []:
            try:
                cidr = str(ip_network(f"{router.host}/24", strict=False))
            except ValueError:
                continue
            if cidr not in subnets:
                subnets.append(cidr)
        return subnets

    def _show_suggestions(self, suggestions: list[str], local_subnets: list[str]) -> None:
        self.suggestions = suggestions
        row = self.query_one("#cidr-suggestions", Horizontal)
        for index, cidr in enumerate(suggestions):
            is_local = cidr in local_subnets
            row.mount(Button(cidr, id=f"suggest-{index}", variant="success" if is_local else "default"))
        # Nicht überschreiben, wenn schon ein zuletzt genutzter (ggf. von Hand angepasster)
        # Bereich vorbefüllt wurde — der hat Vorrang vor dem automatisch erkannten Subnetz.
        if local_subnets and get_last_scan_range() is None:
            self._fill_range(local_subnets[0])

    def _fill_range(self, cidr: str) -> None:
        start, end = suggested_range(cidr)
        self.query_one("#start-ip-input", Input).value = start
        self.query_one("#end-ip-input", Input).value = end

    def on_button_pressed(self, event: Button.Pressed) -> None:
        button_id = event.button.id or ""
        if button_id.startswith("suggest-"):
            cidr = self.suggestions[int(button_id.removeprefix("suggest-"))]
            self._fill_range(cidr)
        elif button_id == "scan-button":
            self._submit_range()

    def on_input_submitted(self, event: Input.Submitted) -> None:
        if event.input.id in ("start-ip-input", "end-ip-input"):
            self._submit_range()

    def _submit_range(self) -> None:
        start_ip = self.query_one("#start-ip-input", Input).value.strip()
        end_ip = self.query_one("#end-ip-input", Input).value.strip()
        if start_ip and end_ip:
            set_last_scan_range(start_ip, end_ip)
            self._start_range_scan(start_ip, end_ip)

    def _start_range_scan(self, start_ip: str, end_ip: str) -> None:
        self.app.notify(f"Scanne {start_ip} – {end_ip} ...")
        self.query_one("#scan-results", ListView).clear()
        self._scan(start_ip, end_ip)

    @work(thread=True)
    def _scan(self, start_ip: str, end_ip: str) -> None:
        try:
            found = scan_ip_range(start_ip, end_ip)
        except Exception as error:
            self.app.call_from_thread(self.app.notify, f"Fehler: {error}", severity="error")
            return

        def show_results() -> None:
            self.found = found
            results = self.query_one("#scan-results", ListView)
            if not found:
                self.app.notify("Keine Teltonika-Router gefunden.", severity="warning")
                return
            self.app.notify(f"{len(found)} Treffer gefunden – auswählen zum Hinzufügen:")
            for index, (ip, mac) in enumerate(found):
                results.append(ListItem(Label(f"{ip}  ({mac})"), id=f"result-{index}"))
            results.focus()

        self.app.call_from_thread(show_results)

    def on_list_view_selected(self, event: ListView.Selected) -> None:
        index = int(str(event.item.id).removeprefix("result-"))
        ip, mac = self.found[index]
        self.app.push_screen(AddRouterScreen(ip, mac))


class AddRouterScreen(Screen):
    BINDINGS = [BACK_BINDING]

    DEFAULT_CSS = """
    AddRouterScreen #router-info {
        border: round $primary;
        padding: 1 2;
        margin-bottom: 1;
        width: auto;
    }
    AddRouterScreen #username-input {
        width: 30;
        margin-bottom: 1;
    }
    """

    def __init__(self, host: str, mac: str) -> None:
        super().__init__()
        self.host = host
        self.mac = mac

    def compose(self) -> ComposeResult:
        yield Header()
        yield hint_bar("Speichern setzt den Router auch direkt als aktiven Router.")
        yield Vertical(
            Static(f"[b]IP[/b]   {self.host}\n[b]MAC[/b]  {self.mac}", id="router-info"),
            Label("Username:"),
            Input(value="admin", id="username-input"),
            Button("Speichern", id="save", variant="success"),
            Static("", id="add-message"),
        )
        yield Footer()

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id != "save":
            return

        username = self.query_one("#username-input", Input).value.strip() or "admin"

        new_router = RouterConfig(name=self.host, host=self.host, username=username, mac=self.mac)
        overwritten = upsert_router_by_host(new_router)

        self.app.active_router = get_router_by_host(self.host) or new_router
        set_active_router(self.host)

        if overwritten:
            self.app.notify(f"'{self.host}' war bereits konfiguriert – Eintrag überschrieben und aktiviert.")
        else:
            self.app.notify(f"'{self.host}' hinzugefügt und als aktiver Router ausgewählt.")
        self.app.pop_screen()
        self.app.pop_screen()


class TelcoApp(App):
    TITLE = "TelCo"
    CSS = """
    .hint-bar {
        background: $accent;
        color: black;
        text-style: bold;
        padding: 1 2;
        margin-bottom: 1;
    }
    """

    def __init__(self) -> None:
        super().__init__()
        # Nur im RAM dieser TUI-Session, nie persistiert – pro Router-Host, damit man
        # bei mehreren Aktionen gegen denselben Router nicht jedes Mal neu gefragt wird.
        self.password_cache: dict[str, str] = {}
        # Der aktive Router überdauert die Sitzung (siehe telco.config.STATE_FILE),
        # gilt für alle Aktionen, bis ein anderer Router ausgewählt wird.
        self.active_router: RouterConfig | None = get_active_router()

    def on_mount(self) -> None:
        self.push_screen(MainMenuScreen())

    def on_click(self, event: events.Click) -> None:
        # Rechtsklick fügt den OS-Zwischenspeicher in das fokussierte Eingabefeld ein.
        if event.button != 3:
            return
        target = self.focused
        if isinstance(target, Input):
            text = _read_system_clipboard()
            if text:
                start, end = target.selection
                target.replace(text, start, end)


def run_tui() -> None:
    TelcoApp().run()
