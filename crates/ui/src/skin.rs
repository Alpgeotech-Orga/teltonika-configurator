//! The look of the app: restrained skeuomorphism. Raised buttons with a clear pressed state,
//! inset input fields, cards with a soft shadow and an LCD strip with a status lamp.
//! One light skin only; every control keeps strong contrast and a visible focus ring.

use egui::{
    Color32, CornerRadius, Response, Role, Sense, Shadow, Stroke, StrokeKind, TextStyle, Ui, Widget, WidgetInfo, vec2,
};

const BACKDROP: Color32 = Color32::from_rgb(0xD3, 0xD8, 0xDE);
const PLATE: Color32 = Color32::from_rgb(0xF3, 0xF5, 0xF7);
const INK: Color32 = Color32::from_rgb(0x1B, 0x1F, 0x24);
const EDGE: Color32 = Color32::from_rgb(0x82, 0x8A, 0x94);
const PLATE_EDGE: Color32 = Color32::from_rgb(0xAE, 0xB5, 0xBD);
const FIELD: Color32 = Color32::from_rgb(0xFD, 0xFE, 0xFE);
const ACCENT: Color32 = Color32::from_rgb(0x2D, 0x6C, 0xD0);
const ERROR: Color32 = Color32::from_rgb(0xB3, 0x26, 0x1E);

const LCD: Color32 = Color32::from_rgb(0x26, 0x2B, 0x30);
const LCD_TEXT: Color32 = Color32::from_rgb(0xE6, 0xEE, 0xF4);
pub const LAMP_GREEN: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x62);
pub const LAMP_AMBER: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x20);

const RADIUS: u8 = 6;

fn shadow(blur: u8, alpha: u8) -> Shadow {
    Shadow {
        offset: [0, 2],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(alpha),
    }
}

/// Installs the skin. The app has no other theme, so the light scheme is locked.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Button, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Heading, egui::FontId::proportional(22.0));
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;

        let v = &mut style.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = BACKDROP;
        v.window_fill = PLATE;
        v.window_stroke = Stroke::new(1.0, PLATE_EDGE);
        v.window_corner_radius = CornerRadius::same(8);
        v.window_shadow = shadow(18, 70);
        v.popup_shadow = shadow(12, 60);
        v.extreme_bg_color = FIELD; // text fields
        v.faint_bg_color = Color32::from_rgb(0xE8, 0xEB, 0xEF);
        v.error_fg_color = ERROR;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = Color32::from_rgb(0xA9, 0xCB, 0xF7);
        v.selection.stroke = Stroke::new(1.0, ACCENT);

        let r = CornerRadius::same(RADIUS);
        v.widgets.noninteractive.bg_fill = PLATE;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, PLATE_EDGE);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
        v.widgets.noninteractive.corner_radius = r;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.fg_stroke = Stroke::new(1.0, INK);
        }
        v.widgets.inactive.bg_fill = Color32::from_rgb(0xE9, 0xEC, 0xF0);
        v.widgets.inactive.weak_bg_fill = v.widgets.inactive.bg_fill;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, EDGE);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0xF4, 0xF7, 0xFB);
        v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
        v.widgets.hovered.bg_stroke = Stroke::new(1.5, ACCENT);
        v.widgets.active.bg_fill = Color32::from_rgb(0xCF, 0xD5, 0xDC);
        v.widgets.active.weak_bg_fill = v.widgets.active.bg_fill;
        v.widgets.active.bg_stroke = Stroke::new(1.5, ACCENT);
    });
}

/// A raised button. `primary` is the one main action of a screen, `selected` draws it pressed in
/// (menu entry, toggle), `wide` stretches it over the available width.
pub struct SkinButton {
    text: String,
    primary: bool,
    selected: bool,
    wide: bool,
}

