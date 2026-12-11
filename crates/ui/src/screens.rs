//! The four screens.

use std::net::Ipv4Addr;
use std::path::PathBuf;

use egui::RichText;
use telco_core::scan::{describe_target, parse_target, suggested_range};
use telco_core::wireguard::{WgConf, parse_conf, validate_interface_name};
use telco_core::{Command, RouterEntry, State};

use crate::skin::{self, UiExt};
use crate::{AUTO_REFRESH, Action, Job, Msg, TelcoApp};

/// Counts offered as buttons next to the count field.
/// The blue panel: what can be typed into the field, as plain examples (not buttons).
const EXAMPLES: [(&str, &str); 5] = [
    ("192.168.1.0/24", "ganzes Netz"),
    ("192.168.1.1-50", "Bereich"),
    ("192.168.0.1-192.168.1.254", "über zwei Netze (Limit 512)"),
    ("192.168.1.20", "ab dieser IP aufwärts (Limit)"),
    ("192.168.1.20/32", "genau eine IP"),
];

const LIMIT_PRESETS: [usize; 3] = [64, 256, 512];

pub(crate) struct ScanUi {
    /// What to scan: CIDR, single IP or range (see `telco_core::scan::parse_target`).
    pub target: String,
    /// How many addresses a scan may cover.
    pub limit: usize,
    /// What the running scan was started with, for the list of recent searches.
    pub last_run: Option<(String, usize)>,
    /// How many addresses the last scan asked.
    pub scanned: usize,
    /// Set to stop the scan that is running; `Some` while one runs.
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The last scan was stopped by the user.
    pub cancelled: bool,
    pub running: bool,
    pub results: Option<Vec<(Ipv4Addr, String)>>,
    pub method: Option<telco_router::scan::Method>,
    /// Whether the fast ARP scan can run on this PC.
    pub arp_available: bool,
    pub error: Option<String>,
    pub local_subnets: Vec<String>,
    /// A found router the user is about to add: `(ip, mac, username)`.
    pub adding: Option<(Ipv4Addr, String, String)>,
}

impl ScanUi {
    pub fn new(state: &State) -> Self {
        let target = match state.scan_range.clone().unwrap_or_default() {
            (start, end) if end.trim().is_empty() => start,
            (start, end) => format!("{}-{}", start.trim(), end.trim()),
        };
        Self {
            target,
            // Only the sizes of the buttons can be chosen, so a saved other value falls back to the default.
            limit: Some(state.scan_limit())
                .filter(|limit| LIMIT_PRESETS.contains(limit))
                .unwrap_or(telco_core::scan::DEFAULT_SCAN_LIMIT),
            cancel: None,
            last_run: None,
            scanned: 0,
            cancelled: false,
            running: false,
            results: None,
            method: None,
            arp_available: telco_router::scan::arp_available(),
            error: None,
            local_subnets: Vec::new(),
            adding: None,
        }
    }

    pub fn finish(&mut self, result: Result<(Vec<(Ipv4Addr, String)>, telco_router::scan::Method), String>) {
        self.running = false;
        self.cancelled = self
            .cancel
            .take()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
        match result {
            Ok((found, method)) => {
                self.results = Some(found);
                self.method = Some(method);
            }
            Err(why) => self.error = Some(why),
        }
    }
}

pub(crate) struct WgUi {
    pub path: String,
    pub conf: Option<WgConf>,
    pub error: Option<String>,
    pub instance: String,
    pub peer: String,
    pub result: Job<String>,
}

impl Default for WgUi {
    fn default() -> Self {
        Self {
            path: String::new(),
            conf: None,
            error: None,
            instance: "Station".into(),
            peer: "Cloud".into(),
            result: Job::Idle,
        }
    }
}

impl WgUi {
    /// Reads and summarises the file without touching any router.
    pub fn load(&mut self, path: PathBuf) {
        self.path = path.display().to_string();
        self.result = Job::Idle;
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| parse_conf(&t).map_err(|e| e.to_string()))
        {
            Ok(conf) => (self.conf, self.error) = (Some(conf), None),
            Err(why) => (self.conf, self.error) = (None, Some(why)),
        }
    }

    pub fn peer_count(&self) -> usize {
        self.conf.as_ref().map_or(0, |c| c.peers.len())
    }
}

