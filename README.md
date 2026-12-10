# TelCo (Teltonika Configurator)

Desktop tool for configuring Teltonika routers (RutOS) remotely, written in Rust with egui. A rebuild of
the Python tool `teltonika-configurator` on top of [evergreen-ui](https://github.com/roggiii/evergreen-ui):
UI-free logic, a thin UI layer, tests, one local CI command, installers and signed auto-updates.

## Features

- **Recent connections**: known routers, the active router (used by all actions), manual entry.
  MAC and device name (e.g. RUT260) are filled in automatically after the first connection.
- **Scan for routers**: a real ARP scan (`pnet`) over a start/end IP range, at most 1024 addresses.
  Suggestions come from your own subnets, recently scanned ranges and the subnets of known routers.
  Hits are matched by the Teltonika MAC prefixes `20:97:27` and `00:1E:42`.
- **Status**: firmware, interfaces and WireGuard configuration (RutOS offers no live tunnel status over REST).
- **Import WireGuard**: load a `.conf`, preview it without contacting the router, choose instance and peer name.
  If the instance name already exists on the router, the import is aborted and **nothing is overwritten**.
- **Passwords are never stored**: asked once per router and session, kept in memory only.

## Layout

| Path | Contents |
|---|---|
| `crates/core` | State and `Command`s, `.conf` parser and payloads, scan logic (address ranges, ARP/ipconfig parsers). Knows neither UI nor network. |
| `crates/router` | RutOS REST client (`ureq`, self-signed certificates allowed), router operations behind an `Api` trait (tested with a fake router), ARP scan. |
| `crates/ui` | The egui interface. State changes only through `Command`. |
| `crates/update` | Signed self-updater (from evergreen-ui). |
| `apps/telco` | The executable app. |
| `xtask` | `cargo xtask ci`, `keygen`, `update-payload`. |

## Development

```sh
cargo run -p telco
cargo xtask ci        # fmt --check, clippy -D warnings, test
```

**Windows**: building needs `Packet.lib` from the [Npcap SDK](https://npcap.com/#download) (put its
`Lib\x64` folder into the `LIB` environment variable). At run time the ARP scan needs the
[Npcap](https://npcap.com) runtime; without it TelCo falls back to a ping sweep plus `arp -a`.

## Setting up updates

`UPDATE_REPO` in `crates/core/src/lib.rs` points at the repository that hosts the releases. Run
`cargo xtask keygen <file>`, put the public key into `UPDATE_PUBLIC_KEY` and store the private key as the
GitHub secret `EVERGREEN_UPDATE_KEY`. To release: `git tag v0.1.0 && git push --tags`.
