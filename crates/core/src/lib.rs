//! TelCo's state and the commands that change it.
//!
//! Nothing here knows about egui or any other UI toolkit. The window, a future CLI and
//! automation all change [`State`] only through [`State::apply`], so each of them can do
//! everything a panel does.

pub mod scan;
pub mod wireguard;

use serde::{Deserialize, Serialize};

/// One finished scan, for the list of recent searches.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanRecord {
    /// What was typed: a network, a range or a start address.
    pub target: String,
    /// How many addresses the scan was allowed to cover.
    pub count: usize,
    /// How many routers it found.
    pub found: usize,
    pub at: String,
}

/// A known router. The password is never part of it: it is asked for and kept in RAM only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RouterEntry {
    pub name: String,
    pub host: String,
    pub username: String,
    /// RutOS uses a self-signed certificate, so this is off by default.
    pub verify_ssl: bool,
    pub mac: Option<String>,
    pub device_name: Option<String>,
    pub last_connected: Option<String>,
}

impl Default for RouterEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            username: "admin".into(),
            verify_ssl: false,
            mac: None,
            device_name: None,
            last_connected: None,
        }
    }
}

impl RouterEntry {
    pub fn new(host: &str, username: &str, mac: Option<String>) -> Self {
        Self {
            name: host.to_owned(),
            host: host.to_owned(),
            username: username.to_owned(),
            mac,
            ..Self::default()
        }
    }

    /// "RUT260 / 192.168.1.1 / aa:bb:..." instead of the free-form name.
    pub fn describe(&self) -> String {
        let mut parts: Vec<&str> = self.device_name.as_deref().into_iter().collect();
        parts.push(&self.host);
        parts.extend(self.mac.as_deref());
        parts.join(" / ")
    }
}

/// Everything the user can do. The UI turns clicks into these; it never edits [`State`] directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetCheckUpdatesAtStart(bool),
    /// Adds a router, or updates the one with the same host (name, device data and last
    /// connection of the existing entry stay).
    UpsertRouter(RouterEntry),
    RemoveRouter(String),
    /// Replaces the router with host `old_host` by `entry`, in the same place of the list. The host
    /// may change; then the device data belongs to the new address and starts empty. The active
    /// router stays active under its new host.
    UpdateRouter {
        old_host: String,
        entry: RouterEntry,
    },
    /// Makes the router with this host the active one for all actions.
    SelectRouter(String),
    /// After a successful login: remembers MAC, device name and time.
    RecordConnection {
        host: String,
        mac: Option<String>,
        device_name: Option<String>,
        at: String,
    },
    AddCidrToHistory(String),
    /// Remembers a finished scan (newest first, [`MAX_SCAN_HISTORY`] kept, the same search only once).
    RecordScan(ScanRecord),
    SetScanRange {
        start: String,
        end: String,
    },
    /// How many addresses one scan may cover; kept between 1 and [`scan::MAX_SCAN_LIMIT`].
    SetScanLimit(usize),
}

pub const MAX_CIDR_HISTORY: usize = 5;
pub const MAX_SCAN_HISTORY: usize = 5;

/// The persisted application state.
///
/// `#[serde(default)]` keeps settings files written by an older or newer version loadable:
/// a missing field takes its default instead of discarding the whole file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Look for a newer version once at start. On by default; the user can turn it off.
    pub check_updates_at_start: bool,
    pub routers: Vec<RouterEntry>,
    pub active_host: Option<String>,
    /// Most recently scanned CIDR ranges, newest first.
    pub cidr_history: Vec<String>,
    pub scan_range: Option<(String, String)>,
    /// The last scans, newest first.
    pub scan_history: Vec<ScanRecord>,
    /// 0 (a file from before the setting existed) means [`scan::DEFAULT_SCAN_LIMIT`].
    pub scan_limit: usize,
}

impl State {
    /// The limit to scan with: the saved one, or the default.
    pub fn scan_limit(&self) -> usize {
        if self.scan_limit == 0 {
            scan::DEFAULT_SCAN_LIMIT
        } else {
            self.scan_limit.min(scan::MAX_SCAN_LIMIT)
        }
    }

    pub fn new() -> Self {
        Self {
            check_updates_at_start: true,
            ..Self::default()
        }
    }

    pub fn router(&self, host: &str) -> Option<&RouterEntry> {
        self.routers.iter().find(|r| r.host == host)
    }

    pub fn active_router(&self) -> Option<&RouterEntry> {
        self.active_host.as_deref().and_then(|h| self.router(h))
    }