/// A table whose title row stays put while the rows below it scroll. `row_ui` fills the cells of row
/// `index`, one `row.col(..)` per title.
fn data_table(
    ui: &mut egui::Ui,
    id: &str,
    max_height: f32,
    titles: &[&str],
    rows: usize,
    mut row_ui: impl FnMut(egui_extras::TableRow<'_, '_>, usize),
) {
    // Cells stay on one line; the columns take the width of their content.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let mut table = egui_extras::TableBuilder::new(ui)
        .id_salt(id)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .striped(true)
        .vscroll(true)
        .min_scrolled_height(0.0)
        .max_scroll_height(max_height)
        .auto_shrink([false, true]);
    for _ in titles {
        table = table.column(egui_extras::Column::auto().at_least(92.0));
    }
    table
        .header(26.0, |mut header| {
            for title in titles {
                header.col(|ui| {
                    ui.label(skin::column(title));
                });
            }
        })
        .body(|body| {
            body.rows(34.0, rows, |row| {
                let index = row.index();
                row_ui(row, index);
            });
        });
}

fn hint(ui: &mut egui::Ui, text: &str) {
    skin::info(ui, text);
}

fn error_label(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(ui.visuals().error_fg_color, text);
}

fn value(block: &telco_core::wireguard::Block, key: &str) -> String {
    block
        .get(key)
        .filter(|v| !v.is_empty())
        .cloned()
        .unwrap_or_else(|| "-".into())
}

impl TelcoApp {
    pub(crate) fn show_routers(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        skin::heading(ui, "Letzte Verbindungen");
        hint(
            ui,
            "Router auswählen, der für alle Aktionen gilt. Passwörter werden nie gespeichert.",
        );

        let mut routers: Vec<&RouterEntry> = self.state.routers.iter().collect();
        routers.sort_by(|a, b| b.last_connected.cmp(&a.last_connected));
        if routers.is_empty() {
            ui.label("Noch kein Router. Unter 'Router scannen' suchen oder unten von Hand hinzufügen.");
        }
        data_table(
            ui,
            "routers",
            (ui.available_height() - 190.0).max(110.0),
            &["Zeitpunkt", "IP", "User", "Gerät", "MAC", "", ""],
            routers.len(),
            |mut row, index| {
                let r = &routers[index];
                let active = self.state.active_host.as_deref() == Some(r.host.as_str());
                row.col(|ui| {
                    ui.label(r.last_connected.as_deref().unwrap_or("nie verbunden"));
                });
                row.col(|ui| {
                    ui.label(&r.host);
                });
                row.col(|ui| {
                    ui.label(&r.username);
                });
                row.col(|ui| {
                    ui.label(r.device_name.as_deref().unwrap_or("?"));
                });
                row.col(|ui| {
                    ui.label(r.mac.as_deref().unwrap_or("?"));
                });
                row.col(|ui| {
                    if ui
                        .add(skin::button(if active { "Aktiv" } else { "Aktivieren" }).selected(active))
                        .clicked()
                    {
                        commands.push(Command::SelectRouter(r.host.clone()));
                    }
                });
                row.col(|ui| {
                    if ui.skin_button("Entfernen").clicked() {
                        commands.push(Command::RemoveRouter(r.host.clone()));
                    }
                });
            },
        );

        ui.add_space(8.0);
        skin::section(ui, "Von Hand hinzufügen", |ui| {
            ui.horizontal(|ui| {
                let label = ui.label("IP / Host");
                ui.text_edit_singleline(&mut self.manual_host).labelled_by(label.id);
                let label = ui.label("Benutzer");
                ui.text_edit_singleline(&mut self.manual_user).labelled_by(label.id);
                let host = self.manual_host.trim().to_owned();
                if ui
                    .add_enabled(!host.is_empty(), skin::button("Hinzufügen").primary())
                    .clicked()
                {
                    let user = if self.manual_user.trim().is_empty() {
                        "admin"
                    } else {
                        self.manual_user.trim()
                    };
                    commands.push(Command::UpsertRouter(RouterEntry::new(&host, user, None)));
                    commands.push(Command::SelectRouter(host));
                    self.manual_host.clear();
                }
            });
        });
    }

