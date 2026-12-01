//! Темы в духе Animate: плотные панели, контрастные поля ввода, синее выделение. Тёмная и светлая.

use egui::{Color32, CornerRadius, Margin, Stroke, Style, Theme, Visuals};

use std::sync::atomic::{AtomicBool, Ordering};

/// Все цвета интерфейса. Две палитры — тёмная и светлая — переключаются в настройках.
pub struct Palette {
    /// Фон окна между панелями.
    pub bg: Color32,
    /// Фон панелей и окон.
    pub panel: Color32,
    /// Полоса заголовка панели.
    pub header: Color32,
    /// Поля ввода.
    pub field: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    /// Обводка кнопки под курсором.
    pub button_stroke: Color32,
    pub text: Color32,
    /// Подписи, подсказки, неактивный текст.
    pub text_weak: Color32,
    /// Фон выделенной строки.
    pub selection: Color32,
    /// Акцент: активные элементы, полоса заголовка, фокус.
    pub accent: Color32,
    pub separator: Color32,
    /// Чередующийся фон (полосы в списках).
    pub faint: Color32,
    /// Строка списка: обычная и под курсором.
    pub row: Color32,
    pub row_hover: Color32,
    /// Вьюпорт: фон, холст (активный/выключенный), его рамка, подписи.
    pub viewport: Color32,
    pub canvas: Color32,
    pub canvas_off: Color32,
    pub canvas_stroke: Color32,
    pub canvas_stroke_off: Color32,
    pub viewport_text: Color32,
    /// Ручки рамки трансформации (заливка) и цвет рамки/центра вращения.
    pub handle_fill: Color32,
    pub gizmo: Color32,
    /// Линейки вьюпорта.
    pub ruler_bg: Color32,
    pub ruler_fg: Color32,
    /// Таймлайн: сетка кадров.
    pub grid_bg: Color32,
    pub grid_band: Color32,
    pub grid_line: Color32,
    pub tick: Color32,
    /// Промежуток между ключами, ячейка ключа, точка ключа, полоска «держится».
    pub tween: Color32,
    pub key_cell: Color32,
    pub key_dot: Color32,
    pub hold_bar: Color32,
    /// Полоса прокрутки таймлайна.
    pub scroll_track: Color32,
    pub scroll_thumb: Color32,
    pub scroll_thumb_hot: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(30, 31, 34),
    panel: Color32::from_rgb(36, 37, 40),
    header: Color32::from_rgb(44, 45, 49),
    field: Color32::from_rgb(20, 21, 23),
    button: Color32::from_rgb(52, 53, 58),
    button_hover: Color32::from_rgb(64, 66, 72),
    button_stroke: Color32::from_rgb(80, 82, 90),
    text: Color32::from_rgb(226, 227, 230),
    text_weak: Color32::from_rgb(150, 152, 158),
    selection: Color32::from_rgb(36, 56, 104),
    accent: Color32::from_rgb(74, 125, 255),
    separator: Color32::from_rgb(56, 57, 62),
    faint: Color32::from_rgb(40, 41, 45),
    row: Color32::from_rgb(33, 34, 37),
    row_hover: Color32::from_rgb(42, 43, 48),
    viewport: Color32::from_gray(30),
    canvas: Color32::from_gray(46),
    canvas_off: Color32::from_gray(36),
    canvas_stroke: Color32::from_gray(110),
    canvas_stroke_off: Color32::from_gray(70),
    viewport_text: Color32::from_gray(140),
    handle_fill: Color32::from_gray(25),
    gizmo: Color32::from_rgb(255, 200, 60),
    ruler_bg: Color32::from_gray(24),
    ruler_fg: Color32::from_gray(140),
    grid_bg: Color32::from_rgb(29, 30, 33),
    grid_band: Color32::from_rgb(35, 36, 40),
    grid_line: Color32::from_rgb(24, 25, 27),
    tick: Color32::from_gray(90),
    tween: Color32::from_rgb(38, 120, 108),
    key_cell: Color32::from_rgb(120, 122, 128),
    key_dot: Color32::from_gray(15),
    hold_bar: Color32::from_gray(110),
    scroll_track: Color32::from_gray(58),
    scroll_thumb: Color32::from_gray(80),
    scroll_thumb_hot: Color32::from_gray(110),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(214, 216, 220),
    panel: Color32::from_rgb(236, 237, 240),
    header: Color32::from_rgb(224, 226, 230),
    field: Color32::from_rgb(255, 255, 255),
    button: Color32::from_rgb(212, 215, 221),
    button_hover: Color32::from_rgb(206, 209, 216),
    button_stroke: Color32::from_rgb(160, 164, 172),
    text: Color32::from_rgb(30, 31, 34),
    text_weak: Color32::from_rgb(100, 103, 110),
    selection: Color32::from_rgb(200, 216, 255),
    accent: Color32::from_rgb(40, 100, 235),
    separator: Color32::from_rgb(204, 206, 212),
    faint: Color32::from_rgb(228, 230, 234),
    row: Color32::from_rgb(244, 245, 247),
    row_hover: Color32::from_rgb(226, 229, 235),
    viewport: Color32::from_gray(196),
    canvas: Color32::from_gray(238),
    canvas_off: Color32::from_gray(214),
    canvas_stroke: Color32::from_gray(120),
    canvas_stroke_off: Color32::from_gray(165),
    viewport_text: Color32::from_gray(80),
    handle_fill: Color32::from_gray(250),
    gizmo: Color32::from_rgb(235, 140, 0),
    ruler_bg: Color32::from_gray(226),
    ruler_fg: Color32::from_gray(95),
    grid_bg: Color32::from_rgb(248, 249, 251),
    grid_band: Color32::from_rgb(236, 238, 242),
    grid_line: Color32::from_rgb(216, 218, 223),
    tick: Color32::from_gray(150),
    tween: Color32::from_rgb(150, 208, 198),
    key_cell: Color32::from_rgb(160, 163, 170),
    key_dot: Color32::from_gray(35),
    hold_bar: Color32::from_gray(120),
    scroll_track: Color32::from_gray(215),
    scroll_thumb: Color32::from_gray(175),
    scroll_thumb_hot: Color32::from_gray(140),
};

