//! Integration tests: the real UI code, drawn headless by `egui_kittest`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use telco_core::{Command, RouterEntry};
use telco_ui::{Screen, TelcoApp};

fn harness() -> Harness<'static, TelcoApp> {
    Harness::builder()
        .with_size(egui::vec2(1000.0, 780.0))
        .build_ui_state(|ui, app: &mut TelcoApp| app.show(ui), TelcoApp::default())
}

#[test]
fn every_menu_entry_is_reachable_by_its_visible_label() {
    let h = harness();
    for label in [
        "Router",
        "Netzwerk scannen",
        "Status",
        "WireGuard importieren",
        "WireGuard aufspielen",
        "Log",
    ] {
        // The first screen shows its heading too, so a label may appear more than once.
        assert!(h.get_all_by_label(label).next().is_some(), "missing {label}");
    }
}

#[test]
fn without_a_router_the_bar_says_so_and_commands_need_one() {
    let mut h = harness();
    // The bar and the first page (Status) both say it.
    assert!(h.get_all_by_label_contains("Kein Router ausgewählt").count() >= 1);
    // Importing needs no router; deploying does.
    h.get_by_label("WireGuard importieren").click();
    h.run();
    assert_eq!(h.state().screen(), Screen::Wireguard);
    h.get_by_label("Noch keine Datei geladen.");
    h.get_by_label("WireGuard aufspielen").click();
    h.run();
    assert_eq!(h.state().screen(), Screen::WgDeploy);
    h.get_by_label("Kein Router ausgewählt.");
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
    h.get_by_label("Netzwerk scannen").click();
    h.run();
    h.get_by_label("192.168.50.0/24");
    h.get_by_label("Scannen");
}

#[test]
fn the_status_screen_offers_a_refresh_by_button_f5_and_a_timer() {
    let mut h = harness();
    h.state_mut()
        .state
        .apply(Command::UpsertRouter(RouterEntry::new("192.168.1.1", "admin", None)));
    h.state_mut().state.apply(Command::SelectRouter("192.168.1.1".into()));
    // The first page is Status already, so go away and come back.
    h.get_by_label("Netzwerk scannen").click();
    h.run();
    h.get_by_label("Status").click();
    h.run();
    h.get_by_label_contains("Aktualisieren (F5)");
    h.get_by_label_contains("Automatisch alle 10 s");
}

#[test]
fn the_scan_screen_offers_the_recent_searches_as_buttons() {
    let mut h = harness();
    h.state_mut().state.apply(Command::RecordScan(telco_core::ScanRecord {
        target: "10.111.4.0/24".into(),
        count: 256,
        found: 4,
        at: "2026-12-11 10:00:00".into(),
    }));
    h.get_by_label("Netzwerk scannen").click();
    h.run();
    h.get_by_label("Zuletzt gesucht:");
    h.get_by_label("10.111.4.0/24").click();
    h.run();
}

#[test]
fn the_router_button_opens_the_two_part_window_and_ok_saves_a_new_router() {
    let mut h = harness();
    h.get_by_label("Router").click();
    h.run();
    h.get_by_label("Neuer Router").click();
    h.run();
    h.run();
    // Name comes first, then the address.
    let fields: Vec<_> = h.get_all_by_role(egui::accesskit::Role::TextInput).collect();
    assert_eq!(fields.len(), 3, "name, host and user");
    fields[1].click();
    h.run();
    h.get_all_by_role(egui::accesskit::Role::TextInput)
        .nth(1)
        .unwrap()
        .type_text("10.1.1.1");
    h.run();
    h.get_by_label("OK").click();
    h.run();
    let state = &h.state().state;
    assert_eq!(state.routers.len(), 1);
    assert_eq!(state.routers[0].host, "10.1.1.1");
    assert_eq!(state.routers[0].username, "admin");
    assert_eq!(state.active_host.as_deref(), Some("10.1.1.1"));
}
