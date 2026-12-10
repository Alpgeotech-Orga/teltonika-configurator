//! The look of the app: a dark, dense "control room". Near-black ground, thin-bordered panels,
//! monospace capitals for titles, small status squares and pills. One skin only; text keeps a high
//! contrast and every control shows a visible focus ring.

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Response, RichText, Role, Sense, Stroke, StrokeKind, TextStyle, Ui,
    Widget, WidgetInfo, vec2,
};

const GROUND: Color32 = Color32::from_rgb(0x0A, 0x0B, 0x0D);
const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x0F, 0x12);
const PANEL: Color32 = Color32::from_rgb(0x10, 0x12, 0x15);
const SURFACE: Color32 = Color32::from_rgb(0x16, 0x18, 0x1C);
const SURFACE_HOT: Color32 = Color32::from_rgb(0x1D, 0x20, 0x26);
const FIELD: Color32 = Color32::from_rgb(0x0B, 0x0C, 0x0E);
const BORDER: Color32 = Color32::from_rgb(0x23, 0x27, 0x2D);
const BORDER_HOT: Color32 = Color32::from_rgb(0x3C, 0x43, 0x4D);
const TEXT: Color32 = Color32::from_rgb(0xDC, 0xDF, 0xE4);
const MUTED: Color32 = Color32::from_rgb(0x8A, 0x91, 0x9B);
const DISABLED: Color32 = Color32::from_rgb(0x55, 0x5A, 0x62);
const BLUE: Color32 = Color32::from_rgb(0x5B, 0x8C, 0xFF);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);

pub const GREEN: Color32 = Color32::from_rgb(0x4A, 0xDE, 0x80);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x20);
pub const RED: Color32 = ERROR;

const RADIUS: u8 = 6;

/// Installs the skin. The app has no other theme, so the dark scheme is locked.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.5));
        style.text_styles.insert(TextStyle::Heading, FontId::monospace(18.0));
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = GROUND;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, BORDER_HOT);
        v.window_corner_radius = CornerRadius::same(8);
        v.window_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(200),
        };
        v.popup_shadow = v.window_shadow;
        v.extreme_bg_color = FIELD; // text fields
        v.faint_bg_color = Color32::from_rgb(0x12, 0x14, 0x17);
        v.error_fg_color = ERROR;
        v.hyperlink_color = BLUE;
        v.selection.bg_fill = Color32::from_rgb(0x1F, 0x3A, 0x6B);
        v.selection.stroke = Stroke::new(1.0, BLUE);

        let r = CornerRadius::same(RADIUS);
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.corner_radius = r;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.fg_stroke = Stroke::new(1.0, TEXT);
        }
        v.widgets.inactive.bg_fill = SURFACE;
        v.widgets.inactive.weak_bg_fill = SURFACE;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_HOT);
        v.widgets.hovered.bg_fill = SURFACE_HOT;
        v.widgets.hovered.weak_bg_fill = SURFACE_HOT;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, BLUE);
        v.widgets.active.bg_fill = PANEL;
        v.widgets.active.weak_bg_fill = PANEL;
        v.widgets.active.bg_stroke = Stroke::new(1.0, BLUE);
    });
}

/// A flat button. `primary` is the one main action of a screen, `selected` marks a toggle that is on,
/// `nav` makes it a full-width menu row.
pub struct SkinButton {
    text: String,
    primary: bool,
    selected: bool,
    wide: bool,
    nav: bool,
    danger: bool,
}

pub fn button(text: impl Into<String>) -> SkinButton {
    SkinButton {
        text: text.into(),
        primary: false,
        selected: false,
        wide: false,
        nav: false,
        danger: false,
    }
}

impl SkinButton {
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A button that stops something: outlined in red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// A row of the side menu: no frame until hovered, an accent bar when selected.
    pub fn nav(mut self) -> Self {
        self.nav = true;
        self.wide = true;
        self
    }
}

