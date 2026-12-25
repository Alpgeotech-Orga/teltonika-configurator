//! The router manager: on the left the saved routers, on the right the settings of the chosen one.
//! Built like the mailbox window of Mailstash.

use std::sync::mpsc;

use telco_core::{Command, RouterEntry};
use telco_router::scan::{PingReport, ping_host};

use crate::TelcoApp;
use crate::skin;

/// Height of the two columns, and the room left and right of the window.
const CONTENT_HEIGHT: f32 = 400.0;
const CONTENT_WIDTH: f32 = 880.0;
/// Width of the list, and of the names in front of the boxes.
const LIST_WIDTH: f32 = 260.0;
const LABEL_WIDTH: f32 = 150.0;
/// Every box of the form is this high.
const BOX_HEIGHT: f32 = 30.0;
/// The buttons that stand side by side are all this wide.
const BUTTON_WIDTH: f32 = 130.0;
const PINGS: u32 = 3;

/// A router as it is edited in the window; `old_host` is its address before, `None` when new.
#[derive(Clone)]
struct Draft {
    old_host: Option<String>,
    entry: RouterEntry,
}

/// A ping test of one address: running, or finished.
enum Ping {
    Running(String, mpsc::Receiver<Result<PingReport, String>>),
    Done(String, Result<PingReport, String>),
}

/// The buttons of the window that act on the program around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pressed {
    /// Keeps the changes and closes.
    Ok,
    /// Keeps the changes and stays open.
    Save,
    /// Closes without them.
    Cancel,
}

/// The open window. Changes only reach the program with "OK" or "Speichern".
pub(crate) struct RouterDialog {
    drafts: Vec<Draft>,
    selected: usize,
    /// Addresses of routers that were taken off the list.
    removed: Vec<String>,
    /// The routers as they were last saved: "Speichern" is for what differs from them.
    saved: Vec<RouterEntry>,
    ping: Option<Ping>,
    /// The button of the ping test was pressed; the test starts after the window is drawn.
    start_ping_request: bool,
    /// Set after "Speichern": the list is read again from the program next frame.
    reload: bool,
}

impl RouterDialog {
    pub(crate) fn new(routers: &[RouterEntry], active: Option<&str>) -> Self {
        let selected = active
            .and_then(|host| routers.iter().position(|r| r.host == host))
            .unwrap_or(0);
        let mut dialog = Self {
            drafts: Vec::new(),
            selected,
            removed: Vec::new(),
            saved: Vec::new(),
            ping: None,
            start_ping_request: false,
            reload: false,
        };
        dialog.load(routers);
        dialog
    }

    fn load(&mut self, routers: &[RouterEntry]) {
        self.drafts = routers
            .iter()
            .map(|r| Draft {
                old_host: Some(r.host.clone()),
                entry: r.clone(),
            })
            .collect();
        self.saved = routers.to_vec();
        self.removed.clear();
        self.selected = self.selected.min(self.drafts.len().saturating_sub(1));
        self.reload = false;
    }

    fn current(&self) -> Option<&RouterEntry> {
        self.drafts.get(self.selected).map(|d| &d.entry)
    }

    fn add(&mut self) {
        self.drafts.push(Draft {
            old_host: None,
            entry: RouterEntry::default(),
        });
        self.selected = self.drafts.len() - 1;
        self.ping = None;
    }

    fn remove(&mut self) {
        if self.selected < self.drafts.len() {
            let gone = self.drafts.remove(self.selected);
            self.removed.extend(gone.old_host);
        }
        self.selected = self.selected.min(self.drafts.len().saturating_sub(1));
        self.ping = None;
    }

    /// Every router has an address, and no address is there twice.
    fn valid(&self) -> bool {
        self.drafts.iter().enumerate().all(|(n, d)| {
            let host = d.entry.host.trim();
            !host.is_empty() && self.drafts.iter().take(n).all(|e| e.entry.host.trim() != host)
        })
    }

