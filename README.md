# TelCo (Teltonika Configurator)

CLI-/TUI-Tool zur Remote-Konfiguration von im Netzwerk erreichbaren Teltonika-Routern. WireGuard-Import ist die erste Funktion, weitere sollen folgen.

## Setup

```
uv sync
cp routers.example.toml routers.toml
```

- `routers.toml` befüllen: Name, Host, Username je Router — manuell, oder per Netzwerk-Scan (`routers scan` bzw. "Router scannen" in der TUI)
- **Passwörter werden nicht gespeichert** — interaktive Abfrage bei jeder Verbindung (CLI: `getpass`, TUI: Passwort-Dialog), nur im RAM der laufenden Sitzung, nie auf Platte
- Nur ein Router konfiguriert → automatisch verwendet; mehrere Router → `--router <name>` nötig
- Nach erster erfolgreicher Verbindung: MAC-Adresse + interner Gerätename (z.B. "RUT260") automatisch in `routers.toml` ergänzt — sichtbar unter "Letzte Verbindungen" (TUI) bzw. `routers list`

## TUI

Ganz ohne Argumente (`uv run telco`) startet eine interaktive TUI mit denselben Funktionen als Menü:

- Menü links, gruppiert: **Router-Verwaltung** (Letzte Verbindungen, Router scannen), **Router-Befehle** (Status, WireGuard importieren)
- Rechts daneben: Kurzbeschreibung des markierten Eintrags
- Unten: Leiste mit **aktivem Router** (Gerätename, IP, MAC) — auf Hauptmenü, Status- und WireGuard-Import-Screens
- Aktivierung: Klick in "Letzte Verbindungen", oder automatisch nach "Router scannen" → Hinzufügen
- Aktiver Router gilt für alle Aktionen, bis ein anderer gewählt wird; ohne aktiven Router nur ein Hinweis statt Absturz
- Auswahl übersteht TUI-Neustart (`.telco_state.toml`, lokal, nicht committet); Passwort bewusst nicht — Neuabfrage nach jedem Neustart
- "Router scannen": CIDR-Vorschläge als Buttons (lokale Subnetze per `ipconfig`, zuletzt gescannte Bereiche, Subnetze bekannter Router; bewährte Subnetze bevorzugt) — Klick befüllt nur Start-/End-IP-Feld, beide von Hand überschreibbar, Scan startet erst über Enter oder den Scannen-Button; max. 1024 Adressen zwischen Start und Ende
- "WireGuard importieren": Dateiauswahl (Pfad eintippen oder "Durchsuchen..." = nativer Windows-Dialog) → sofort Zusammenfassung der `.conf`-Datei, ganz ohne Router-Kontakt; Instanz-Name (Standard "Station") und Peer-Name (Standard "Cloud") frei wählbar — existiert der Instanz-Name bereits am Router, wird abgebrochen und **nichts überschrieben**; Passwortabfrage und Import erst nach Bestätigen
- Rechtsklick in Eingabefeldern: fügt echte Windows-Zwischenablage ein (nicht nur Textuals internen Clipboard)

## Befehle

```
uv run telco routers list
uv run telco routers scan <CIDR>
uv run telco status [--router NAME]
uv run telco wireguard import <datei>.conf [--router NAME] [--name IFACE_NAME]
```

- `routers list` — konfigurierte Router aus `routers.toml`
- `routers scan <CIDR>` — Netzwerkbereich (z.B. `192.168.50.0/24`, max. `/22`) nach Teltonika-Routern durchsuchen (MAC-Adresse/Vendor-OUI), Treffer direkt zu `routers.toml` hinzufügbar
- `status` — Firmware-, Interface- und WireGuard-Konfiguration des Routers
- `wireguard import` — WireGuard-`.conf`-Datei (wg-quick-Format) als Interface + Peer(s) auf den Router einspielen

## Build (.exe) / Release

```
uv run pyinstaller telco.spec --noconfirm
```

- Ergebnis: `dist/telco/telco.exe` + `dist/telco/_internal/` (kompletten Ordner weitergeben, keine Python-Installation nötig)
- `--onedir` statt `--onefile`: startet sofort statt sich bei jedem Aufruf erst in ein Temp-Verzeichnis zu entpacken
- Ohne Argumente startet die exe direkt die TUI, genau wie `uv run telco`
- `telco.spec` liegt im Projekt für reproduzierbare Rebuilds; enthält bereits alle Optionen (Name, Entry-Point, Konsole an), daher genügt `pyinstaller telco.spec` ohne weitere Flags
- `--noconfirm` überschreibt ein vorhandenes `dist/telco` ohne Rückfrage
- Vor einem Rebuild ggf. `dist/` und `build/` manuell löschen, falls PyInstaller mit `PermissionError` abbricht (z.B. wenn der Ordner in OneDrive/SharePoint synchronisiert wird und Dateien kurzzeitig gesperrt sind)
- Version wird nicht automatisch aus `pyproject.toml` in die exe übernommen — beim Release ggf. `version` in `pyproject.toml` manuell hochzählen

### GitHub Release (automatisch)

`.github/workflows/release.yml` baut die `.exe` bei jedem Git-Tag `vX.Y.Z` automatisch auf GitHub (Windows-Runner) und hängt sie als `telco-windows.zip` an ein neues GitHub Release an — kein lokaler Build nötig:

```
git tag v0.1.0
git push origin v0.1.0
```

- Download dann unter github.com/Alpgeotech-Orga/teltonika-configurator/releases
- Alternativ manuell auslösbar über den "Run workflow"-Button im GitHub-Actions-Tab (`workflow_dispatch`), ohne Tag

## Technische Hinweise

- RutOS leitet HTTP per 307 auf HTTPS um, selbstsigniertes Zertifikat → Verbindung immer über `https://` mit `verify_ssl=False` (`src/telco/router_client.py`)
- Router-Verbindung/Login/Logout zentral in `src/telco/router_client.py`; neue Funktionen als eigenes Modul unter `src/telco/commands/`, registriert in `src/telco/cli.py`
- Netzwerk-Scan (`src/telco/scan.py`): Ping-Sweep füllt Windows-ARP-Tabelle, `arp -a` geparst, gefiltert nach Teltonika-Vendor-Präfixen `20:97:27` (seit 2023) und `00:1E:42` (älter); lokale Subnetz-Vorschläge über `ipconfig` — reine Windows-Bordmittel, keine neue Dependency
- RutOS-REST-API bietet keinen eigenen WireGuard-Status-Endpoint (kein Handshake-Zeitpunkt, kein echter Tunnel-Durchsatz), live geprüft — `status`-Tabelle "WireGuard" zeigt deshalb nur Konfiguration (Interface, Adressen, Peers, Allowed IPs, Endpoint), keinen Live-Verbindungsstatus
- Einige Endpoints (z.B. `/system/device/status` für Gerätename/MAC) nicht in der offiziellen RutOS-API-Doku, live reverse-engineered (`src/telco/device_info.py`)
