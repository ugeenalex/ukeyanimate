use egui::{Color32, Rect, Sense, Ui};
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

    widgets::section(ui, "sec-states", "Состояния", |ui| states(ui, doc));

    // заголовок иерархии с кнопками
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(egui::RichText::new("Иерархия").size(14.5).color(theme::TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::enabled_button(ui, !doc.selection.is_empty(), icons::TRASH, "Удалить с потомками (Del)").clicked() {
                doc.delete_selected();
            }
            if icons::button(ui, icons::FOLDER, "Новая группа").clicked() {
                doc.add_group();
            }
            if icons::button(ui, icons::IMAGE, "Импорт PNG как дочерних частей выбранной").clicked() {
                action = Some(HierarchyAction::ImportSprites);
            }
        });
    });

    let opts = RowOptions { indent: true, lock: false, reparent: true };
    let rows = doc.project.rig.walk_tree();
    let mut acts: Vec<RowAction> = Vec::new();
    layer_row::header(ui, doc, "Части", opts, &mut acts);

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (id, depth) in &rows {
            layer_row::row(ui, doc, *id, *depth, theme::LAYER_H, opts, &mut acts);
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        // свободная зона внизу — отвязать от родителя
        ui.add_space(4.0);
        let (_, zone) = ui.dnd_drop_zone::<PartId, ()>(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)), |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("перетащите сюда — в корень").small().color(theme::TEXT_WEAK));
        });
        if let Some(src) = zone {
            acts.push(RowAction::Drop(*src, None));
        }
        ui.label(egui::RichText::new("Shift — диапазон, Ctrl — добавить. Перетащите часть на другую, чтобы привязать").small().color(theme::TEXT_WEAK));
    });

    layer_row::apply(ui, doc, acts);
    action
}

fn states(ui: &mut Ui, doc: &mut Document) {
    ui.spacing_mut().item_spacing.y = 1.0;
    let mut pick: Option<Option<usize>> = None;
    if state_row(ui, "Эталон", doc.state.is_none(), true).clicked() {
        pick = Some(None);
    }
    for i in 0..doc.project.rig.states.len() {
        let name = doc.project.rig.states[i].name.clone();
        if state_row(ui, &name, doc.state == Some(i), false).clicked() {
            pick = Some(Some(i));
        }
    }
    if let Some(s) = pick {
        doc.state = s;
        doc.playing = false;
        doc.key_selection.clear();
        if s.is_none() {
            doc.frame = 0;
        }
    }
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal(|ui| {
        if icons::button_text(ui, icons::PLUS, "Состояние").clicked() {
            doc.add_state();
        }
        let has = doc.state.is_some();
        if icons::enabled_button(ui, has, icons::DUPLICATE, "Дублировать состояние").clicked() {
            doc.duplicate_state();
        }
        if icons::enabled_button(ui, has, icons::TRASH, "Удалить состояние").clicked() {
            doc.delete_state();
        }
    });
}

fn state_row(ui: &mut Ui, name: &str, selected: bool, base: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    let bg = if selected {
        theme::SELECTION
    } else if resp.hovered() {
        Color32::from_rgb(42, 43, 48)
    } else {
        Color32::from_rgb(33, 34, 37)
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, bg);
    if selected {
        p.rect_filled(Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())), 0.0, theme::ACCENT);
    }
    let font = egui::FontId::proportional(13.5);
    let g = p.text(rect.left_center() + egui::vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, name, font, theme::TEXT);
    if base {
        p.text(g.right_center() + egui::vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, "база", egui::FontId::proportional(11.5), theme::TEXT_WEAK);
    }
    if base {
        resp.on_hover_text("Базовая поза и спрайты для всех состояний")
    } else {
        resp
    }
}