    /// Runs one command.
    pub fn apply(&mut self, command: Command) {
        match command {
            Command::SetCheckUpdatesAtStart(on) => self.check_updates_at_start = on,
            Command::UpsertRouter(new) => match self.routers.iter_mut().find(|r| r.host == new.host) {
                Some(old) => {
                    old.username = new.username;
                    old.mac = new.mac.or(old.mac.take());
                }
                None => self.routers.push(new),
            },
            Command::UpdateRouter { old_host, mut entry } => {
                match self.routers.iter().position(|r| r.host == old_host) {
                    Some(at) => {
                        let old = &self.routers[at];
                        if old.host == entry.host {
                            entry.mac = old.mac.clone();
                            entry.device_name = old.device_name.clone();
                            entry.last_connected = old.last_connected.clone();
                        }
                        if self.active_host.as_deref() == Some(old_host.as_str()) {
                            self.active_host = Some(entry.host.clone());
                        }
                        self.routers[at] = entry;
                    }
                    None => self.routers.push(entry),
                }
            }
            Command::RemoveRouter(host) => {
                self.routers.retain(|r| r.host != host);
                if self.active_host.as_deref() == Some(host.as_str()) {
                    self.active_host = None;
                }
            }
            Command::SelectRouter(host) => {
                if self.router(&host).is_some() {
                    self.active_host = Some(host);
                }
            }
            Command::RecordConnection {
                host,
                mac,
                device_name,
                at,
            } => {
                if let Some(r) = self.routers.iter_mut().find(|r| r.host == host) {
                    r.mac = mac.or(r.mac.take());
                    r.device_name = device_name.or(r.device_name.take());
                    r.last_connected = Some(at);
                }
            }
            Command::AddCidrToHistory(cidr) => {
                self.cidr_history.retain(|c| *c != cidr);
                self.cidr_history.insert(0, cidr);
                self.cidr_history.truncate(MAX_CIDR_HISTORY);
            }
            Command::RecordScan(record) => {
                self.scan_history
                    .retain(|r| !(r.target == record.target && r.count == record.count));
                self.scan_history.insert(0, record);
                self.scan_history.truncate(MAX_SCAN_HISTORY);
            }
            Command::SetScanRange { start, end } => self.scan_range = Some((start, end)),
            Command::SetScanLimit(limit) => self.scan_limit = limit.clamp(1, scan::MAX_SCAN_LIMIT),
        }
    }

    /// Serialises the state for the settings store.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Reads settings written by [`State::to_json`]. Damaged or foreign input gives the default
    /// state instead of an error: a broken settings file must never stop the app from starting.
    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_else(|_| Self::new())
    }
}

/// GitHub repository (`owner/name`) that releases are published to and updates are read from.
/// Change this to your repository before the first release; updates stay off while it starts
/// with `owner/`.
pub const UPDATE_REPO: &str = "Alpgeotech-Orga/teltonika-configurator";

/// Ed25519 public key that update payloads must be signed with (`cargo xtask keygen` prints it).
/// All zeros would keep updates off.
pub const UPDATE_PUBLIC_KEY: [u8; 32] = [
    239, 222, 154, 119, 111, 249, 168, 227, 209, 41, 206, 33, 158, 222, 87, 239, 162, 131, 83, 94, 173, 248, 80, 25,
    94, 18, 144, 175, 77, 62, 42, 181,
];

