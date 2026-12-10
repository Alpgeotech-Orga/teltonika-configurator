//! Integration tests: the real UI code, drawn headless by `egui_kittest`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use telco_core::{Command, RouterEntry, Theme};
use telco_ui::{Screen, TelcoApp};

fn harness() -> Harness<'static, TelcoApp> {
    Harness::new_ui_state(|ui, app: &mut TelcoApp| app.show(ui), TelcoApp::default())
}

#[test]
fn every_menu_entry_is_reachable_by_its_visible_label() {
    let h = harness();
    for label in [
        "Letzte Verbindungen",
        "Router scannen",
        "Status",
        "WireGuard importieren",
        "Hell",
        "Dunkel",
    ] {
        // The first screen shows its heading too, so a label may appear more than once.
        assert!(h.get_all_by_label(label).next().is_some(), "missing {label}");
    }
}

#[test]
fn without_a_router_the_bar_says_so_and_commands_need_one() {
    let mut h = harness();
    h.get_by_label_contains("Kein aktiver Router");
    h.get_by_label("WireGuard importieren").click();
    h.run();
    assert_eq!(h.state().screen(), Screen::Wireguard);
    h.get_by_label("Kein aktiver Router.");
}

#[test]
fn adding_a_router_by_hand_activates_it_and_shows_it_in_the_bar() {
    let mut h = harness();
    h.state_mut()
        .state
        .apply(Command::UpsertRouter(RouterEntry::new("192.168.1.1", "admin", None)));
    h.state_mut().state.apply(Command::SelectRouter("192.168.1.1".into()));
    h.run();
    h.get_by_label_contains("IP: 192.168.1.1");
}

#[test]
fn the_scan_screen_offers_known_router_subnets() {
    let mut h = harness();
    h.state_mut()
        .state
        .apply(Command::UpsertRouter(RouterEntry::new("192.168.50.1", "admin", None)));
    h.get_by_label("Router scannen").click();
    h.run();
    h.get_by_label("192.168.50.0/24");
    h.get_by_label("Scannen");
}

#[test]
fn picking_a_theme_changes_the_state() {
    let mut h = harness();
    h.get_by_label("Dunkel").click();
    h.run();
    assert_eq!(h.state().state.theme, Theme::Dark);
}

#[test]
fn the_status_screen_offers_a_refresh_by_button_f5_and_a_timer() {
    let mut h = harness();
    h.state_mut()
        .state
        .apply(Command::UpsertRouter(RouterEntry::new("192.168.1.1", "admin", None)));
    h.state_mut().state.apply(Command::SelectRouter("192.168.1.1".into()));
    h.get_by_label("Status").click();
    h.run();
    h.get_by_label_contains("Aktualisieren (F5)");
    h.get_by_label_contains("Automatisch alle 10 s");
}
