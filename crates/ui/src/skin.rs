//! The look of the app: a light, dense Windows tool in the manner of IP scanners. Grey ground, white
//! tables, square-cornered buttons, a menu bar and a status bar. One skin only; text keeps a high
//! contrast and every control shows a visible focus ring.

use egui::{
    Color32, CornerRadius, FontId, Response, RichText, Role, Sense, Stroke, StrokeKind, TextStyle, Ui, Widget,
    WidgetInfo, vec2,
};

const GROUND: Color32 = Color32::from_rgb(0xF0, 0xF0, 0xF0);
const SIDEBAR: Color32 = Color32::from_rgb(0xF7, 0xF7, 0xF7);
const PANEL: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const SURFACE: Color32 = Color32::from_rgb(0xE6, 0xE6, 0xE6);
const SURFACE_HOT: Color32 = Color32::from_rgb(0xE5, 0xF1, 0xFB);
const FIELD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const BORDER: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD4);
const BORDER_HOT: Color32 = Color32::from_rgb(0xA0, 0xA0, 0xA0);
const TEXT: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1B);
const MUTED: Color32 = Color32::from_rgb(0x5A, 0x5F, 0x66);
const DISABLED: Color32 = Color32::from_rgb(0x9A, 0x9A, 0x9A);
const BLUE: Color32 = Color32::from_rgb(0x00, 0x78, 0xD7);
const SELECTION: Color32 = Color32::from_rgb(0xCC, 0xE4, 0xF7);
const ERROR: Color32 = Color32::from_rgb(0xC6, 0x28, 0x28);

pub const GREEN: Color32 = Color32::from_rgb(0x1E, 0x8E, 0x3E);
pub const AMBER: Color32 = Color32::from_rgb(0xB2, 0x6A, 0x00);
pub const RED: Color32 = ERROR;

const RADIUS: u8 = 3;

/// Installs the skin. The app has no other theme, so the light scheme is locked.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.5));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(18.0));
        // Tooltips show at once, also while the pointer still moves.
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 4.0);
        style.spacing.interact_size.y = 28.0;

        let v = &mut style.visuals;
        v.dark_mode = false;
        v.override_text_color = Some(TEXT);
        v.panel_fill = GROUND;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, BORDER_HOT);
        v.window_corner_radius = CornerRadius::same(4);
        v.window_shadow = egui::Shadow {
            offset: [0, 3],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(60),
        };
        v.popup_shadow = v.window_shadow;
        v.extreme_bg_color = FIELD; // text fields
        v.faint_bg_color = Color32::from_rgb(0xF5, 0xF8, 0xFC);
        v.error_fg_color = ERROR;
        v.hyperlink_color = BLUE;
        v.selection.bg_fill = SELECTION;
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
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.active.bg_fill = SELECTION;
        v.widgets.active.weak_bg_fill = SELECTION;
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
            (Color32::from_rgb(0xF2, 0xF2, 0xF2), BORDER, DISABLED)
        } else if self.nav {
            match (self.selected, down, hot) {
                (true, _, _) => (SELECTION, Color32::TRANSPARENT, Color32::BLACK),
                (_, true, _) => (Color32::from_rgb(0xB8, 0xD8, 0xF0), Color32::TRANSPARENT, TEXT),
                (_, _, true) => (SURFACE_HOT, Color32::TRANSPARENT, TEXT),
                _ => (Color32::TRANSPARENT, Color32::TRANSPARENT, TEXT),
            }
        } else if self.danger {
            match (down, hot) {
                (true, _) => (Color32::from_rgb(0xF3, 0xC6, 0xC6), RED, RED),
                (_, true) => (Color32::from_rgb(0xFB, 0xE3, 0xE3), RED, RED),
                _ => (
                    Color32::from_rgb(0xFD, 0xF0, 0xF0),
                    Color32::from_rgb(0xD0, 0x6A, 0x6A),
                    RED,
                ),
            }
        } else if self.primary {
            match (down, hot) {
                (true, _) => (
                    Color32::from_rgb(0x00, 0x4F, 0x8F),
                    Color32::from_rgb(0x00, 0x4F, 0x8F),
                    Color32::WHITE,
                ),
                (_, true) => (
                    Color32::from_rgb(0x10, 0x6E, 0xBE),
                    Color32::from_rgb(0x10, 0x6E, 0xBE),
                    Color32::WHITE,
                ),
                _ => (BLUE, Color32::from_rgb(0x00, 0x66, 0xB8), Color32::WHITE),
            }
        } else if self.selected {
            (SELECTION, BLUE, Color32::BLACK)
        } else {
            match (down, hot) {
                (true, _) => (
                    Color32::from_rgb(0xCC, 0xE4, 0xF7),
                    Color32::from_rgb(0x00, 0x54, 0x99),
                    TEXT,
                ),
                (_, true) => (SURFACE_HOT, BLUE, TEXT),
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
            painter.rect_filled(bar, CornerRadius::same(1), BLUE);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(RADIUS + 1),
                Stroke::new(2.0, Color32::from_rgb(0xE0, 0x7B, 0x00)),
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

/// Small capitals for titles: plain text, bold where it matters.
fn caps(text: &str, size: f32) -> RichText {
    RichText::new(text).size(size)
}

/// A column title of a table.
pub fn column(text: &str) -> RichText {
    caps(text, 13.0).strong().color(Color32::from_rgb(0x33, 0x33, 0x33))
}

/// Screen title with a rule below.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(caps(text, 19.0).strong().color(Color32::from_rgb(0x00, 0x3E, 0x7E)));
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
        .stroke(Stroke::new(1.0, BORDER_HOT))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(14.0)
        .show(ui, add_contents)
}

/// A titled group inside the card.
pub fn section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let out = egui::Frame::new()
        .fill(Color32::from_rgb(0xFA, 0xFA, 0xFA))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(caps(title, 13.5).strong().color(Color32::from_rgb(0x00, 0x3E, 0x7E)));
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
        .inner_margin(8.0)
}

