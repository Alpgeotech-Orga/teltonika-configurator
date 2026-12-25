//! The frame the program draws itself: title bar and ribbon.

use crate::skin::BLUE;
use crate::{Screen, TelcoApp};
use telco_core::Command;

type Icon = fn(&egui::Painter, egui::Rect);

/// Height of the title bar the program draws itself.
pub(crate) const TITLE_BAR_HEIGHT: f32 = 32.0;
const ORANGE: egui::Color32 = egui::Color32::from_rgb(205, 120, 10);

impl TelcoApp {
    /// The ribbon: one large button per page; a line separates the groups. "Router" opens the
    /// router manager; the arrow beside it drops the list of the saved routers.
    pub(crate) fn show_ribbon(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut commands = Vec::new();
        ui.horizontal_wrapped(|ui| {
            let spacing = ui.spacing().item_spacing.x;
            ui.spacing_mut().item_spacing.x = 1.0;
            let manager = ribbon_button(ui, "Router", "Router verwalten", router_icon, false);
            if manager.clicked() {
                self.open_router_dialog();
            }
            let arrow = drop_button(ui, "Router wechseln");
            let both = manager.rect.union(arrow.rect);
            egui::Popup::menu(&arrow)
                .anchor(both)
                .align(egui::RectAlign::BOTTOM)
                .show(|ui| {
                    ui.set_min_width(both.width().max(180.0));
                    if self.state.routers.is_empty() {
                        ui.weak("Noch kein Router angelegt");
                    }
                    ui.spacing_mut().button_padding.x = 14.0;
                    for router in &self.state.routers {
                        let active = self.state.active_host.as_deref() == Some(router.host.as_str());
                        let title = match router.name.trim() {
                            "" => router.host.as_str(),
                            name => name,
                        };
                        let entry = egui::Button::selectable(active, title);
                        if ui.add(entry).on_hover_text(router.describe()).clicked() {
                            commands.push(Command::SelectRouter(router.host.clone()));
                            ui.close();
                        }
                    }
                });
            ui.spacing_mut().item_spacing.x = spacing;
            let pages: [(Screen, &str, &str, Icon); 5] = [
                (Screen::Scan, "Netzwerk scannen", "Router im Netzwerk suchen", scan_icon),
                (Screen::Status, "Status", "Status des gewählten Routers", status_icon),
                (
                    Screen::Wireguard,
                    "WireGuard importieren",
                    "WireGuard-Konfiguration laden und alle Einstellungen ansehen",
                    import_icon,
                ),
                (
                    Screen::WgDeploy,
                    "WireGuard aufspielen",
                    "Importierten Tunnel auf den Router einspielen",
                    deploy_icon,
                ),
                (Screen::Log, "Log", "Was am Router gemacht wurde", log_icon),
            ];
            for (i, (screen, name, hint, icon)) in pages.into_iter().enumerate() {
                if i == 1 || i == 4 {
                    ui.separator();
                }
                if ribbon_button(ui, name, hint, icon, self.screen == screen).clicked() {
                    self.go(screen, &ctx);
                }
            }
        });
        self.apply_commands(commands);
    }
}

/// The narrow button beside a ribbon button that drops its menu.
fn drop_button(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, 54.0), egui::Sense::click());
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    let middle = egui::pos2(rect.center().x, rect.top() + 18.0);
    let points = [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)].map(|(x, y)| middle + egui::vec2(x, y));
    let arrow = egui::Shape::convex_polygon(points.to_vec(), visuals.text_color(), egui::Stroke::NONE);
    ui.painter().add(arrow);
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response.on_hover_text(name)
}

