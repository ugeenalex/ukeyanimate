//! Общие элементы панелей: секции, строки свойств, числовые поля.

use egui::{Response, RichText, Sense, Stroke, Ui};

use crate::icons;
use crate::theme;

/// Сворачиваемая секция: шеврон, заголовок и линия до края.
pub fn section<R>(ui: &mut Ui, id: &str, title: &str, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    section_tools(ui, id, title, |_| {}, add)
}

/// Секция с кнопками в заголовке (справа).
pub fn section_tools<R>(ui: &mut Ui, id: &str, title: &str, tools: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let id = ui.make_persistent_id(id);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let open = state.is_open();

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
    if resp.clicked() {
        state.toggle(ui);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // кнопки справа — добавляются после заголовка и перехватывают свои клики
    let mut tools_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
    tools(&mut tools_ui);
    let tools_left = if tools_ui.min_rect().width() > 1.0 { tools_ui.min_rect().left() - 8.0 } else { rect.right() - 4.0 };

    let painter = ui.painter_at(rect);
    let src = if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
    let icon_rect = egui::Rect::from_center_size(rect.left_center() + egui::vec2(10.0, 0.0), egui::vec2(14.0, 14.0));
    egui::Image::new(src).tint(theme::p().text_weak).paint_at(ui, icon_rect);
    let galley = painter.layout_no_wrap(title.to_owned(), theme::title(), theme::p().text);
    let text_pos = rect.left_center() + egui::vec2(24.0, -galley.size().y * 0.5);
    let text_w = galley.size().x;
    painter.galley(text_pos, galley, theme::p().text);
    let line_x = text_pos.x + text_w + 10.0;
    if line_x < tools_left {
        painter.line_segment([egui::pos2(line_x, rect.center().y), egui::pos2(tools_left, rect.center().y)], Stroke::new(1.0, theme::p().separator));
    }
    state.store(ui.ctx());

    if open {
        let r = ui.scope(|ui| {
            ui.add_space(2.0);
            add(ui)
        });
        ui.add_space(8.0);
        Some(r.inner)
    } else {
        None
    }
}

/// Строка «подпись — содержимое» с фиксированной колонкой подписей.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW_H);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(theme::LABEL_W, theme::ROW_H), Sense::hover());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, label, crate::theme::body(), theme::p().text_weak);
        add(ui)
    })
    .inner
}

/// Ползунок процентов для доли (`v` = 0.5 показывается как 50 %); `range` — в процентах.
pub fn percent_slider(ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, width: f32) -> Response {
    let mut p = *v * 100.0;
    ui.spacing_mut().slider_width = width;
    let r = ui.add(egui::Slider::new(&mut p, range).suffix(" %").fixed_decimals(0));
    if r.changed() {
        *v = p / 100.0;
    }
    r
}

/// Ползунок в пикселях: шкала `0..=hi`, но вписать можно и больше; меньше нуля не бывает.
pub fn px_slider(ui: &mut Ui, v: &mut f32, hi: f32, decimals: usize, width: f32) -> Response {
    ui.spacing_mut().slider_width = width;
    let r = ui.add(egui::Slider::new(v, 0.0..=hi).suffix(" px").fixed_decimals(decimals).clamping(egui::SliderClamping::Never));
    if r.changed() {
        *v = v.max(0.0);
    }
    r
}

/// Подпись над содержимым (для широких строк, как «Pivot» в Animate).
pub fn caption(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).color(theme::p().text_weak));
}

fn field_w_id() -> egui::Id {
    egui::Id::unique("ukey-field-width")
}

/// Ширина числовых полей под текущую ширину панели (две колонки + кнопка),
/// чтобы содержимое не распирало панель.
pub fn fit_fields(ui: &Ui) {
    let w = ((ui.available_width() - theme::LABEL_W - 44.0) / 2.0).clamp(56.0, 92.0);
    ui.ctx().data_mut(|d| d.insert_temp(field_w_id(), w));
}

pub fn field_w(ui: &Ui) -> f32 {
    ui.ctx().data(|d| d.get_temp(field_w_id())).unwrap_or(92.0)
}

/// Числовое поле в тёмной рамке: «X 165.2».
pub fn num(ui: &mut Ui, value: &mut f32, prefix: &str, suffix: &str, speed: f64, decimals: usize) -> Response {
    let w = field_w(ui);
    num_w(ui, value, prefix, suffix, speed, decimals, w)
}

pub fn num_w(ui: &mut Ui, value: &mut f32, prefix: &str, suffix: &str, speed: f64, decimals: usize, width: f32) -> Response {
    ui.scope(|ui| {
        field_style(ui);
        let dv = egui::DragValue::new(value)
            .speed(speed)
            .fixed_decimals(decimals)
            .prefix(if prefix.is_empty() { String::new() } else { format!("{prefix} ") })
            .suffix(suffix);
        ui.add_sized([width, theme::ROW_H - 2.0], dv)
    })
    .inner
}

/// Целочисленное поле в том же стиле.
pub fn int<T: egui::emath::Numeric>(ui: &mut Ui, value: &mut T, prefix: &str, suffix: &str, range: std::ops::RangeInclusive<T>, width: f32) -> Response {
    ui.scope(|ui| {
        field_style(ui);
        let dv = egui::DragValue::new(value).range(range).prefix(if prefix.is_empty() { String::new() } else { format!("{prefix} ") }).suffix(suffix);
        ui.add_sized([width, theme::ROW_H - 2.0], dv)
    })
    .inner
}

/// Текстовое поле во всю ширину.
pub fn text(ui: &mut Ui, value: &mut String, hint: &str) -> Response {
    let w = ui.available_width();
    ui.add_sized([w, theme::ROW_H - 2.0], egui::TextEdit::singleline(value).hint_text(hint).margin(egui::vec2(8.0, 5.0)).align(egui::Align2::LEFT_CENTER))
}

/// Поля как в референсе: тёмный фон, моноширинный текст, без обводки.
fn field_style(ui: &mut Ui) {
    ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
    let w = &mut ui.style_mut().visuals.widgets;
    for wv in [&mut w.inactive, &mut w.hovered, &mut w.active] {
        wv.bg_fill = theme::p().field;
        wv.weak_bg_fill = theme::p().field;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, theme::p().button_stroke);
}

/// Квадратная кнопка-иконка без рамки (для строк слоёв и полей).
pub fn icon_toggle(ui: &mut Ui, src: egui::ImageSource<'static>, on: bool, hint: &str) -> Response {
    let tint = if on { theme::p().text } else { theme::p().text_weak.gamma_multiply(if theme::is_light() { 0.45 } else { 0.6 }) };
    let img = egui::Image::new(src).fit_to_exact_size(egui::vec2(16.0, 16.0)).tint(tint);
    ui.add(egui::Button::image(img).frame(false).min_size(egui::vec2(24.0, 24.0))).on_hover_text(hint)
}

/// Заголовок панели: тёмная полоса во всю ширину с синим акцентом слева.
pub fn panel_header(ui: &mut Ui, title: &str) {
    let full = ui.max_rect();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::hover());
    // полоса выходит за внутренние отступы панели
    let bar = egui::Rect::from_min_max(egui::pos2(full.left() - 10.0, rect.top()), egui::pos2(full.right() + 10.0, rect.bottom()));
    let p = ui.painter();
    p.rect_filled(bar, 0.0, theme::p().header);
    p.rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(3.0, bar.height())), 0.0, theme::p().accent);
    p.text(egui::pos2(rect.left() + 2.0, rect.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::title(), theme::p().text);
    ui.add_space(4.0);
}