/// The version this build reports for `--version` and the About line.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_router() -> State {
        let mut s = State::new();
        s.apply(Command::UpsertRouter(RouterEntry::new("10.0.0.1", "admin", None)));
        s
    }

    #[test]
    fn upsert_keeps_existing_data_and_does_not_duplicate() {
        let mut s = with_router();
        s.apply(Command::RecordConnection {
            host: "10.0.0.1".into(),
            mac: Some("aa".into()),
            device_name: Some("RUT260".into()),
            at: "t".into(),
        });
        let mut again = RouterEntry::new("10.0.0.1", "root", None);
        again.name = "other".into();
        s.apply(Command::UpsertRouter(again));
        assert_eq!(s.routers.len(), 1);
        let r = &s.routers[0];
        assert_eq!((r.username.as_str(), r.name.as_str()), ("root", "10.0.0.1"));
        assert_eq!(r.device_name.as_deref(), Some("RUT260"));
        assert_eq!(r.mac.as_deref(), Some("aa"));
    }

    #[test]
    fn update_changes_name_and_host_in_place_and_keeps_the_selection() {
        let mut s = with_router();
        s.apply(Command::UpsertRouter(RouterEntry::new("10.0.0.2", "admin", None)));
        s.apply(Command::SelectRouter("10.0.0.1".into()));
        let mut entry = RouterEntry::new("10.0.0.9", "root", None);
        entry.name = "Büro".into();
        s.apply(Command::UpdateRouter {
            old_host: "10.0.0.1".into(),
            entry,
        });
        assert_eq!(s.routers.len(), 2);
        assert_eq!(s.routers[0].host, "10.0.0.9");
        assert_eq!(s.routers[0].name, "Büro");
        assert_eq!(s.active_host.as_deref(), Some("10.0.0.9"));
    }

    #[test]
    fn only_known_routers_can_be_selected_and_removal_clears_the_selection() {
        let mut s = with_router();
        s.apply(Command::SelectRouter("1.2.3.4".into()));
        assert!(s.active_router().is_none());
        s.apply(Command::SelectRouter("10.0.0.1".into()));
        assert!(s.active_router().is_some());
        s.apply(Command::RemoveRouter("10.0.0.1".into()));
        assert!(s.active_host.is_none() && s.routers.is_empty());
    }

    #[test]
    fn cidr_history_is_newest_first_unique_and_capped() {
        let mut s = State::new();
        for i in 0..8 {
            s.apply(Command::AddCidrToHistory(format!("10.0.{i}.0/24")));
        }
        s.apply(Command::AddCidrToHistory("10.0.5.0/24".into()));
        assert_eq!(s.cidr_history.len(), MAX_CIDR_HISTORY);
        assert_eq!(s.cidr_history[0], "10.0.5.0/24");
        assert_eq!(s.cidr_history.iter().filter(|c| *c == "10.0.5.0/24").count(), 1);
    }

    #[test]
    fn the_scan_history_keeps_five_newest_first_and_each_search_once() {
        let record = |target: &str, count: usize, found: usize| ScanRecord {
            target: target.into(),
            count,
            found,
            at: "t".into(),
        };
        let mut s = State::new();
        for i in 0..7 {
            s.apply(Command::RecordScan(record(&format!("10.0.{i}.0/24"), 256, i)));
        }
        assert_eq!(s.scan_history.len(), MAX_SCAN_HISTORY);
        assert_eq!(s.scan_history[0].target, "10.0.6.0/24");
        // The same search again moves up with its new result; another size is another search.
        s.apply(Command::RecordScan(record("10.0.4.0/24", 256, 9)));
        s.apply(Command::RecordScan(record("10.0.4.0/24", 512, 1)));
        assert_eq!(s.scan_history[0].count, 512);
        assert_eq!(s.scan_history[1].found, 9);
        assert_eq!(s.scan_history.iter().filter(|r| r.target == "10.0.4.0/24").count(), 2);
        assert_eq!(State::from_json(&s.to_json()), s);
    }

    #[test]
    fn describe_lists_device_host_and_mac() {
        let mut r = RouterEntry::new("10.0.0.1", "admin", Some("aa".into()));
        assert_eq!(r.describe(), "10.0.0.1 / aa");
        r.device_name = Some("RUT260".into());
        assert_eq!(r.describe(), "RUT260 / 10.0.0.1 / aa");
    }

    #[test]
    fn the_update_check_is_on_by_default_and_old_files_keep_it() {
        assert!(State::new().check_updates_at_start);
        assert!(!State::from_json(r#"{"theme": "Dark"}"#).check_updates_at_start);
    }

    #[test]
    fn the_scan_limit_defaults_to_256_and_stays_in_bounds() {
        let mut s = State::new();
        assert_eq!(s.scan_limit(), 256);
        assert_eq!(State::from_json(r#"{"routers": []}"#).scan_limit(), 256);
        s.apply(Command::SetScanLimit(4096));
        assert_eq!(s.scan_limit(), 4096);
        s.apply(Command::SetScanLimit(0));
        assert_eq!(s.scan_limit(), 1);
        s.apply(Command::SetScanLimit(usize::MAX));
        assert_eq!(s.scan_limit(), scan::MAX_SCAN_LIMIT);
    }

    #[test]
    fn saved_state_loads_back_unchanged() {
        let mut s = with_router();
        s.apply(Command::SetScanRange {
            start: "a".into(),
            end: "b".into(),
        });
        assert_eq!(State::from_json(&s.to_json()), s);
    }

    #[test]
    fn damaged_settings_start_the_app_with_defaults() {
        for text in ["", "{", "not json", r#"{"routers": 3}"#, "[1, 2]"] {
            assert_eq!(State::from_json(text), State::new(), "{text:?}");
        }
    }
}