    pub(crate) fn open_scan(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, || Msg::Subnets(telco_router::scan::local_subnets()));
    }

    /// Own subnets, recently scanned ranges and subnets of known routers, without repeats.
    /// The networks of this PC's network interfaces (also routes into VPN tunnels).
    fn scan_suggestions(&self) -> Vec<String> {
        let mut nets: Vec<String> = Vec::new();
        for cidr in self.scan.local_subnets.iter().filter(|cidr| cidr.contains('/')) {
            if !nets.contains(cidr) {
                nets.push(cidr.clone());
            }
        }
        nets
    }

    /// The /24 networks of the routers that are saved or were found by a scan, without those of the
    /// interfaces (they have their own row).
    fn router_networks(&self) -> Vec<String> {
        let own = self.scan_suggestions();
        let saved = self.state.routers.iter().filter_map(|r| {
            let o = r.host.parse::<Ipv4Addr>().ok()?.octets();
            Some(format!("{}.{}.{}.0/24", o[0], o[1], o[2]))
        });
        let mut nets: Vec<String> = Vec::new();
        for cidr in self.state.cidr_history.iter().cloned().chain(saved) {
            if cidr.contains('/') && !own.contains(&cidr) && !nets.contains(&cidr) {
                nets.push(cidr);
            }
        }
        nets
    }

    pub(crate) fn show_scan(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        skin::heading(ui, "Router scannen");
        let ctx = ui.ctx().clone();
        skin::section(ui, "Suche", |ui| {
            let mut picked: Option<String> = None;
            for (title, nets) in [
                ("Netzwerkschnittstellen:", self.scan_suggestions()),
                ("Bekannte Router:", self.router_networks()),
            ] {
                if nets.is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(title);
                    for cidr in nets {
                        if ui.skin_button(&cidr).clicked() {
                            picked = Some(cidr);
                        }
                    }
                });
            }
            if let Some(target) = picked {
                if parse_target(&target, self.scan.limit).is_ok() {
                    self.scan.target = target.clone();
                } else if let Ok((s, e)) = suggested_range(&target, self.scan.limit) {
                    self.scan.target = format!("{s}-{e}");
                }
            }

            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Netzwerk");
                let field = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.scan.target)
                            .desired_width(260.0)
                            // the usual padding of the theme (the buttons'), more room at the right for the info circle
                            .margin(egui::Margin {
                                left: 12,
                                right: 30,
                                top: 4,
                                bottom: 4,
                            }),
                    )
                    .labelled_by(label.id);
                skin::info_dot(ui, field.rect).on_hover_ui(|ui| {
                    egui::Grid::new("scan-examples")
                        .num_columns(2)
                        .spacing([16.0, 2.0])
                        .show(ui, |ui| {
                            for (example, meaning) in EXAMPLES {
                                ui.label(RichText::new(example).monospace().strong());
                                ui.label(meaning);
                                ui.end_row();
                            }
                        });
                });
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if self.scan.running {
                    // The same button stops the scan; it waits for the requests already on their way.
                    let stopping = self
                        .scan
                        .cancel
                        .as_ref()
                        .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
                    let label = if stopping { "Wird abgebrochen…" } else { "Abbrechen" };
                    if ui.add_enabled(!stopping, skin::button(label).danger()).clicked()
                        && let Some(cancel) = &self.scan.cancel
                    {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                } else if ui.add(skin::button("Scannen").primary()).clicked() || enter {
                    self.start_scan(&ctx, commands);
                }
                if let Ok(ip) = self.scan.target.trim().parse::<Ipv4Addr>()
                    && ui.skin_button("Direkt hinzufügen").clicked()
                {
                    self.scan.adding = Some((ip, String::new(), "admin".into()));
                }
                ui.add_space(12.0);
                let label = ui.label("Limit");
                label.on_hover_text(
                    "Höchstens so viele Adressen pro Scan. Bei einer einzelnen Start-IP: so viele ab dort aufwärts.",
                );
                let before = self.scan.limit;
                // The sizes to pick from; the one in use is shown pressed.
                for preset in LIMIT_PRESETS {
                    if ui
                        .add(skin::button(preset.to_string()).selected(self.scan.limit == preset))
                        .clicked()
                    {
                        self.scan.limit = preset;
                    }
                }
                if self.scan.limit != before {
                    commands.push(Command::SetScanLimit(self.scan.limit));
                }
            });
            match describe_target(&self.scan.target, self.scan.limit) {
                Ok(text) => {
                    ui.weak(text);
                    // A bare address is a start point. Offer the whole /24 around it as well.
                    if let Ok(ip) = self.scan.target.trim().parse::<Ipv4Addr>() {
                        let o = ip.octets();
                        let block = format!("{}.{}.{}.0/24", o[0], o[1], o[2]);
                        ui.horizontal(|ui| {
                            ui.weak("Oder das ganze Netz:");
                            if ui.skin_button(&block).clicked() {
                                self.scan.target = block;
                            }
                        });
                    }
                }
                Err(why) if !self.scan.target.trim().is_empty() => error_label(ui, &why.to_string()),
                Err(_) => {}
            }
        });

        if self.scan.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Scanne…");
            });
        }
        if !self.scan.arp_available {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    "Npcap nicht gefunden: Der Scan läuft im langsamen Modus (Ping). Für den schnellen \
                     ARP-Scan Npcap installieren und \"WinPcap API-compatible Mode\" anhaken:",
                );
                ui.hyperlink_to("npcap.com", "https://npcap.com");
            });
        }
        if let Some(why) = &self.scan.error {
            error_label(ui, why);
        }
        self.show_scan_results(ui, commands);
        self.show_adding(ui, commands);
        ui.add_space(8.0);
        self.show_scan_history(ui, commands, &ctx);
    }

    /// The last five searches; a click on "Erneut" fills the fields and scans again.
    fn show_scan_history(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>, ctx: &egui::Context) {
        let mut again: Option<telco_core::ScanRecord> = None;
        skin::section(ui, "Letzte Suchen", |ui| {
            if self.state.scan_history.is_empty() {
                ui.weak("Noch keine Suche.");
                return;
            }
            let history = self.state.scan_history.clone();
            data_table(
                ui,
                "scan-history",
                // below the rows: the title row, the section margin and the card margin
                (ui.available_height() - 60.0).max(60.0),
                &["Netzwerk", "Limit", "Router", ""],
                history.len(),
                |mut row, index| {
                    let record = &history[index];
                    row.col(|ui| {
                        ui.label(&record.target);
                    });
                    row.col(|ui| {
                        ui.label(record.count.to_string());
                    });
                    row.col(|ui| {
                        ui.label(record.found.to_string());
                    });
                    row.col(|ui| {
                        if ui.add_enabled(!self.scan.running, skin::button("Erneut")).clicked() {
                            again = Some(record.clone());
                        }
                    });
                },
            );
        });
        if let Some(record) = again {
            self.scan.target = record.target;
            self.scan.limit = record.count;
            commands.push(Command::SetScanLimit(record.count));
            self.start_scan(ctx, commands);
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context, commands: &mut Vec<Command>) {
        let (start, end) = (self.scan.target.trim().to_owned(), String::new());
        let limit = self.scan.limit;
        self.scan.last_run = Some((start.clone(), limit));
        self.scan.scanned = telco_core::scan::parse_target(&start, limit).map_or(0, |hosts| hosts.len());
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.scan.cancel = Some(cancel.clone());
        self.scan.cancelled = false;
        self.scan.running = true;
        self.scan.error = None;
        self.scan.results = None;
        commands.push(Command::SetScanRange {
            start: start.clone(),
            end: end.clone(),
        });
        self.spawn(ctx, move || {
            Msg::Scan(telco_router::scan::scan_ip_range(&start, &end, limit, &cancel).map_err(|e| e.to_string()))
        });
    }

    fn show_scan_results(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let Some(found) = self.scan.results.clone() else { return };
        let results_room = ((ui.available_height() - 194.0) * 0.5).max(60.0);
        if self.scan.cancelled {
            ui.weak("Scan abgebrochen – angezeigt wird, was bis dahin gefunden wurde.");
        }
        if let Some(method) = self.scan.method {
            ui.weak(match method {
                telco_router::scan::Method::Arp => "Methode: ARP-Scan + HTTPS-Erkennung",
                telco_router::scan::Method::Ping => "Methode: Ping (langsam) + HTTPS-Erkennung",
                telco_router::scan::Method::Https => {
                    "Methode: HTTPS-Erkennung (Netz hinter Router oder VPN, keine MAC sichtbar)"
                }
            });
        }
        let online = found.len();
        let offline = self.scan.scanned.saturating_sub(online);
        ui.label(RichText::new(format!("{online} online, {offline} ohne Antwort oder kein Teltonika")).strong());
        if found.is_empty() {
            ui.label("Keine Teltonika-Router gefunden.");
            return;
        }
        egui::Frame::new()
            .fill(egui::Color32::WHITE)
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(0xA0, 0xA0, 0xA0)))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                data_table(
                    ui,
                    "scan-results",
                    // the rows share what is left with the recent searches below (~190 px of titles and margins)
                    results_room,
                    &["Status", "IP-Adresse", "Gerät", "MAC-Adresse", ""],
                    found.len(),
                    |mut row, index| {
                        let (ip, mac) = &found[index];
                        let known = self.state.router(&ip.to_string());
                        row.col(|ui| {
                            skin::square(ui, skin::GREEN);
                            ui.label("Online");
                        });
                        row.col(|ui| {
                            ui.label(ip.to_string());
                        });
                        row.col(|ui| {
                            ui.label(
                                known
                                    .and_then(|r| r.device_name.clone())
                                    .unwrap_or_else(|| "Teltonika-Router".to_owned()),
                            );
                        });
                        row.col(|ui| {
                            ui.label(if mac.is_empty() { "nicht sichtbar" } else { mac.as_str() });
                        });
                        let known = known.is_some();
                        row.col(|ui| {
                            if ui
                                .skin_button(if known { "Aktivieren" } else { "Hinzufügen…" })
                                .clicked()
                            {
                                if known {
                                    commands.push(Command::SelectRouter(ip.to_string()));
                                } else {
                                    self.scan.adding = Some((*ip, mac.clone(), "admin".into()));
                                }
                            }
                        });
                    },
                );
            });
    }

    fn show_adding(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        if let Some((ip, mac, mut user)) = self.scan.adding.clone() {
            ui.separator();
            ui.label(format!("{ip} hinzufügen"));
            let mut add = false;
            ui.horizontal(|ui| {
                let label = ui.label("Benutzer");
                ui.text_edit_singleline(&mut user).labelled_by(label.id);
                add = ui.add(skin::button("Hinzufügen und aktivieren").primary()).clicked();
            });
            if add {
                let name = if user.trim().is_empty() { "admin" } else { user.trim() };
                commands.push(Command::UpsertRouter(RouterEntry::new(
                    &ip.to_string(),
                    name,
                    (!mac.is_empty()).then_some(mac),
                )));
                commands.push(Command::SelectRouter(ip.to_string()));
                self.probe_after_frame = true;
                self.scan.adding = None;
            } else {
                self.scan.adding = Some((ip, mac, user));
            }
        }
    }

    pub(crate) fn show_status(&mut self, ui: &mut egui::Ui) {
        skin::heading(ui, "Status");
        hint(
            ui,
            "Firmware, Interfaces und WireGuard-Konfiguration. RutOS liefert keinen Live-Tunnelstatus über die REST-API.",
        );
        if self.state.active_router().is_none() {
            ui.label("Kein aktiver Router.");
            return;
        }
        let ctx = ui.ctx().clone();
        let running = matches!(self.status, Job::Running);
        let f5 = ui.input(|i| i.key_pressed(egui::Key::F5));
        // Automatic refresh only with a known password, so it never pops up a prompt by itself.
        let due = self.auto_refresh
            && self
                .state
                .active_router()
                .is_some_and(|r| self.passwords.contains_key(&r.host))
            && self.status_requested.is_none_or(|t| t.elapsed() >= AUTO_REFRESH);
        if !running && (f5 || due) {
            self.request(Action::Status, &ctx);
        }
        if self.auto_refresh {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!running, skin::button("Aktualisieren (F5)")).clicked() {
                self.request(Action::Status, &ctx);
            }
            ui.checkbox(&mut self.auto_refresh, "Automatisch alle 10 s");
            if matches!(self.status, Job::Running) {
                ui.spinner();
                ui.label("Lade…");
            }
        });
        match &self.status {
            Job::Failed(why) => error_label(ui, why),
            Job::Done(status) => {
                egui::ScrollArea::vertical().show(ui, |ui| show_status_tables(ui, status));
            }
            _ => {}
        }
    }

    pub(crate) fn show_wireguard(&mut self, ui: &mut egui::Ui) {
        skin::heading(ui, "WireGuard importieren");
        hint(
            ui,
            "Eine .conf-Datei (wg-quick) als Interface und Peers auf den Router einspielen. Ein vorhandener Tunnel-Name wird nie überschrieben.",
        );
        if self.state.active_router().is_none() {
            ui.label("Kein aktiver Router.");
            return;
        }
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let label = ui.label("Datei");
            let edit = ui
                .add(egui::TextEdit::singleline(&mut self.wg.path).desired_width(360.0))
                .labelled_by(label.id);
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.skin_button("Durchsuchen…").clicked() {
                self.spawn(&ctx, || {
                    Msg::File(
                        rfd::FileDialog::new()
                            .set_title("WireGuard-Konfiguration wählen")
                            .add_filter("WireGuard-Konfiguration", &["conf"])
                            .pick_file(),
                    )
                });
            }
            if ui.skin_button("Laden").clicked() || enter {
                self.wg.load(PathBuf::from(self.wg.path.trim()));
            }
        });
        if let Some(why) = &self.wg.error {
            error_label(ui, why);
        }
        let Some(conf) = self.wg.conf.clone() else { return };
        egui::ScrollArea::vertical().show(ui, |ui| {
            show_conf_preview(ui, &conf);
            ui.separator();
            self.show_wg_import_form(ui, &ctx);
        });
    }

    fn show_wg_import_form(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Grid::new("wg-names").num_columns(2).show(ui, |ui| {
            let label = ui.label("Instanz-Name");
            ui.text_edit_singleline(&mut self.wg.instance).labelled_by(label.id);
            ui.end_row();
            let label = ui.label("Peer-Name");
            ui.text_edit_singleline(&mut self.wg.peer).labelled_by(label.id);
            ui.end_row();
        });
        let name_error = validate_interface_name(&self.wg.instance).err();
        if let Some(e) = &name_error {
            error_label(ui, &e.to_string());
        }
        let running = matches!(self.wg.result, Job::Running);
        let ready = name_error.is_none() && !self.wg.peer.trim().is_empty() && !running;
        if ui.add_enabled(ready, skin::button("Einspielen").primary()).clicked() {
            self.request(Action::Import, ctx);
        }
        match &self.wg.result {
            Job::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Spiele ein…");
                });
            }
            Job::Done(msg) => {
                ui.colored_label(skin::GREEN, format!("Fertig: {msg}"));
            }
            Job::Failed(why) => error_label(ui, why),
            Job::Idle => {}
        }
    }
}

