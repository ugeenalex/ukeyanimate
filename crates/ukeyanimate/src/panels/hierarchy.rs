use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};
use ukey_core::PartId;

use super::layer_row::{self, RowAction, RowOptions};
use crate::document::Document;
use crate::icons;
use crate::theme;
use crate::widgets;

/// Действия, требующие файловых диалогов, выполняет App.
pub enum HierarchyAction {
    ImportSprites,
}

pub fn ui(ui: &mut Ui, doc: &mut Document) -> Option<HierarchyAction> {
    let mut action = None;

    // кнопки в заголовках собираются в флаги и выполняются после отрисовки секций
    let (mut add_state, mut dup_state, mut del_state) = (false, false, false);
    let has_state = doc.state.is_some();
    widgets::section_tools(
        ui,
        "sec-states",
        "Состояния",
        |ui| {
            del_state = icons::enabled_button(ui, has_state, icons::TRASH, "Удалить состояние").clicked();
            dup_state = icons::enabled_button(ui, has_state, icons::DUPLICATE, "Дублировать состояние").clicked();
            add_state = icons::button(ui, icons::PLUS, "Новое состояние").clicked();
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

    let (mut del, mut group, mut import) = (false, false, false);
    let has_sel = !doc.selection.is_empty();
    let mut acts: Vec<RowAction> = Vec::new();
    widgets::section_tools(
        ui,
        "sec-hierarchy",
        "Иерархия",
        |ui| {
            del = icons::enabled_button(ui, has_sel, icons::TRASH, "Удалить с потомками (Del)").clicked();
            group = icons::button(ui, icons::FOLDER, "Новая группа").clicked();
            import = icons::button(ui, icons::IMAGE, "Импорт PNG как дочерних частей выбранной").clicked();
        },
        |ui| hierarchy(ui, doc, &mut acts),
    );
    layer_row::apply(ui, doc, acts);
    if del {
        doc.delete_selected();
    }
    if group {
        doc.add_group();
    }
    if import {
        action = Some(HierarchyAction::ImportSprites);
    }
    action
}

fn hierarchy(ui: &mut Ui, doc: &Document, acts: &mut Vec<RowAction>) {
    let opts = RowOptions { indent: true, lock: false, reparent: true };
    let rows = doc.project.rig.walk_tree();
    layer_row::header(ui, doc, "Части", opts, acts);

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (id, depth) in &rows {
            layer_row::row(ui, doc, *id, *depth, theme::LAYER_H, opts, acts);
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        // свободная зона внизу — отвязать от родителя
        ui.add_space(4.0);
        let (_, zone) = ui.dnd_drop_zone::<PartId, ()>(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)), |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("перетащите сюда — в корень").color(theme::TEXT_WEAK));
        });
        if let Some(src) = zone {
            acts.push(RowAction::Drop(*src, None));
        }
        ui.label(egui::RichText::new("Shift — диапазон, Ctrl — добавить. Перетащите часть на другую, чтобы привязать").color(theme::TEXT_WEAK));
    });
}

fn states(ui: &mut Ui, doc: &mut Document) {
    ui.spacing_mut().item_spacing.y = 0.0;
    // когда выбраны части, активное состояние помечено только полоской — выделено что-то одно
    let focus = doc.selection.is_empty();
    let mut pick: Option<Option<usize>> = None;
    if state_row(ui, "Эталон", "база", doc.state.is_none(), focus, true, false).clicked() {
        pick = Some(None);
    }
    let mut menu: Option<(usize, StateMenu)> = None;
    for i in 0..doc.project.rig.states.len() {
        let st = &doc.project.rig.states[i];
        let (name, info, looped) = (st.name.clone(), format!("{} кадр.", st.length), st.looped);
        let r = state_row(ui, &name, &info, doc.state == Some(i), focus, false, looped);
        if r.clicked() {
            pick = Some(Some(i));
        }
        r.context_menu(|ui| {
            if icons::button_text(ui, icons::DUPLICATE, "Дублировать").clicked() {
                menu = Some((i, StateMenu::Duplicate));
                ui.close();
            }
            if icons::button_text(ui, icons::RESET, "Сбросить до эталона")
                .on_hover_text("Удалить все ключи и переопределения — состояние станет равно эталону")
                .clicked()
            {
                menu = Some((i, StateMenu::Reset));
                ui.close();
            }
            ui.separator();
            if icons::button_text(ui, icons::TRASH, "Удалить").clicked() {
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
        theme::SELECTION
    } else if resp.hovered() {
        Color32::from_rgb(42, 43, 48)
    } else {
        Color32::from_rgb(33, 34, 37)
    };
    p.rect_filled(rect, 0.0, bg);
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::BG));
    let stripe = if active { theme::ACCENT } else { theme::SEPARATOR };
    p.rect_filled(Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())), 0.0, stripe);

    let icon_rect = Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
    egui::Image::new(if base { icons::BASE } else { icons::STATE }).tint(theme::TEXT_WEAK).paint_at(ui, icon_rect);
    p.text(Pos2::new(rect.left() + 36.0, rect.center().y), egui::Align2::LEFT_CENTER, name, theme::body(), theme::TEXT);

    // справа: длина и признак цикла
    let mut x = rect.right() - 10.0;
    if looped {
        let r = Rect::from_center_size(Pos2::new(x - 8.0, rect.center().y), egui::vec2(14.0, 14.0));
        egui::Image::new(icons::LOOP).tint(theme::TEXT_WEAK).paint_at(ui, r);
        x -= 24.0;
    }
    p.text(Pos2::new(x, rect.center().y), egui::Align2::RIGHT_CENTER, info, theme::body(), theme::TEXT_WEAK);

    if base {
        resp.on_hover_text("Базовая поза и спрайты для всех состояний")
    } else {
        resp
    }
}