    fn changed(&self) -> bool {
        let now: Vec<&RouterEntry> = self.drafts.iter().map(|d| &d.entry).collect();
        now.len() != self.saved.len() || now.iter().zip(&self.saved).any(|(a, b)| *a != b)
    }

    fn commands(&self) -> Vec<Command> {
        let mut commands: Vec<Command> = self.removed.iter().cloned().map(Command::RemoveRouter).collect();
        for draft in &self.drafts {
            let mut entry = draft.entry.clone();
            entry.host = entry.host.trim().to_owned();
            entry.username = match entry.username.trim() {
                "" => "admin".to_owned(),
                user => user.to_owned(),
            };
            if entry.name.trim().is_empty() {
                entry.name = entry.host.clone();
            }
            commands.push(match &draft.old_host {
                Some(old_host) => Command::UpdateRouter {
                    old_host: old_host.clone(),
                    entry,
                },
                None => Command::UpsertRouter(entry),
            });
        }
        if let Some(draft) = self.drafts.get(self.selected) {
            commands.push(Command::SelectRouter(draft.entry.host.trim().to_owned()));
        }
        commands
    }

    /// Takes the result of a running ping test over once it is there.
    fn poll(&mut self) {
        if let Some(Ping::Running(host, result)) = &self.ping
            && let Ok(done) = result.try_recv()
        {
            self.ping = Some(Ping::Done(host.clone(), done));
        }
    }

    fn start_ping(&mut self, ctx: &egui::Context) {
        let Some(host) = self.current().map(|r| r.host.trim().to_owned()) else {
            return;
        };
        let (sender, result) = mpsc::channel();
        let (ctx, target) = (ctx.clone(), host.clone());
        std::thread::spawn(move || {
            let _ = sender.send(ping_host(&target, PINGS));
            ctx.request_repaint();
        });
        self.ping = Some(Ping::Running(host, result));
    }