/// A large ribbon button: a drawn icon above its name.
fn ribbon_button(ui: &mut egui::Ui, label: &str, hint: &str, icon: Icon, selected: bool) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), egui::Color32::WHITE)
        .size()
        .x;
    let width = (text_width + 24.0).clamp(64.0, 200.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 54.0), egui::Sense::click());
    let visuals = ui.style().interact(&response);
    if selected {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().selection.bg_fill.gamma_multiply(0.25));
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    let middle = egui::pos2(rect.center().x, rect.top() + 18.0);
    icon(
        ui.painter(),
        egui::Rect::from_center_size(middle, egui::vec2(28.0, 22.0)),
    );
    let color = visuals.text_color();
    let text = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let at = egui::pos2(rect.center().x, rect.bottom() - 11.0) - text.size() / 2.0;
    ui.painter().galley(at, text, color);
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response.on_hover_text(hint).on_disabled_hover_text(hint)
}

fn router_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let body = egui::Rect::from_min_max(
        egui::pos2(area.left(), area.center().y + 1.0),
        egui::pos2(area.right(), area.bottom()),
    );
    painter.rect_stroke(body, 2.0, line, egui::StrokeKind::Inside);
    painter.circle_filled(egui::pos2(body.left() + 6.0, body.center().y), 1.6, BLUE);
    painter.circle_filled(egui::pos2(body.left() + 11.0, body.center().y), 1.6, BLUE);
    for x in [0.2, 0.8] {
        let foot = egui::pos2(area.left() + area.width() * x, body.top());
        painter.line_segment([foot, foot + egui::vec2(0.0, -8.0)], line);
    }
}

fn scan_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let centre = area.center() + egui::vec2(-2.0, -1.0);
    painter.circle_stroke(centre, 7.0, line);
    let from = centre + egui::vec2(5.0, 5.0);
    painter.line_segment([from, from + egui::vec2(6.0, 6.0)], line);
}

fn status_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let at = |x: f32, y: f32| egui::pos2(area.left() + area.width() * x, area.top() + area.height() * y);
    let points = vec![
        at(0.0, 0.55),
        at(0.28, 0.55),
        at(0.4, 0.1),
        at(0.6, 0.95),
        at(0.72, 0.55),
        at(1.0, 0.55),
    ];
    painter.add(egui::Shape::line(points, line));
}

fn log_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let page = area.shrink2(egui::vec2(5.0, 0.0));
    painter.rect_stroke(page, 2.0, line, egui::StrokeKind::Inside);
    for y in [0.3, 0.52, 0.74] {
        let at = page.top() + page.height() * y;
        painter.hline(page.left() + 4.0..=page.right() - 4.0, at, egui::Stroke::new(1.4, BLUE));
    }
}

fn import_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let (x, top) = (area.center().x, area.top());
    painter.line_segment([egui::pos2(x, top), egui::pos2(x, top + 13.0)], line);
    painter.line_segment([egui::pos2(x, top + 14.0), egui::pos2(x - 5.0, top + 9.0)], line);
    painter.line_segment([egui::pos2(x, top + 14.0), egui::pos2(x + 5.0, top + 9.0)], line);
    painter.hline(area.left() + 2.0..=area.right() - 2.0, area.bottom() - 1.0, line);
}

fn deploy_icon(painter: &egui::Painter, area: egui::Rect) {
    let line = egui::Stroke::new(1.8, BLUE);
    let (x, top) = (area.center().x, area.top());
    painter.line_segment([egui::pos2(x, top + 14.0), egui::pos2(x, top + 1.0)], line);
    painter.line_segment([egui::pos2(x, top), egui::pos2(x - 5.0, top + 5.0)], line);
    painter.line_segment([egui::pos2(x, top), egui::pos2(x + 5.0, top + 5.0)], line);
    painter.hline(area.left() + 2.0..=area.right() - 2.0, area.bottom() - 1.0, line);
}

/// Says in large letters that this is a debug build.
pub(crate) fn show_debug_sign(ui: &mut egui::Ui) {
    let text = egui::RichText::new(" DEBUG ")
        .size(22.0)
        .strong()
        .color(egui::Color32::WHITE)
        .background_color(ORANGE);
    ui.label(text);
}