impl Widget for SkinButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let enabled = ui.is_enabled();
        let font = TextStyle::Button.resolve(ui.style());
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.clone(), font, Color32::PLACEHOLDER);
        let pad = ui.spacing().button_padding;
        let mut size = galley.size() + 2.0 * pad;
        size.y = size.y.max(ui.spacing().interact_size.y);
        if self.wide {
            size.x = ui.available_width();
        }
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &self.text));
        if enabled {
            response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let down = enabled && response.is_pointer_button_down_on();
        let hot = enabled && response.hovered();
        // (fill, border, text)
        let (fill, edge, ink) = if !enabled {
            (Color32::from_rgb(0x12, 0x13, 0x16), BORDER, DISABLED)
        } else if self.nav {
            match (self.selected, down, hot) {
                (true, _, _) => (
                    Color32::from_rgb(0x15, 0x1B, 0x24),
                    Color32::TRANSPARENT,
                    Color32::WHITE,
                ),
                (_, true, _) => (SURFACE, Color32::TRANSPARENT, TEXT),
                (_, _, true) => (Color32::from_rgb(0x13, 0x15, 0x19), Color32::TRANSPARENT, TEXT),
                _ => (Color32::TRANSPARENT, Color32::TRANSPARENT, MUTED),
            }
        } else if self.danger {
            match (down, hot) {
                (true, _) => (Color32::from_rgb(0x24, 0x0E, 0x0E), RED, RED),
                (_, true) => (
                    Color32::from_rgb(0x3A, 0x15, 0x15),
                    RED,
                    Color32::from_rgb(0xFF, 0x9A, 0x9A),
                ),
                _ => (
                    Color32::from_rgb(0x2A, 0x11, 0x11),
                    Color32::from_rgb(0xB8, 0x4A, 0x4A),
                    RED,
                ),
            }
        } else if self.primary {
            match (down, hot) {
                (true, _) => (Color32::from_rgb(0x0C, 0x1D, 0x13), GREEN, GREEN),
                (_, true) => (
                    Color32::from_rgb(0x15, 0x34, 0x22),
                    GREEN,
                    Color32::from_rgb(0x86, 0xEF, 0xAC),
                ),
                _ => (
                    Color32::from_rgb(0x10, 0x26, 0x1A),
                    Color32::from_rgb(0x2E, 0x9E, 0x5B),
                    GREEN,
                ),
            }
        } else if self.selected {
            (Color32::from_rgb(0x15, 0x1F, 0x33), BLUE, Color32::WHITE)
        } else {
            match (down, hot) {
                (true, _) => (PANEL, BLUE, TEXT),
                (_, true) => (SURFACE_HOT, BORDER_HOT, Color32::WHITE),
                _ => (SURFACE, BORDER_HOT, TEXT),
            }
        };

        let painter = ui.painter();
        let radius = CornerRadius::same(RADIUS);
        painter.rect_filled(rect, radius, fill);
        if edge != Color32::TRANSPARENT {
            painter.rect_stroke(rect, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
        }
        if self.nav && self.selected {
            let bar = egui::Rect::from_min_max(
                egui::pos2(rect.min.x, rect.min.y + 6.0),
                egui::pos2(rect.min.x + 3.0, rect.max.y - 6.0),
            );
            painter.rect_filled(bar, CornerRadius::same(2), GREEN);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(RADIUS + 2),
                Stroke::new(2.0, Color32::from_rgb(0xF2, 0x9B, 0x1D)),
                StrokeKind::Middle,
            );
        }

        let x = if self.wide {
            rect.min.x + pad.x + if self.nav { 4.0 } else { 0.0 }
        } else {
            rect.center().x - galley.size().x / 2.0
        };
        painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
        response
    }
}

/// `ui.skin_button("Text")` for the many plain buttons.
pub trait UiExt {
    fn skin_button(&mut self, text: impl Into<String>) -> Response;
}

impl UiExt for Ui {
    fn skin_button(&mut self, text: impl Into<String>) -> Response {
        self.add(button(text))
    }
}

/// Monospace capitals with letter spacing: the voice of every title.
fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text.to_uppercase())
        .family(FontFamily::Monospace)
        .size(size)
        .extra_letter_spacing(1.5)
}

/// A column title of a table.
pub fn column(text: &str) -> RichText {
    caps(text, 11.5).strong().color(MUTED)
}

/// Screen title with a rule below.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(caps(text, 18.0).strong());
    ui.add(egui::Separator::default().spacing(2.0));
    ui.add_space(4.0);
}

/// The window background, for panels that need an explicit frame.
pub fn backdrop_frame(margin: f32) -> egui::Frame {
    egui::Frame::new().fill(GROUND).inner_margin(margin)
}

pub fn clear_color() -> [f32; 4] {
    GROUND.to_normalized_gamma_f32()
}

/// A thin-bordered panel the content of a screen sits on.
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(18.0)
        .show(ui, add_contents)
}

/// A titled group inside the card.
pub fn section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let out = egui::Frame::new()
        .fill(Color32::from_rgb(0x0D, 0x0F, 0x12))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(caps(title, 12.0).strong().color(MUTED));
            add_contents(ui)
        })
        .inner;
    ui.add_space(4.0);
    out
}

/// The dark column the menu sits on.
pub fn sidebar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SIDEBAR)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(12.0)
}

/// The app name at the top of the menu.
pub fn brand(ui: &mut Ui) {
    ui.add_space(2.0);
    ui.label(caps("TelCo", 20.0).strong().color(Color32::WHITE));
    ui.add_space(4.0);
}

/// Small caption above a group of menu entries.
pub fn nav_title(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(caps(text, 11.0).strong().color(MUTED));
}

/// A hint on a quiet panel with a blue marker.
pub fn info(ui: &mut Ui, text: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(0x0F, 0x14, 0x1C))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0x22, 0x31, 0x4A)))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                square(ui, BLUE);
                ui.label(RichText::new(text).color(Color32::from_rgb(0xB4, 0xBE, 0xCE)));
            });
        });
    ui.add_space(6.0);
}

/// A small rounded square in a status colour, like the markers in a control room.
pub fn square(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), color);
}

/// A small tag such as `UP` or `AKTIV`, outlined in its colour.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_uppercase(), FontId::monospace(11.5), color);
    let size = galley.size() + vec2(14.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), color.gamma_multiply(0.14));
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, color.gamma_multiply(0.5)),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// The strip at the bottom: a pill with a status square and the active router in monospace.
pub fn display(ui: &mut Ui, status: Color32, text: &str) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER_HOT))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                square(ui, status);
                ui.label(RichText::new(text).monospace().color(TEXT));
            });
        });
}
