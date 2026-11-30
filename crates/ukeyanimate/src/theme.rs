//! Тёмная тема в духе Animate: плотные панели, тёмные поля ввода, синее выделение.

use egui::{Color32, CornerRadius, Margin, Stroke, Style, Theme, Visuals};

pub const BG: Color32 = Color32::from_rgb(30, 31, 34);
pub const PANEL: Color32 = Color32::from_rgb(36, 37, 40);
pub const HEADER: Color32 = Color32::from_rgb(44, 45, 49);
pub const FIELD: Color32 = Color32::from_rgb(20, 21, 23);
pub const BUTTON: Color32 = Color32::from_rgb(52, 53, 58);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(64, 66, 72);
pub const TEXT: Color32 = Color32::from_rgb(226, 227, 230);
pub const TEXT_WEAK: Color32 = Color32::from_rgb(150, 152, 158);
pub const SELECTION: Color32 = Color32::from_rgb(36, 56, 104);
pub const ACCENT: Color32 = Color32::from_rgb(74, 125, 255);
pub const SEPARATOR: Color32 = Color32::from_rgb(56, 57, 62);

/// Два размера шрифта во всём интерфейсе: заголовки и основной текст.
pub const TITLE_SIZE: f32 = 15.0;
pub const BODY_SIZE: f32 = 13.5;

pub fn title() -> egui::FontId {
    egui::FontId::proportional(TITLE_SIZE)
}

pub fn body() -> egui::FontId {
    egui::FontId::proportional(BODY_SIZE)
}

pub fn mono() -> egui::FontId {
    egui::FontId::monospace(BODY_SIZE)
}

/// Высота строки свойства и поля ввода.
pub const ROW_H: f32 = 30.0;
/// Ширина колонки подписей в инспекторе.
pub const LABEL_W: f32 = 104.0;
/// Высота строки слоя.
pub const LAYER_H: f32 = 34.0;

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, configure);
}

fn configure(style: &mut Style) {
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(TITLE_SIZE, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(BODY_SIZE, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(BODY_SIZE, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(BODY_SIZE, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(BODY_SIZE, FontFamily::Monospace)),
    ]
    .into();
    let r = CornerRadius::same(4);
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(6.0, 6.0);
    s.button_padding = egui::vec2(10.0, 4.0);
    s.interact_size = egui::vec2(28.0, 26.0);
    s.window_margin = Margin::same(10);
    s.menu_margin = Margin::same(6);
    s.indent = 16.0;
    s.combo_width = 120.0;
    // полосы прокрутки всегда видны и не перекрывают содержимое
    s.scroll = egui::style::ScrollStyle::solid();

    let v: &mut Visuals = &mut style.visuals;
    v.dark_mode = true;
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = FIELD;
    v.text_edit_bg_color = Some(FIELD);
    v.faint_bg_color = Color32::from_rgb(40, 41, 45);
    v.code_bg_color = FIELD;
    v.window_stroke = Stroke::new(1.0, SEPARATOR);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    v.selection.bg_fill = SELECTION;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, SEPARATOR);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_WEAK);
    w.noninteractive.corner_radius = r;

    for (wv, fill) in [(&mut w.inactive, BUTTON), (&mut w.hovered, BUTTON_HOVER), (&mut w.active, BUTTON_HOVER), (&mut w.open, BUTTON)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.corner_radius = r;
        wv.expansion = 0.0;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, TEXT);
    }
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(80, 82, 90));
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
}