    /// The routers in their box, with the buttons to add and remove one below.
    fn list(&mut self, ui: &mut egui::Ui, height: f32) {
        ui.label("Router auswählen:");
        let mut chosen = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            let inside = egui::vec2(ui.available_width(), height - 90.0);
            egui::ScrollArea::vertical()
                .id_salt("routers")
                .max_height(inside.y)
                .min_scrolled_height(inside.y)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_width(inside.x);
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        for (n, draft) in self.drafts.iter().enumerate() {
                            let entry = &draft.entry;
                            let title = match entry.name.trim() {
                                "" if entry.host.trim().is_empty() => "(neuer Router)",
                                "" => entry.host.trim(),
                                name => name,
                            };
                            let button = egui::Button::selectable(n == self.selected, title);
                            if ui.add(button.truncate()).on_hover_text(entry.describe()).clicked() {
                                chosen = Some(n);
                            }
                        }
                    });
                });
        });
        if let Some(n) = chosen {
            self.selected = n;
            self.ping = None;
        }
        ui.horizontal(|ui| {
            if button(ui, true, "Neuer Router").clicked() {
                self.add();
            }
            let hint = "Nimmt den Router aus der Liste";
            if button(ui, !self.drafts.is_empty(), "Entfernen")
                .on_hover_text(hint)
                .clicked()
            {
                self.remove();
            }
        });
    }

    /// The settings of the chosen router, one below the other.
    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = BOX_HEIGHT;
        ui.spacing_mut().item_spacing.y = 10.0;
        let Some(current) = self.current() else {
            ui.weak("Mit „Neuer Router“ einen anlegen.");
            return;
        };
        let host = current.host.trim().to_owned();
        let duplicate = !host.is_empty()
            && self
                .drafts
                .iter()
                .enumerate()
                .any(|(n, d)| n != self.selected && d.entry.host.trim() == host);
        let entry = &mut self.drafts[self.selected].entry;
        row(ui, "Name:", |ui, title, width| {
            let edit = egui::TextEdit::singleline(&mut entry.name)
                .hint_text("z. B. Büro")
                .align(egui::Align2::LEFT_CENTER);
            ui.add_sized([width, BOX_HEIGHT], edit).labelled_by(title);
        });
        row(ui, "IP / Host *:", |ui, title, width| {
            let edit = egui::TextEdit::singleline(&mut entry.host)
                .hint_text("Pflichtfeld")
                .align(egui::Align2::LEFT_CENTER);
            ui.add_sized([width, BOX_HEIGHT], edit).labelled_by(title);
        });
        if duplicate {
            ui.colored_label(ui.visuals().error_fg_color, "Diese Adresse ist schon in der Liste.");
        }
        row(ui, "Benutzer:", |ui, title, width| {
            let edit = egui::TextEdit::singleline(&mut entry.username)
                .hint_text("admin")
                .align(egui::Align2::LEFT_CENTER);
            ui.add_sized([width, BOX_HEIGHT], edit).labelled_by(title);
        });
        row(ui, "Zertifikat:", |ui, _, _| {
            let hint = "RutOS nutzt ab Werk ein selbst signiertes Zertifikat; dann bleibt das aus.";
            ui.checkbox(&mut entry.verify_ssl, "HTTPS-Zertifikat prüfen")
                .on_hover_text(hint);
        });
        ui.separator();
        self.ping_row(ui);
        ui.separator();
        let entry = &self.drafts[self.selected].entry;
        for (name, value) in [
            ("Gerät:", entry.device_name.as_deref()),
            ("MAC:", entry.mac.as_deref()),
            ("Zuletzt verbunden:", entry.last_connected.as_deref()),
        ] {
            row(ui, name, |ui, _, _| {
                ui.label(value.unwrap_or("–"));
            });
        }
    }

    /// The ping test of the chosen router: the button and what came out.
    fn ping_row(&mut self, ui: &mut egui::Ui) {
        let host = self.current().map(|r| r.host.trim().to_owned()).unwrap_or_default();
        let idle = !matches!(self.ping, Some(Ping::Running(..)));
        let mut start = false;
        ui.horizontal(|ui| {
            let hint = "Schickt drei Pings an die Adresse und misst die Antwortzeit";
            start = button(ui, idle && !host.is_empty(), "Ping testen")
                .on_hover_text(hint)
                .on_disabled_hover_text("Erst eine Adresse eintragen")
                .clicked();
            match &self.ping {
                Some(Ping::Running(..)) => {
                    ui.spinner();
                    ui.label("Ping läuft …");
                }
                Some(Ping::Done(tested, result)) if *tested == host => match result {
                    Ok(report) if report.received == 0 => {
                        ui.colored_label(ui.visuals().error_fg_color, "Keine Antwort – Router nicht erreichbar.");
                    }
                    Ok(report) => {
                        let ms = report.average_ms.map_or(String::new(), |ms| format!(", Ø {ms:.0} ms"));
                        let text = format!("Erreichbar: {} von {} Antworten{ms}", report.received, report.sent);
                        let color = if report.received == report.sent {
                            skin::GREEN
                        } else {
                            skin::AMBER
                        };
                        ui.colored_label(color, text);
                    }
                    Err(why) => {
                        ui.colored_label(ui.visuals().error_fg_color, why);
                    }
                },
                _ => {}
            }
        });
        if start {
            self.start_ping_request = true;
        }
    }

    /// The buttons at the bottom right, as in other server managers.
    fn closing(&self, ui: &mut egui::Ui) -> Option<Pressed> {
        let mut pressed = None;
        let valid = self.valid();
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), BOX_HEIGHT), right, |ui| {
            let cancel = button(ui, true, "Abbrechen").on_hover_text("Schließt, ohne die Änderungen zu speichern");
            if cancel.clicked() {
                pressed = Some(Pressed::Cancel);
            }
            let first = "Jeder Router braucht eine eigene Adresse";
            if button(ui, valid, "OK")
                .on_hover_text("Speichert und schließt")
                .on_disabled_hover_text(first)
                .clicked()
            {
                pressed = Some(Pressed::Ok);
            }
            let hint = if valid { "Nichts geändert" } else { first };
            if button(ui, valid && self.changed(), "Speichern")
                .on_hover_text("Speichert, das Fenster bleibt offen")
                .on_disabled_hover_text(hint)
                .clicked()
            {
                pressed = Some(Pressed::Save);
            }
        });
        pressed
    }

    /// The whole content of the window.
    fn show(&mut self, ui: &mut egui::Ui) -> Option<Pressed> {
        let screen = ui.ctx().content_rect();
        let width = (screen.width() - 80.0).min(CONTENT_WIDTH);
        let height = (screen.height() - 220.0).clamp(240.0, CONTENT_HEIGHT);
        ui.set_width(width);
        let mut pressed = None;
        ui.horizontal(|ui| {
            ui.heading("Router");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("×").clicked() {
                    pressed = Some(Pressed::Cancel);
                }
            });
        });
        ui.separator();
        let row = egui::Layout::left_to_right(egui::Align::Min);
        ui.allocate_ui_with_layout(egui::vec2(width, height), row, |ui| {
            ui.set_min_height(height);
            let column = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(LIST_WIDTH, height), column, |ui| {
                ui.set_min_size(egui::vec2(LIST_WIDTH, height));
                self.list(ui, height);
            });
            ui.add_space(8.0);
            let rest = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(rest, height), column, |ui| {
                egui::Frame::group(ui.style()).inner_margin(12).show(ui, |ui| {
                    let inside = egui::vec2(ui.available_width(), height - 28.0);
                    egui::ScrollArea::vertical()
                        .id_salt("router_details")
                        .max_height(inside.y)
                        .min_scrolled_height(inside.y)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.set_width(inside.x);
                            self.fields(ui);
                        });
                });
            });
        });
        ui.separator();
        self.closing(ui).or(pressed)
    }
}