pub fn button(text: impl Into<String>) -> SkinButton {
    SkinButton {
        text: text.into(),
        primary: false,
        selected: false,
        wide: false,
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

    pub fn wide(mut self) -> Self {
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

        let pressed = enabled && (response.is_pointer_button_down_on() || self.selected);
        let hot = enabled && response.hovered() && !pressed;
        // (upper half, lower half, border, text, text relief)
        let (upper, lower, edge, ink, relief) = if !enabled {
            (
                Color32::from_rgb(0xE4, 0xE7, 0xEB),
                Color32::from_rgb(0xDC, 0xE0, 0xE5),
                Color32::from_rgb(0xB9, 0xBF, 0xC6),
                Color32::from_rgb(0x7C, 0x84, 0x8D),
                Color32::TRANSPARENT,
            )
        } else if self.primary {
            let (u, l) = match (pressed, hot) {
                (true, _) => ((0x2A, 0x62, 0xBE), (0x34, 0x74, 0xD6)),
                (_, true) => ((0x72, 0xAE, 0xF8), (0x38, 0x78, 0xDC)),
                _ => ((0x62, 0xA2, 0xF4), (0x2D, 0x6C, 0xD0)),
            };
            (
                Color32::from_rgb(u.0, u.1, u.2),
                Color32::from_rgb(l.0, l.1, l.2),
                Color32::from_rgb(0x1B, 0x4A, 0x96),
                Color32::WHITE,
                Color32::from_black_alpha(110),
            )
        } else {
            let (u, l) = match (pressed, hot) {
                (true, _) => ((0xC3, 0xC9, 0xD0), (0xD2, 0xD7, 0xDD)),
                (_, true) => ((0xFF, 0xFF, 0xFF), (0xDF, 0xE4, 0xEA)),
                _ => ((0xFC, 0xFD, 0xFE), (0xD3, 0xD8, 0xDE)),
            };
            (
                Color32::from_rgb(u.0, u.1, u.2),
                Color32::from_rgb(l.0, l.1, l.2),
                EDGE,
                INK,
                Color32::from_white_alpha(220),
            )
        };

        let painter = ui.painter();
        let r = RADIUS;
        if enabled && !pressed {
            painter.rect_filled(
                rect.translate(vec2(0.0, 1.5)),
                CornerRadius::same(r),
                Color32::from_black_alpha(45),
            );
        }
        gradient(painter, rect, upper, lower, f32::from(r));
        if pressed {
            // Inset: a dark rim along the top edge.
            let y = rect.min.y + 1.5;
            painter.line_segment(
                [egui::pos2(rect.min.x + 4.0, y), egui::pos2(rect.max.x - 4.0, y)],
                Stroke::new(2.0, Color32::from_black_alpha(55)),
            );
        } else if enabled {
            let y = rect.min.y + 1.5;
            painter.line_segment(
                [egui::pos2(rect.min.x + 5.0, y), egui::pos2(rect.max.x - 5.0, y)],
                Stroke::new(1.0, Color32::from_white_alpha(170)),
            );
        }
        painter.rect_stroke(rect, CornerRadius::same(r), Stroke::new(1.0, edge), StrokeKind::Inside);
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(r + 2),
                Stroke::new(2.0, Color32::from_rgb(0xF2, 0x9B, 0x1D)),
                StrokeKind::Middle,
            );
        }

        let x = if self.wide {
            rect.min.x + pad.x
        } else {
            rect.center().x - galley.size().x / 2.0
        };
        let mut pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
        if pressed {
            pos.y += 1.0;
        }
        if relief != Color32::TRANSPARENT {
            painter.galley(pos + vec2(0.0, 1.0), galley.clone(), relief);
        }
        painter.galley(pos, galley, ink);
        response
    }
}

/// A vertical gradient in a rounded rectangle, drawn as 1 px strips whose ends are inset to follow the
/// corners.
fn gradient(painter: &egui::Painter, rect: egui::Rect, top: Color32, bottom: Color32, radius: f32) {
    let height = rect.height();
    let steps = height.round().max(1.0) as usize;
    let step = height / steps as f32;
    for i in 0..steps {
        let mid = (i as f32 + 0.5) * step;
        let inset = |d: f32| {
            if d < radius {
                radius - (radius * radius - (radius - d).powi(2)).sqrt()
            } else {
                0.0
            }
        };
        let inset = inset(mid).max(inset(height - mid));
        let y = rect.min.y + i as f32 * step;
        let strip = egui::Rect::from_min_max(
            egui::pos2(rect.min.x + inset, y),
            egui::pos2(rect.max.x - inset, y + step + 0.5),
        );
        let t = mid / height;
        painter.rect_filled(strip, CornerRadius::ZERO, top.lerp_to_gamma(bottom, t));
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

/// The window background, for panels that need an explicit frame.
pub fn backdrop_frame(margin: f32) -> egui::Frame {
    egui::Frame::new().fill(BACKDROP).inner_margin(margin)
}

pub fn clear_color() -> [f32; 4] {
    BACKDROP.to_normalized_gamma_f32()
}

/// A raised plate the content of a screen sits on.
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(PLATE)
        .stroke(Stroke::new(1.0, PLATE_EDGE))
        .corner_radius(CornerRadius::same(8))
        .shadow(shadow(10, 45))
        .inner_margin(16.0)
        .show(ui, add_contents)
}

/// A hint on a light blue plate with a dark text (readable, not shouting).
pub fn info(ui: &mut Ui, text: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgb(0xE3, 0xEE, 0xFC))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0x8F, 0xB2, 0xE6)))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(text);
        });
    ui.add_space(6.0);
}

/// A status lamp: a coloured jewel with a highlight.
pub fn lamp(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_filled(c, 8.0, Color32::from_rgb(0x12, 0x15, 0x18));
    p.circle_filled(c, 6.0, color);
    p.circle_filled(c - vec2(1.8, 2.0), 2.2, Color32::from_white_alpha(160));
}

/// The strip at the bottom: dark display, lamp and light text.
pub fn display(ui: &mut Ui, lamp_color: Color32, text: &str) {
    egui::Frame::new()
        .fill(LCD)
        .stroke(Stroke::new(1.0, Color32::from_rgb(0x0E, 0x11, 0x14)))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                lamp(ui, lamp_color);
                ui.label(egui::RichText::new(text).strong().color(LCD_TEXT));
            });
        });
}
