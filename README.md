# TelCo (Teltonika Configurator)

Desktop-Tool zur Remote-Konfiguration von Teltonika-Routern (RutOS), in Rust mit egui. Neubau des
Python-Tools `teltonika-configurator` auf Basis von [evergreen-ui](https://github.com/roggiii/evergreen-ui):
UI-freie Logik, dünne UI-Schicht, Tests, ein lokaler CI-Befehl, Installer, signierte Auto-Updates.

## Funktionen

- **Letzte Verbindungen**: bekannte Router, aktiver Router (gilt für alle Aktionen), Handeingabe.
  MAC und Gerätename (z.B. RUT260) werden nach der ersten Verbindung automatisch ergänzt.
- **Router scannen**: echter ARP-Scan (`pnet`) über einen Start-/Ende-IP-Bereich, max. 1024 Adressen,
  Vorschläge aus eigenen Subnetzen, zuletzt gescannten Bereichen und Subnetzen bekannter Router.
  Treffer nach Teltonika-MAC-Präfix `20:97:27` und `00:1E:42`.
- **Status**: Firmware, Interfaces, WireGuard-Konfiguration (RutOS liefert per REST keinen Live-Tunnelstatus).
- **WireGuard importieren**: `.conf` laden, Vorschau ohne Router-Kontakt, Instanz- und Peer-Name wählbar.
  Existiert der Instanz-Name schon am Router, wird abgebrochen und **nichts überschrieben**.
- **Passwörter werden nie gespeichert**: Abfrage pro Router einmal je Sitzung, nur im Arbeitsspeicher.

## Aufbau

| Pfad | Inhalt |
|---|---|
| `crates/core` | Zustand und `Command`s, `.conf`-Parser und Payloads, Scan-Logik (Adressbereiche, ARP-/ipconfig-Parser). Kennt weder UI noch Netzwerk. |
| `crates/router` | RutOS-REST-Client (`ureq`, selbstsigniertes Zertifikat erlaubt), Router-Operationen hinter einem `Api`-Trait (Tests mit Fake-Router), ARP-Scan. |
| `crates/ui` | Die egui-Oberfläche. Der Zustand ändert sich nur über `Command`. |
| `crates/update` | Signierter Self-Updater (aus evergreen-ui). |
| `apps/telco` | Die ausführbare App. |
| `xtask` | `cargo xtask ci`, `keygen`, `update-payload`. |

## Entwicklung

```sh
cargo run -p telco
cargo xtask ci        # fmt --check, clippy -D warnings, test
```

**Windows**: Zum Bauen wird `Packet.lib` aus dem [Npcap SDK](https://npcap.com/#download) gebraucht
(Ordner `Lib\x64` in die Umgebungsvariable `LIB`). Zum Laufen braucht der ARP-Scan die
[Npcap](https://npcap.com)-Runtime; ohne sie fällt TelCo auf Ping-Sweep + `arp -a` zurück.

## Updates einrichten

`UPDATE_REPO` in `crates/core/src/lib.rs` steht auf `owner/telco` (Updates aus). Eigenes Repo eintragen,
`cargo xtask keygen <datei>` ausführen, den öffentlichen Schlüssel als `UPDATE_PUBLIC_KEY` einsetzen und den
privaten als GitHub-Secret `EVERGREEN_UPDATE_KEY` hinterlegen. Release: `git tag v0.1.0 && git push --tags`.
