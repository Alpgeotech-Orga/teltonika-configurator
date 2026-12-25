//! The egui interface. All persistent state changes go through [`telco_core::Command`].

mod activity;
mod router_dialog;
mod screens;
mod shell;
mod skin;

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use skin::UiExt;
use telco_core::{Command, State};
use telco_router::client::{Done, Target, run_session};
use telco_router::ops::{self, Status};
use telco_update::{Config, Updater, UreqHttp};

/// Key under which eframe stores the persisted [`State`].
const STORAGE_KEY: &str = "telco.state";
/// Every menu of the menu bar is this wide.
const MENU_WIDTH: f32 = 300.0;
/// How often the status refreshes itself while its screen is open.
const AUTO_REFRESH: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Scan,
    Status,
    Wireguard,
    WgDeploy,
    Log,
}

/// What needs a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Status,
    Import,
    /// Just log in once, so the device name and MAC get recorded.
    Probe,
}

/// A background job that is running, finished or failed.
#[derive(Default)]
enum Job<T> {
    #[default]
    Idle,
    Running,
    Done(T),
    Failed(String),
}

enum Msg {
    Subnets(Vec<String>),
    Scan(Result<(Vec<(Ipv4Addr, String)>, telco_router::scan::Method), String>),
    Status {
        host: String,
        /// An automatic refresh: only its failures are logged.
        quiet: bool,
        result: Result<Done<Status>, telco_router::Error>,
    },
    Import {
        host: String,
        result: Result<Done<()>, telco_router::Error>,
    },
    File(Option<PathBuf>),
    Probe {
        host: String,
        result: Result<Done<()>, telco_router::Error>,
    },
}

struct PasswordPrompt {
    action: Action,
    input: String,
}

/// The application: the state, the updater and the code that draws them.
pub struct TelcoApp {
    pub state: State,
    pub updater: Updater,
    screen: Screen,
    /// Passwords live in RAM only, for this session; they are never part of [`State`].
    passwords: HashMap<String, String>,
    prompt: Option<PasswordPrompt>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    // screens
    router_dialog: Option<router_dialog::RouterDialog>,
    scan: screens::ScanUi,
    status: Job<Status>,
    /// The last status that arrived, with its router: it stays on screen while the next one loads.
    status_shown: Option<(String, Status)>,
    /// When the status was last requested; drives the automatic refresh.
    status_requested: Option<Instant>,
    auto_refresh: bool,
    /// Set by a screen that wants the active router contacted once (e.g. after adding it).
    probe_after_frame: bool,
    wg: screens::WgUi,
    /// Everything done with a router, for the log page.
    activity: Vec<activity::Entry>,
    /// The next status request is the timer's, not the user's.
    status_auto: bool,
    /// The update version the user declined in this session; it is not offered again until the next start.
    update_declined: Option<String>,
    /// The user pressed "Aktualisieren", so a failure is worth showing.
    update_accepted: bool,
}

impl Default for TelcoApp {
    /// No updates and no network: what tests and headless drawing use.
    fn default() -> Self {
        Self::with(State::new(), Updater::disabled())
    }
}

impl TelcoApp {
    fn with(state: State, updater: Updater) -> Self {
        let (tx, rx) = channel();
        let scan = screens::ScanUi::new(&state);
        Self {
            state,
            updater,
            screen: Screen::Status,
            passwords: HashMap::new(),
            prompt: None,
            tx,
            rx,
            router_dialog: None,
            scan,
            status: Job::Idle,
            status_shown: None,
            status_requested: None,
            auto_refresh: true,
            probe_after_frame: false,
            wg: screens::WgUi::default(),
            activity: Vec::new(),
            status_auto: false,
            update_declined: None,
            update_accepted: false,
        }
    }

    /// Restores the saved state, if any, applies the skin and, if allowed, looks for an update.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        #[allow(clippy::unwrap_or_default)] // `State::new()` enables update checks, `default()` does not.
        let state = cc
            .storage
            .and_then(|storage| storage.get_string(STORAGE_KEY))
            .map(|text| State::from_json(&text))
            .unwrap_or_else(State::new);
        skin::apply(&cc.egui_ctx);