fn show_conf_preview(ui: &mut egui::Ui, conf: &WgConf) {
    skin::section(ui, "Interface", |ui| {
        egui::Grid::new("wg-iface").num_columns(2).show(ui, |ui| {
            let i = &conf.interface;
            for (label, text) in [
                ("PrivateKey", "gesetzt".to_owned()),
                ("Address", value(i, "address")),
                ("ListenPort", value(i, "listenport")),
                ("DNS", value(i, "dns")),
            ] {
                ui.label(label);
                ui.label(text);
                ui.end_row();
            }
        });
    });
    for (n, peer) in conf.peers.iter().enumerate() {
        ui.add_space(6.0);
        skin::section(ui, &format!("Peer {}", n + 1), |ui| {
            egui::Grid::new(("wg-peer", n)).num_columns(2).show(ui, |ui| {
                for (label, text) in [
                    ("PublicKey", value(peer, "publickey")),
                    ("AllowedIPs", value(peer, "allowedips")),
                    ("Endpoint", value(peer, "endpoint")),
                    ("PersistentKeepalive", value(peer, "persistentkeepalive")),
                    (
                        "PresharedKey",
                        if peer.get("presharedkey").is_some_and(|k| !k.is_empty()) {
                            "gesetzt".into()
                        } else {
                            "-".into()
                        },
                    ),
                ] {
                    ui.label(label);
                    ui.label(text);
                    ui.end_row();
                }
            });
        });
    }
}