/// The colors of the title bar: those of the title bar of Windows 11 in the theme of the program.
struct TitleLook {
    background: egui::Color32,
    text: egui::Color32,
    hover: egui::Color32,
}

impl TitleLook {
    const CLOSE_RED: egui::Color32 = egui::Color32::from_rgb(196, 43, 28);

    fn of(ui: &egui::Ui) -> Self {
        if ui.visuals().dark_mode {
            Self {
                background: egui::Color32::from_rgb(32, 32, 32),
                text: egui::Color32::WHITE,
                hover: egui::Color32::from_white_alpha(15),
            }
        } else {
            Self {
                background: egui::Color32::WHITE,
                text: egui::Color32::BLACK,
                hover: egui::Color32::from_black_alpha(26),
            }
        }
    }
}

/// The icon of the program, shrunk once to a size that stays sharp at 16 points.
fn title_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const SIZE: usize = 48;
    let id = egui::Id::unique("title_bar_icon");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png")).ok()?;
    let (width, height) = (icon.width as usize, icon.height as usize);
    // Every new pixel is the average of the old ones it covers, with the transparency counted in.
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (x0, x1) = (x * width / SIZE, ((x + 1) * width / SIZE).max(x * width / SIZE + 1));
            let (y0, y1) = (y * height / SIZE, ((y + 1) * height / SIZE).max(y * height / SIZE + 1));
            let (mut sum, mut count) = ([0.0_f32; 4], 0.0_f32);
            for sy in y0..y1.min(height) {
                for sx in x0..x1.min(width) {
                    let at = (sy * width + sx) * 4;
                    let alpha = f32::from(icon.rgba[at + 3]);
                    for k in 0..3 {
                        sum[k] += f32::from(icon.rgba[at + k]) * alpha;
                    }
                    sum[3] += alpha;
                    count += 1.0;
                }
            }
            let alpha = sum[3] / count.max(1.0);
            for k in 0..3 {
                rgba.push(if sum[3] > 0.0 {
                    (sum[k] / sum[3]).round() as u8
                } else {
                    0
                });
            }
            rgba.push(alpha.round() as u8);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba);
    let texture = ctx.load_texture("title_bar_icon", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// The width of a button of the title bar, as in Windows.
const WINDOW_BUTTON_WIDTH: f32 = 46.0;

/// The three buttons at the right end of the title bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl WindowButton {
    fn label(self) -> &'static str {
        match self {
            Self::Minimize => "Fenster minimieren",
            Self::Maximize => "Fenster maximieren",
            Self::Restore => "Fenster wiederherstellen",
            Self::Close => "Fenster schließen",
        }
    }
}

/// One button of the title bar with its sign drawn by hand: the font has no such signs.
fn window_button(ui: &mut egui::Ui, kind: WindowButton) -> egui::Response {
    let size = egui::vec2(WINDOW_BUTTON_WIDTH, TITLE_BAR_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, kind.label()));
    let response = response.on_hover_text(kind.label());
    let close = kind == WindowButton::Close;
    let look = TitleLook::of(ui);
    if response.hovered() {
        let fill = if close { TitleLook::CLOSE_RED } else { look.hover };
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let color = if close && response.hovered() {
        egui::Color32::WHITE
    } else {
        look.text
    };
    let line = egui::Stroke::new(1.0, color);
    // On the middle of a pixel, so that the thin lines stay sharp.
    let c = egui::pos2(rect.center().x.round() + 0.5, rect.center().y.round() + 0.5);
    let at = |dx: f32, dy: f32| c + egui::vec2(dx, dy);
    let painter = ui.painter();
    match kind {
        WindowButton::Minimize => {
            painter.line_segment([at(-5.0, 0.0), at(5.0, 0.0)], line);
        }
        WindowButton::Maximize => {
            painter.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                0.0,
                line,
                egui::StrokeKind::Inside,
            );
        }
        WindowButton::Restore => {
            painter.rect_stroke(
                egui::Rect::from_min_size(at(-5.0, -2.0), egui::vec2(8.0, 8.0)),
                0.0,
                line,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([at(-2.0, -5.0), at(5.0, -5.0)], line);
            painter.line_segment([at(5.0, -5.0), at(5.0, 3.0)], line);
        }
        WindowButton::Close => {
            painter.line_segment([at(-5.0, -5.0), at(5.0, 5.0)], line);
            painter.line_segment([at(-5.0, 5.0), at(5.0, -5.0)], line);
        }
    }
    response
}