/// A button as wide as its neighbours.
fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let button = egui::Button::new(text).min_size(egui::vec2(BUTTON_WIDTH, BOX_HEIGHT));
    ui.add_enabled(enabled, button)
}

/// One line of the form: the name, and a box over the rest of the width. `add` gets the id of
/// the name and the width that is left.
fn row(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui, egui::Id, f32)) {
    ui.horizontal(|ui| {
        let left = egui::Layout::left_to_right(egui::Align::Center);
        let title = ui
            .allocate_ui_with_layout(egui::vec2(LABEL_WIDTH, BOX_HEIGHT), left, |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(name).id
            })
            .inner;
        let width = ui.available_width();
        add(ui, title, width);
    });
}

impl TelcoApp {
    /// Opens the router manager on the active router.
    pub(crate) fn open_router_dialog(&mut self) {
        let active = self.state.active_host.clone();
        self.router_dialog = Some(RouterDialog::new(&self.state.routers, active.as_deref()));
    }

    pub(crate) fn show_router_dialog(&mut self, ctx: &egui::Context, commands: &mut Vec<Command>) {
        let Some(dialog) = &mut self.router_dialog else { return };
        if dialog.reload {
            // After "Speichern": what the program holds now is the new saved state.
            if let Some(host) = dialog.current().map(|r| r.host.trim().to_owned()) {
                dialog.selected = self.state.routers.iter().position(|r| r.host == host).unwrap_or(0);
            }
            dialog.load(&self.state.routers);
        }
        dialog.poll();
        let mut pressed = None;
        let modal = egui::Modal::new(egui::Id::unique("router_dialog")).show(ctx, |ui| {
            pressed = dialog.show(ui);
        });
        if std::mem::take(&mut dialog.start_ping_request) {
            dialog.start_ping(ctx);
        }
        match pressed {
            Some(Pressed::Save) => {
                commands.extend(dialog.commands());
                dialog.reload = true;
            }
            Some(Pressed::Ok) => {
                commands.extend(dialog.commands());
                self.router_dialog = None;
            }
            Some(Pressed::Cancel) => self.router_dialog = None,
            None if modal.should_close() => self.router_dialog = None,
            None => {}
        }
    }
}