// Смысловые цвета — одинаковы в обеих темах.
/// Бегунок таймлайна.
pub const PLAYHEAD: Color32 = Color32::from_rgb(235, 72, 60);
/// Маркер конца анимации.
pub const END_MARKER: Color32 = Color32::from_rgb(90, 160, 255);
/// Скобки onion skin на линейке: до и после текущего кадра.
pub const ONION_BEFORE: Color32 = Color32::from_rgb(90, 140, 255);
pub const ONION_AFTER: Color32 = Color32::from_rgb(80, 210, 140);
/// Призраки onion skin во вьюпорте.
pub const GHOST_BEFORE: Color32 = Color32::from_rgb(255, 90, 90);
pub const GHOST_AFTER: Color32 = Color32::from_rgb(90, 255, 140);
/// Направляющие и маркеры градиента.
pub const GUIDE: Color32 = Color32::from_rgb(0, 200, 230);

/// Цвет ключа по его easing.
pub fn easing_color(e: ukey_core::Easing) -> Color32 {
    use ukey_core::Easing;
    match e {
        Easing::Linear => Color32::from_rgb(200, 200, 200),
        Easing::EaseIn => Color32::from_rgb(120, 180, 255),
        Easing::EaseOut => Color32::from_rgb(255, 170, 90),
        Easing::EaseInOut => Color32::from_rgb(250, 220, 90),
        Easing::Step => Color32::from_rgb(220, 110, 220),
    }
}

static LIGHT_ON: AtomicBool = AtomicBool::new(false);

/// Текущая палитра.
pub fn p() -> &'static Palette {
    if LIGHT_ON.load(Ordering::Relaxed) {
        &LIGHT
    } else {
        &DARK
    }
}

pub fn is_light() -> bool {
    LIGHT_ON.load(Ordering::Relaxed)
}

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

/// Включает тему; вызывать при старте и при смене в настройках.
pub fn apply(ctx: &egui::Context, light: bool) {
    LIGHT_ON.store(light, Ordering::Relaxed);
    let theme = if light { Theme::Light } else { Theme::Dark };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| configure(s, light));
}

fn configure(style: &mut Style, light: bool) {
    let c = if light { &LIGHT } else { &DARK };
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
    v.dark_mode = !light;
    v.panel_fill = c.panel;
    v.window_fill = c.panel;
    v.extreme_bg_color = c.field;
    v.text_edit_bg_color = Some(c.field);
    v.faint_bg_color = c.faint;
    v.code_bg_color = c.field;
    v.window_stroke = Stroke::new(1.0, c.separator);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    v.selection.bg_fill = c.selection;
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.hyperlink_color = c.accent;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = c.panel;
    w.noninteractive.weak_bg_fill = c.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, c.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, c.text_weak);
    w.noninteractive.corner_radius = r;

    for (wv, fill) in [(&mut w.inactive, c.button), (&mut w.hovered, c.button_hover), (&mut w.active, c.button_hover), (&mut w.open, c.button)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.corner_radius = r;
        wv.expansion = 0.0;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, c.text);
    }
    w.hovered.bg_stroke = Stroke::new(1.0, c.button_stroke);
    w.active.bg_stroke = Stroke::new(1.0, c.accent);
}