/// The app name at the top of the menu.
pub fn brand(ui: &mut Ui) {
    ui.add_space(2.0);
    ui.label(caps("TelCo", 20.0).strong().color(Color32::from_rgb(0x00, 0x3E, 0x7E)));
    ui.add_space(4.0);
}

/// Small caption above a group of menu entries.
pub fn nav_title(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(caps(text, 12.0).strong().color(MUTED));
}

/// A quiet blue panel for hints and quick choices.
pub fn info_box<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let out = egui::Frame::new()
        .fill(Color32::from_rgb(0xEA, 0xF3, 0xFC))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0xA9, 0xCE, 0xEE)))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner;
    ui.add_space(6.0);
    out
}

/// A hint in the blue panel with a marker.
pub fn info(ui: &mut Ui, text: &str) {
    info_box(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            square(ui, BLUE);
            ui.label(RichText::new(text).color(Color32::from_rgb(0x1F, 0x3A, 0x5A)));
        });
    });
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
        .layout_no_wrap(text.to_uppercase(), FontId::proportional(12.0), color);
    let size = galley.size() + vec2(14.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), color.gamma_multiply(0.12));
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, color.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// The status bar at the bottom: a status square and the active router.
pub fn display(ui: &mut Ui, status: Color32, text: &str) {
    ui.horizontal(|ui| {
        square(ui, status);
        ui.label(RichText::new(text).color(TEXT));
    });
}

/// The strip of the menu bar at the top.
pub fn menubar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(egui::Margin::symmetric(6, 2))
}

/// The status bar at the bottom.
pub fn statusbar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER_HOT))
        .inner_margin(egui::Margin::symmetric(10, 4))
}

/// A small blue circle with an "i" inside the right end of a text field (`field` is its rectangle).
/// Hover it for the help; the response is for `on_hover_ui`.
pub fn info_dot(ui: &mut Ui, field: egui::Rect) -> Response {
    let radius = 8.0;
    let center = egui::pos2(field.right() - radius - 8.0, field.center().y);
    // The area that shows the help is bigger than the circle: the right end of the field, full height.
    let hit = egui::Rect::from_min_max(egui::pos2(field.right() - 44.0, field.top()), field.right_bottom());
    let response = ui.interact(hit, ui.next_auto_id().with("info-dot"), Sense::hover());
    let fill = if response.hovered() {
        Color32::from_rgb(0x10, 0x6E, 0xBE)
    } else {
        BLUE
    };
    let painter = ui.painter();
    painter.circle_filled(center, radius, fill);
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        "i",
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    response
}

/// The banner across the top of the window: a pale blue band with a line below it.
pub fn banner_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(0xEA, 0xF3, 0xFC))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0xA9, 0xCE, 0xEE)))
        .inner_margin(egui::Margin::symmetric(14, 10))
}

/// A small clipboard icon button, drawn by hand because the fonts have no clipboard glyph.
pub fn paste_icon(ui: &mut Ui, rect: egui::Rect) -> Response {
    let response = ui.interact(rect, ui.next_auto_id().with("paste-icon"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Einfügen"));
    let hot = response.hovered();
    let down = response.is_pointer_button_down_on();
    // Flat: a background only while the pointer is on it.
    let fill = match (down, hot) {
        (true, _) => SELECTION,
        (_, true) => SURFACE_HOT,
        _ => Color32::TRANSPARENT,
    };
    let ink = if hot {
        Color32::from_rgb(0x30, 0x30, 0x30)
    } else {
        Color32::from_rgb(0x55, 0x55, 0x55)
    };
    let accent = if hot { Color32::from_rgb(0x10, 0x6E, 0xBE) } else { BLUE };
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, fill);
    let c = rect.center();
    // the board: a white sheet with a dark outline
    let board = egui::Rect::from_center_size(egui::pos2(c.x, c.y + 1.5), egui::vec2(14.0, 16.0));
    painter.rect(board, 2.5, Color32::WHITE, Stroke::new(1.6, ink), StrokeKind::Inside);
    // the clip: a blue tab across the top edge, with a small hole
    let clip = egui::Rect::from_center_size(egui::pos2(c.x, board.top() + 0.5), egui::vec2(8.0, 4.5));
    painter.rect_filled(clip, 1.8, accent);
    painter.circle_filled(clip.center(), 1.0, Color32::WHITE);
    // three lines of text on the sheet
    for (i, half) in [(0, 3.5), (1, 3.5), (2, 2.0)] {
        let y = board.top() + 7.0 + i as f32 * 3.0;
        painter.line_segment(
            [egui::pos2(c.x - 3.5, y), egui::pos2(c.x - 3.5 + half * 2.0, y)],
            Stroke::new(1.2, ink),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
