//! The log page: everything the program does with a router, in the order it happened.

use telco_core::Command;

use crate::TelcoApp;
use crate::skin::{self, UiExt};

/// The log keeps this many lines; the oldest go first.
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Info,
    Ok,
    Failed,
}

pub(crate) struct Entry {
    at: String,
    /// The router the line is about; empty for what concerns no single router.
    host: String,
    text: String,
    outcome: Outcome,
}

fn now() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

impl TelcoApp {
    /// Adds a line to the log. The same line twice in a row (a failing refresh) is kept once.
    pub(crate) fn note(&mut self, host: &str, text: impl Into<String>, outcome: Outcome) {
        let text = text.into();
        if self
            .activity
            .last()
            .is_some_and(|last| last.host == host && last.text == text && last.outcome == outcome)
        {
            return;
        }
        telco_router::trace!("log {host}: {text}");
        self.activity.push(Entry {
            at: now(),
            host: host.to_owned(),
            text,
            outcome,
        });
        if self.activity.len() > MAX_ENTRIES {
            self.activity.remove(0);
        }
    }

    /// Writes down what the commands change about the routers, then runs them.
    pub(crate) fn apply_commands(&mut self, commands: Vec<Command>) {
        for command in commands {
            match &command {
                Command::UpsertRouter(entry) => {
                    let known = self.state.routers.iter().any(|r| r.host == entry.host);
                    let text = if known { "Router geändert" } else { "Router angelegt" };
                    self.note(&entry.host.clone(), text, Outcome::Info);
                }
                Command::UpdateRouter { old_host, entry } => {
                    let text = if *old_host == entry.host {
                        "Router geändert".to_owned()
                    } else {
                        format!("Router geändert, neue Adresse (vorher {old_host})")
                    };
                    self.note(&entry.host.clone(), text, Outcome::Info);
                }
                Command::RemoveRouter(host) => self.note(&host.clone(), "Router entfernt", Outcome::Info),
                Command::SelectRouter(host) if self.state.active_host.as_deref() != Some(host.as_str()) => {
                    self.note(&host.clone(), "Router ausgewählt", Outcome::Info);
                }
                _ => {}
            }
            self.state.apply(command);
        }
    }

    pub(crate) fn show_log(&mut self, ui: &mut egui::Ui) {
        skin::heading(ui, "Log");
        ui.weak("Alles, was in dieser Sitzung am Router gemacht wurde.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.skin_button("Kopieren").clicked() {
                ui.ctx().copy_text(self.log_text());
            }
            if ui.skin_button("Leeren").clicked() {
                self.activity.clear();
            }
        });
        ui.add_space(4.0);
        if self.activity.is_empty() {
            ui.label("Noch nichts protokolliert.");
            return;
        }
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                egui::Grid::new("activity-log")
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for entry in &self.activity {
                            ui.weak(&entry.at);
                            ui.label(if entry.host.is_empty() { "—" } else { &entry.host });
                            match entry.outcome {
                                Outcome::Failed => ui.colored_label(ui.visuals().error_fg_color, &entry.text),
                                Outcome::Ok => ui.colored_label(skin::GREEN, &entry.text),
                                Outcome::Info => ui.label(&entry.text),
                            };
                            ui.end_row();
                        }
                    });
            });
    }

    /// The whole log as plain text, one line per entry.
    fn log_text(&self) -> String {
        self.activity
            .iter()
            .map(|e| {
                format!(
                    "{}\t{}\t{}",
                    e.at,
                    if e.host.is_empty() { "-" } else { &e.host },
                    e.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