impl TelcoApp {
    /// The title bar the program draws itself, because the one of Windows has no room for a link:
    /// the name at the left, at the right the link to GitHub and then minimize, maximize and close.
    /// Dragging it moves the window, a double click maximizes it.
    pub fn show_title_bar(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let (rect, drag) = ui.allocate_exact_size(egui::vec2(width, TITLE_BAR_HEIGHT), egui::Sense::click_and_drag());
        let look = TitleLook::of(ui);
        ui.painter().rect_filled(rect, 0.0, look.background);
        // The icon and the name as Windows shows them: 16 points, 12 from the edge.
        let mut text_left = rect.left() + 12.0;
        if let Some(icon) = title_icon(ui.ctx()) {
            let area = egui::Rect::from_min_size(egui::pos2(text_left, rect.center().y - 8.0), egui::vec2(16.0, 16.0));
            let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(icon.id(), area, whole, egui::Color32::WHITE);
            text_left = area.right() + 8.0;
        }
        ui.painter().text(
            egui::pos2(text_left, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "TelCo",
            egui::FontId::proportional(12.0),
            look.text,
        );
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut bar = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        // Added after the drag area, so that they are on top of it.
        let ctx = bar.ctx().clone();
        if window_button(&mut bar, WindowButton::Close).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let middle = if maximized {
            WindowButton::Restore
        } else {
            WindowButton::Maximize
        };
        if window_button(&mut bar, middle).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        if window_button(&mut bar, WindowButton::Minimize).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        bar.add_space(8.0);
        show_repository_link(&mut bar);
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
    }
}

/// A small sign and "GitHub": opens the page of the program in the browser.
fn show_repository_link(ui: &mut egui::Ui) {
    let font = egui::FontId::proportional(12.0);
    let color = TitleLook::of(ui).text;
    let galley = ui.painter().layout_no_wrap("GitHub".into(), font, color);
    let icon = 14.0;
    let size = egui::vec2(icon + 5.0 + galley.size().x + 8.0, galley.size().y.max(icon) + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, "GitHub"));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("TelCo auf GitHub öffnen");
    let tint = if response.hovered() { BLUE } else { color };
    let painter = ui.painter();
    let area = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 4.0, rect.center().y - icon / 2.0),
        egui::vec2(icon, icon),
    );
    repository_icon(painter, area, tint);
    painter.galley(
        egui::pos2(area.right() + 5.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tint,
    );
    if response.clicked() {
        let url = format!("https://github.com/{}", telco_core::UPDATE_REPO);
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

/// A branch of three dots: the sign of a repository.
fn repository_icon(painter: &egui::Painter, area: egui::Rect, color: egui::Color32) {
    let line = egui::Stroke::new(1.4, color);
    let at = |x: f32, y: f32| egui::pos2(area.left() + area.width() * x, area.top() + area.height() * y);
    let (top, bottom, side) = (at(0.25, 0.14), at(0.25, 0.86), at(0.75, 0.3));
    let fork = at(0.25, 0.62);
    painter.line_segment([top, bottom], line);
    painter.line_segment([side, at(0.75, 0.42)], line);
    painter.line_segment([at(0.75, 0.42), fork], line);
    for dot in [top, bottom, side] {
        painter.circle_filled(dot, 2.2, color);
    }
}