fn dash(items: &[String]) -> String {
    if items.is_empty() { "-".into() } else { items.join(", ") }
}

fn show_status_tables(ui: &mut egui::Ui, status: &telco_router::ops::Status) {
    skin::section(ui, "Firmware", |ui| {
        egui::Grid::new("fw").num_columns(2).show(ui, |ui| {
            for (k, v) in [
                ("Version", &status.firmware.version),
                ("Build Date", &status.firmware.build_date),
                ("Kernel", &status.firmware.kernel),
            ] {
                ui.label(k);
                ui.label(if v.is_empty() { "-" } else { v });
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
    skin::section(ui, "Interfaces", |ui| {
        egui::Grid::new("ifaces").striped(true).show(ui, |ui| {
            for t in ["Name", "Status", "Proto", "Typ", "IP-Adressen"] {
                ui.label(skin::column(t));
            }
            ui.end_row();
            for i in &status.interfaces {
                ui.label(&i.name);
                if i.up {
                    skin::badge(ui, "up", skin::GREEN);
                } else {
                    skin::badge(ui, "down", skin::RED);
                }
                ui.label(&i.proto);
                ui.label(&i.kind);
                ui.label(dash(&i.ips));
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
    skin::section(ui, "WireGuard (Konfiguration)", |ui| {
        if status.wireguard.is_empty() {
            ui.label("Keine WireGuard-Interfaces.");
        }
        egui::Grid::new("wg").striped(true).show(ui, |ui| {
            for t in [
                "Interface",
                "Aktiv",
                "Adressen",
                "Port",
                "Peer",
                "Allowed IPs",
                "Endpoint",
            ] {
                ui.label(skin::column(t));
            }
            ui.end_row();
            for w in &status.wireguard {
                let peers: Vec<_> = if w.peers.is_empty() {
                    vec![None]
                } else {
                    w.peers.iter().map(Some).collect()
                };
                for (n, peer) in peers.into_iter().enumerate() {
                    let first = n == 0;
                    ui.label(if first { w.id.as_str() } else { "" });
                    ui.label(if first {
                        if w.enabled { "ja" } else { "nein" }
                    } else {
                        ""
                    });
                    ui.label(if first { dash(&w.addresses) } else { String::new() });
                    ui.label(if first { w.listen_port.as_str() } else { "" });
                    ui.label(peer.map_or("-", |p| p.id.as_str()));
                    ui.label(peer.map_or("-".into(), |p| dash(&p.allowed_ips)));
                    ui.label(peer.map_or("-", |p| {
                        if p.endpoint.is_empty() {
                            "-"
                        } else {
                            p.endpoint.as_str()
                        }
                    }));
                    ui.end_row();
                }
            }
        });
    });
}
