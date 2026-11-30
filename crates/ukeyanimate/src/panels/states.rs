use egui::{Pos2, Rect, Sense, Stroke, Ui};

use crate::document::Document;
use crate::icons;
use crate::theme;
use crate::widgets;
use crate::i18n::tr;

/// Левая колонка: список состояний. Дерево частей живёт в слоях таймлайна.
pub fn ui(ui: &mut Ui, doc: &mut Document) {

    // кнопки в заголовках собираются в флаги и выполняются после отрисовки секций
    let (mut add_state, mut dup_state, mut del_state) = (false, false, false);
    let has_state = doc.state.is_some();
    widgets::section_tools(
        ui,
        "sec-states",
        tr("Состояния"),
        |ui| {
            del_state = icons::enabled_button(ui, has_state, icons::TRASH, tr("Удалить состояние")).clicked();
            dup_state = icons::enabled_button(ui, has_state, icons::DUPLICATE, tr("Дублировать состояние")).clicked();
            add_state = icons::button(ui, icons::PLUS, tr("Новое состояние")).clicked();
        },
        |ui| states(ui, doc),
    );
    if add_state {
        doc.add_state();
    }
    if dup_state {
        doc.duplicate_state();
    }
    if del_state {
        doc.delete_state();
    }

}

fn states(ui: &mut Ui, doc: &mut Document) {
    ui.spacing_mut().item_spacing.y = 0.0;
    // когда выбраны части, активное состояние помечено только полоской — выделено что-то одно
    let focus = doc.selection.is_empty();
    let mut pick: Option<Option<usize>> = None;
    if state_row(ui, tr("Эталон"), tr("база"), doc.state.is_none(), focus, true, false).clicked() {
        pick = Some(None);
    }
    let mut menu: Option<(usize, StateMenu)> = None;
    for i in 0..doc.project.rig.states.len() {
        let st = &doc.project.rig.states[i];
        let (name, info, looped) = (st.name.clone(), crate::i18n::tf("{} кадр.", &[&st.length]), st.looped);
        let r = state_row(ui, &name, &info, doc.state == Some(i), focus, false, looped);
        if r.clicked() {
            pick = Some(Some(i));
        }
        r.context_menu(|ui| {
            if icons::button_text(ui, icons::DUPLICATE, tr("Дублировать")).clicked() {
                menu = Some((i, StateMenu::Duplicate));
                ui.close();
            }
            if icons::button_text(ui, icons::RESET, tr("Сбросить до эталона"))
                .on_hover_text("Удалить все ключи и переопределения — состояние станет равно эталону")
                .clicked()
            {
                menu = Some((i, StateMenu::Reset));
                ui.close();
            }
            ui.separator();
            if icons::button_text(ui, icons::TRASH, tr("Удалить")).clicked() {
                menu = Some((i, StateMenu::Delete));
                ui.close();
            }
        });
    }
    if let Some((i, m)) = menu {
        doc.state = Some(i);
        match m {
            StateMenu::Duplicate => doc.duplicate_state(),
            StateMenu::Reset => doc.reset_state(i),
            StateMenu::Delete => doc.delete_state(),
        }
        doc.select_only(None);
        doc.key_selection.clear();
    }
    if let Some(s) = pick {
        // выбор состояния снимает выделение частей — в свойствах показывается одно
        doc.select_only(None);
        doc.state = s;
        doc.playing = false;
        doc.key_selection.clear();
        if s.is_none() {
            doc.frame = 0;
        }
    }
}

#[derive(Clone, Copy)]
enum StateMenu {
    Duplicate,
    Reset,
    Delete,
}

/// Строка состояния в стиле строк слоёв.
fn state_row(ui: &mut Ui, name: &str, info: &str, active: bool, focus: bool, base: bool, looped: bool) -> egui::Response {
    let selected = active && focus;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::LAYER_H), Sense::click());
    let p = ui.painter_at(rect);
    let bg = if selected {
        theme::p().selection
    } else if resp.hovered() {
        theme::p().row_hover
    } else {
        theme::p().row
    };
    p.rect_filled(rect, 0.0, bg);
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::p().bg));
    let stripe = if active { theme::p().accent } else { theme::p().separator };
    p.rect_filled(Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())), 0.0, stripe);

    let icon_rect = Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
    egui::Image::new(if base { icons::BASE } else { icons::STATE }).tint(theme::p().text_weak).paint_at(ui, icon_rect);
    p.text(Pos2::new(rect.left() + 36.0, rect.center().y), egui::Align2::LEFT_CENTER, name, theme::body(), theme::p().text);

    // справа: длина и признак цикла
    let mut x = rect.right() - 10.0;
    if looped {
        let r = Rect::from_center_size(Pos2::new(x - 8.0, rect.center().y), egui::vec2(14.0, 14.0));
        egui::Image::new(icons::LOOP).tint(theme::p().text_weak).paint_at(ui, r);
        x -= 24.0;
    }
    p.text(Pos2::new(x, rect.center().y), egui::Align2::RIGHT_CENTER, info, theme::body(), theme::p().text_weak);

    if base {
        resp.on_hover_text("Базовая поза и спрайты для всех состояний")
    } else {
        resp
    }
}