        let config = Config {
            repo: telco_core::UPDATE_REPO,
            app_id: "telco",
            public_key: telco_core::UPDATE_PUBLIC_KEY,
            current: telco_update::release::parse_current(telco_core::version()),
        };
        let ctx = cc.egui_ctx.clone();
        let mut updater = Updater::new(config, Arc::new(UreqHttp::new(telco_core::UPDATE_REPO)))
            .with_wake(move || ctx.request_repaint());
        if state.check_updates_at_start {
            updater.check();
        }
        Self::with(state, updater)
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Runs `job` on a thread and delivers its message to the UI.
    fn spawn(&self, ctx: &egui::Context, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    /// Starts `action` for the active router, asking for the password first if needed.
    fn request(&mut self, action: Action, ctx: &egui::Context) {
        let Some(router) = self.state.active_router() else {
            return;
        };
        if self.passwords.contains_key(&router.host) {
            self.start(action, ctx);
        } else {
            self.prompt = Some(PasswordPrompt {
                action,
                input: String::new(),
            });
        }
    }

    fn start(&mut self, action: Action, ctx: &egui::Context) {
        let Some(router) = self.state.active_router() else {
            return;
        };
        let Some(password) = self.passwords.get(&router.host).cloned() else {
            return;
        };
        let target = Target {
            host: router.host.clone(),
            username: router.username.clone(),
            verify_ssl: router.verify_ssl,
        };
        let host = router.host.clone();
        match action {
            Action::Probe => {
                self.note(&host, "Anmeldung", activity::Outcome::Info);
                self.spawn(ctx, move || Msg::Probe {
                    host,
                    result: run_session(&target, &password, |_| Ok(())),
                });
            }
            Action::Status => {
                let quiet = std::mem::take(&mut self.status_auto);
                if !quiet {
                    self.note(&host, "Status abrufen", activity::Outcome::Info);
                }
                self.status = Job::Running;
                self.status_requested = Some(Instant::now());
                self.spawn(ctx, move || Msg::Status {
                    host,
                    quiet,
                    result: run_session(&target, &password, ops::fetch_status),
                });
            }
            Action::Import => {
                let (Some(conf), name, peer) = (self.wg.conf.clone(), self.wg.instance.clone(), self.wg.peer.clone())
                else {
                    return;
                };
                self.note(&host, format!("WireGuard '{name}' einspielen"), activity::Outcome::Info);
                self.wg.result = Job::Running;
                self.spawn(ctx, move || Msg::Import {
                    host,
                    result: run_session(&target, &password, |api| {
                        ops::import_wireguard(api, &name, &conf, &peer)
                    }),
                });
            }
        }
    }

    fn handle_messages(&mut self, commands: &mut Vec<Command>) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Subnets(list) => {
                    if self.scan.target.trim().is_empty() {
                        self.scan.target = list.first().cloned().unwrap_or_default();
                    }
                    self.scan.local_subnets = list;
                }
                Msg::Scan(result) => {
                    let target = self.scan.last_run.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
                    match &result {
                        Ok((found, _)) => self.note(
                            "",
                            format!("Scan {target}: {} Router gefunden", found.len()),
                            activity::Outcome::Ok,
                        ),
                        Err(why) => self.note(
                            "",
                            format!("Scan {target} fehlgeschlagen: {why}"),
                            activity::Outcome::Failed,
                        ),
                    }
                    if let (Ok((found, _)), Some((target, count))) = (&result, self.scan.last_run.take()) {
                        commands.push(Command::RecordScan(telco_core::ScanRecord {
                            target,
                            count,
                            found: found.len(),
                            at: jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string(),
                        }));
                    }
                    // Remember the /24 of every router found, so the next scan offers it as a suggestion.
                    if let Ok((found, _)) = &result {
                        for (ip, _) in found {
                            let o = ip.octets();
                            commands.push(Command::AddCidrToHistory(format!("{}.{}.{}.0/24", o[0], o[1], o[2])));
                        }
                    }
                    self.scan.finish(result);
                }
                Msg::File(Some(path)) => self.wg.load(path),
                Msg::File(None) => {}
                Msg::Probe { host, result } => {
                    // A failure is not shown here: the first real action reports it.
                    if self.settle(&host, result, commands).is_ok() {
                        self.note(&host, "Angemeldet", activity::Outcome::Ok);
                    }
                }
                Msg::Status { host, quiet, result } => {
                    self.status = match self.settle(&host, result, commands) {
                        Ok(status) => {
                            if !quiet {
                                self.note(&host, "Status abgerufen", activity::Outcome::Ok);
                            }
                            self.status_shown = Some((host.clone(), status.clone()));
                            Job::Done(status)
                        }
                        Err(why) => Job::Failed(why),
                    };
                }
                Msg::Import { host, result } => {
                    self.wg.result = match self.settle(&host, result, commands) {
                        Ok(()) => {
                            let text = format!(
                                "WireGuard '{}' mit {} Peer(s) eingespielt",
                                self.wg.instance,
                                self.wg.peer_count()
                            );
                            self.note(&host, text, activity::Outcome::Ok);
                            Job::Done(format!(
                                "'{}' mit {} Peer(s) auf dem Router eingespielt.",
                                self.wg.instance,
                                self.wg.peer_count()
                            ))
                        }
                        Err(why) => Job::Failed(why),
                    };
                }
            }
        }
    }

    /// Records the connection on success; forgets the password if the login was refused.
    fn settle<T>(
        &mut self,
        host: &str,
        result: Result<Done<T>, telco_router::Error>,
        commands: &mut Vec<Command>,
    ) -> Result<T, String> {
        match result {
            Ok(done) => {
                commands.push(Command::RecordConnection {
                    host: host.to_owned(),
                    mac: done.mac,
                    device_name: done.device_name,
                    at: jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string(),
                });
                Ok(done.value)
            }
            Err(e) => {
                if matches!(e, telco_router::Error::Login(_)) {
                    self.passwords.remove(host);
                }
                self.note(host, format!("Fehlgeschlagen: {e}"), activity::Outcome::Failed);
                Err(e.to_string())
            }
        }
    }

    /// Draws the whole window content into `ui` and runs the commands the user triggered.
    ///
    /// Kept apart from `eframe::App` so tests can draw it with `egui_kittest` without a window.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let mut commands = Vec::new();
        self.handle_messages(&mut commands);

        egui::Panel::top("menubar")
            .frame(skin::menubar_frame())
            .show(ui, |ui| self.show_menubar(ui));
        egui::Panel::bottom("active-router")
            .frame(skin::statusbar_frame())
            .show(ui, |ui| self.show_active_router(ui));
        egui::Panel::top("ribbon")
            .frame(skin::menubar_frame())
            .show(ui, |ui| self.show_ribbon(ui));
        // After the side menu, so the banner only spans the page and the menu keeps its full height.
        if self.screen == Screen::Scan {
            egui::Panel::top("scan-banner")
                .frame(skin::banner_frame())
                .show(ui, |ui| self.show_scan_banner(ui, &mut commands));
        }
        egui::CentralPanel::default()
            .frame(skin::backdrop_frame(12.0))
            .show(ui, |ui| {
                // The scan page has no box around the results: the table sits on the page itself.
                if self.screen == Screen::Scan {
                    self.show_scan(ui, &mut commands);
                    return;
                }
                skin::card(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    match self.screen {
                        Screen::Scan => {}
                        Screen::Status => self.show_status(ui),
                        Screen::Wireguard => self.show_wireguard(ui),
                        Screen::WgDeploy => self.show_wg_deploy(ui),
                        Screen::Log => self.show_log(ui),
                    }
                });
            });
        self.show_router_dialog(ui.ctx(), &mut commands);
        self.show_password_prompt(ui.ctx());
        if self.prompt.is_none() {
            self.show_update_popup(ui.ctx());
        }

        self.apply_commands(commands);
        // After the commands: the router just added is the active one now.
        if std::mem::take(&mut self.probe_after_frame) {
            self.request(Action::Probe, &ui.ctx().clone());
        }
    }

    fn go(&mut self, screen: Screen, ctx: &egui::Context) {
        if self.screen == screen {
            return;
        }
        self.screen = screen;
        match screen {
            Screen::Scan => self.open_scan(ctx),
            Screen::Status if matches!(self.status, Job::Idle) => self.request(Action::Status, ctx),
            _ => {}
        }
    }

    /// The classic menu bar: file, go to, help.
    fn show_menubar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Datei", |ui| {
                ui.set_width(MENU_WIDTH);
                if ui.button("Beenden").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Gehe zu", |ui| {
                ui.set_width(MENU_WIDTH);
                if ui.button("Router verwalten…").clicked() {
                    self.open_router_dialog();
                    ui.close();
                }
                ui.separator();
                for (screen, name) in [
                    (Screen::Scan, "Netzwerk scannen"),
                    (Screen::Status, "Status"),
                    (Screen::Wireguard, "WireGuard importieren"),
                    (Screen::WgDeploy, "WireGuard aufspielen"),
                    (Screen::Log, "Log"),
                ] {
                    if ui.selectable_label(self.screen == screen, name).clicked() {
                        self.go(screen, &ctx);
                    }
                }
            });
            ui.menu_button("Hilfe", |ui| {
                ui.set_width(MENU_WIDTH);
                ui.label(format!("TelCo {}", telco_core::version()));
                self.show_update_menu(ui);
            });
            if cfg!(debug_assertions) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), shell::show_debug_sign);
            }
        });
    }

    /// The bar at the bottom: which router every action goes to.
    fn show_active_router(&self, ui: &mut egui::Ui) {
        let (text, lamp) = match self.state.active_router() {
            Some(r) => (
                format!(
                    "Ausgewählter Router:  {}   IP: {}   MAC: {}",
                    r.device_name.as_deref().unwrap_or("?"),
                    r.host,
                    r.mac.as_deref().unwrap_or("?")
                ),
                skin::GREEN,
            ),
            None => (
                "Kein Router ausgewählt — über 'Router' oder 'Netzwerk scannen' einen wählen.".to_owned(),
                skin::AMBER,
            ),
        };
        ui.horizontal(|ui| {
            skin::display(ui, lamp, &text);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("Version {}", telco_core::version()));
            });
        });
    }

    fn show_password_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.prompt else { return };
        let (mut ok, mut cancel) = (false, false);
        let host = self.state.active_router().map(|r| r.host.clone()).unwrap_or_default();
        egui::Modal::new(egui::Id::unique("password")).show(ctx, |ui| {
            ui.set_width(320.0);
            let for_label = ui.label(format!("Passwort für {host}"));
            // Pasting replaces what was typed before, by button or by Ctrl+V.
            if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
                prompt.input.clear();
            }
            let edit = ui
                .add(
                    egui::TextEdit::singleline(&mut prompt.input)
                        .password(true)
                        .margin(egui::Margin {
                            left: 12,
                            right: 40,
                            top: 4,
                            bottom: 4,
                        })
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(for_label.id);
            edit.request_focus();
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                ok = true;
            }
            // A small paste button inside the right end of the field.
            let rect = edit.rect;
            let paste_rect = egui::Rect::from_min_max(
                egui::pos2(rect.right() - 32.0, rect.top() + 3.0),
                egui::pos2(rect.right() - 4.0, rect.bottom() - 3.0),
            );
            let paste = skin::paste_icon(ui, paste_rect).on_hover_text("Aus der Zwischenablage einfügen");
            if paste.clicked() {
                // The paste arrives as an event next frame; the field has the focus and takes it.
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                edit.request_focus();
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ok |= ui.add(skin::button("OK").primary()).clicked();
                cancel |= ui.skin_button("Abbrechen").clicked();
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel = true;
        }
        if cancel {
            self.prompt = None;
            self.status = Job::Idle;
        } else if ok && let Some(done) = self.prompt.take() {
            if let Some(host) = self.state.active_host.clone() {
                self.passwords.insert(host, done.input);
            }
            self.start(done.action, ctx);
        }
    }

    /// The update entries of the help menu: look now, and look at every start.
    fn show_update_menu(&mut self, ui: &mut egui::Ui) {
        use telco_update::Status as U;
        let status = self.updater.poll().clone();
        if matches!(status, U::Unavailable(_)) {
            ui.weak("Updates sind in diesem Build nicht eingerichtet.");
            return;
        }
        let checking = matches!(status, U::Checking);
        if ui
            .add_enabled(!checking, egui::Button::new("Nach Updates suchen"))
            .clicked()
        {
            self.update_declined = None;
            self.updater.check();
            ui.close();
        }
        match &status {
            U::Checking => {
                ui.weak("Suche Updates…");
            }
            U::UpToDate => {
                ui.weak("TelCo ist aktuell.");
            }
            U::Failed(why) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("Suche fehlgeschlagen: {why}"));
            }
            _ => {}
        }
        let mut at_start = self.state.check_updates_at_start;
        if ui.checkbox(&mut at_start, "Beim Start suchen").changed() {
            self.state.apply(Command::SetCheckUpdatesAtStart(at_start));
        }
    }

    /// The pop-up that appears only when there is something to do: a new version, the download, a failure.
    fn show_update_popup(&mut self, ctx: &egui::Context) {
        use telco_update::Status as U;
        let status = self.updater.poll().clone();
        let mut accept = false;
        let mut decline = false;
        let mut restart = false;
        match &status {
            U::Available { version, notes } if self.update_declined.as_deref() != Some(version.as_str()) => {
                egui::Modal::new(egui::Id::NULL.with("update-available")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Neues Update verfügbar");
                    ui.label(format!(
                        "TelCo {version} ist da. Installiert ist {}.",
                        telco_core::version()
                    ));
                    // GitHub's generated "Full Changelog" link line is noise in a pop-up.
                    let notes: String = notes
                        .lines()
                        .filter(|line| !line.contains("Full Changelog"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !notes.trim().is_empty() {
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                            ui.weak(notes.trim());
                        });
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        accept = ui.add(skin::button("Aktualisieren").primary()).clicked();
                        decline = ui.skin_button("Ablehnen").clicked();
                    });
                });
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    decline = true;
                }
            }
            U::Downloading { version } => {
                egui::Modal::new(egui::Id::NULL.with("update-download")).show(ctx, |ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Lade TelCo {version}…"));
                    });
                });
            }
            U::Ready { version } => {
                egui::Modal::new(egui::Id::NULL.with("update-ready")).show(ctx, |ui| {
                    ui.set_width(300.0);
                    ui.label(format!("TelCo {version} ist geladen."));
                    restart = ui.add(skin::button("Neu starten").primary()).clicked();
                });
            }
            U::Failed(why) if self.update_accepted => {
                egui::Modal::new(egui::Id::NULL.with("update-failed")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Update fehlgeschlagen");
                    ui.colored_label(ui.visuals().error_fg_color, why);
                    if ui.skin_button("Schließen").clicked() {
                        self.update_accepted = false;
                        self.updater.check();
                    }
                });
            }
            _ => {}
        }
        if accept {
            self.update_accepted = true;
            self.updater.download(true);
        }
        if decline && let U::Available { version, .. } = &status {
            self.update_declined = Some(version.clone());
        }
        if restart {
            self.updater.install_and_restart();
        }
        if matches!(self.updater.status(), U::Restarting) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for TelcoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The program draws its own title bar; tests draw `show` alone, without it.
        egui::Panel::top("title_bar")
            .frame(egui::Frame::new())
            .exact_size(shell::TITLE_BAR_HEIGHT)
            .show(ui, |ui| self.show_title_bar(ui));
        self.show(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        skin::clear_color()
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(STORAGE_KEY, self.state.to_json());
    }
}
