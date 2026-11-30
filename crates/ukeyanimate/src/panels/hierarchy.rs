use ukey_core::PartId;

use crate::document::Document;

/// Действия, требующие файловых диалогов, выполняет App.
pub enum HierarchyAction {
    ImportSprites,
}

pub fn ui(ui: &mut egui::Ui, doc: &mut Document) -> Option<HierarchyAction> {
    let mut action = None;

    ui.heading("Состояния");
    states(ui, doc);
    ui.add_space(8.0);
    ui.separator();

    ui.heading("Слои");
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ Спрайты…").on_hover_text("Импорт PNG как дочерних частей выбранной").clicked() {
            action = Some(HierarchyAction::ImportSprites);
        }
        if ui.button("+ Группа").clicked() {
            doc.add_group();
        }
        if ui.add_enabled(doc.selected.is_some(), egui::Button::new("Удалить")).on_hover_text("Удалить с потомками (Del)").clicked() {
            doc.delete_selected();
        }
    });
    ui.label(egui::RichText::new("Перетащите слой на другой, чтобы привязать к нему").small().weak());
    ui.add_space(4.0);

    let rows = doc.project.rig.walk_tree();
    let mut drop: Option<(PartId, Option<PartId>)> = None;
    let mut reorder: Option<(PartId, i32)> = None;

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        for (id, depth) in rows {
            let part = &doc.project.rig.parts[id];
            let name = part.name.clone();
            let is_group = part.sprite.is_none();
            let visible = doc.project.rig.visible_of(id, doc.current_state());
            let selected = doc.selected == Some(id);

            let row = ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 14.0);
                let text = egui::RichText::new(name);
                let text = if is_group { text.italics() } else { text };
                let text = if visible { text } else { text.weak() };
                let r = ui.dnd_drag_source(egui::Id::unique(("part", id)), id, |ui| ui.selectable_label(selected, text)).response;
                if r.clicked() {
                    doc.selected = Some(id);
                }
                r.context_menu(|ui| {
                    if ui.button("Выше").clicked() {
                        reorder = Some((id, -1));
                        ui.close();
                    }
                    if ui.button("Ниже").clicked() {
                        reorder = Some((id, 1));
                        ui.close();
                    }
                    if ui.button("Сделать корневым").clicked() {
                        drop = Some((id, None));
                        ui.close();
                    }
                });
            });

            if let Some(src) = row.response.dnd_release_payload::<PartId>() {
                if *src != id {
                    drop = Some((*src, Some(id)));
                }
            }
            if row.response.dnd_hover_payload::<PartId>().is_some() {
                ui.painter().rect_stroke(row.response.rect, 2.0, egui::Stroke::new(1.5, ui.visuals().selection.stroke.color), egui::StrokeKind::Inside);
            }
        }

        // свободная зона внизу — отвязать от родителя
        let (_, zone) = ui.dnd_drop_zone::<PartId, ()>(egui::Frame::NONE, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), 28.0));
            ui.weak("[ перетащите сюда — в корень ]");
        });
        if let Some(src) = zone {
            drop = Some((*src, None));
        }
    });

    if let Some((id, parent)) = drop {
        doc.reparent(id, parent);
    }
    if let Some((id, delta)) = reorder {
        doc.checkpoint();
        doc.project.rig.move_sibling(id, delta);
    }
    action
}

fn states(ui: &mut egui::Ui, doc: &mut Document) {
    if ui.selectable_label(doc.state.is_none(), egui::RichText::new("Эталон").strong()).on_hover_text("Базовая поза и спрайты для всех состояний").clicked() {
        doc.state = None;
        doc.playing = false;
        doc.frame = 0;
    }
    let names: Vec<String> = doc.project.rig.states.iter().map(|s| s.name.clone()).collect();
    for (i, name) in names.iter().enumerate() {
        if ui.selectable_label(doc.state == Some(i), format!("   {name}")).clicked() {
            doc.state = Some(i);
            doc.clamp_frame();
        }
    }
    ui.horizontal(|ui| {
        if ui.button("+ Новое").clicked() {
            doc.add_state();
        }
        let has = doc.state.is_some();
        if ui.add_enabled(has, egui::Button::new("Копия")).on_hover_text("Дублировать состояние").clicked() {
            doc.duplicate_state();
        }
        if ui.add_enabled(has, egui::Button::new("Удалить")).on_hover_text("Удалить состояние").clicked() {
            doc.delete_state();
        }
    });
}
