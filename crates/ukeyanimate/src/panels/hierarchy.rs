use ukey_core::PartId;

use crate::document::Document;
use crate::icons;

/// Действия, требующие файловых диалогов, выполняет App.
pub enum HierarchyAction {
    ImportSprites,
}

pub fn ui(ui: &mut egui::Ui, doc: &mut Document) -> Option<HierarchyAction> {
    let mut action = None;

    if icons::button_text(ui, icons::SETTINGS, "Проект и холст").on_hover_text("Размер области экспорта, fps (Esc)").clicked() {
        doc.select_only(None);
    }
    ui.add_space(6.0);
    ui.heading("Состояния");
    states(ui, doc);
    ui.add_space(8.0);
    ui.separator();

    ui.heading("Слои");
    ui.horizontal_wrapped(|ui| {
        if icons::button_text(ui, icons::IMAGE, "Спрайты…").on_hover_text("Импорт PNG как дочерних частей выбранной").clicked() {
            action = Some(HierarchyAction::ImportSprites);
        }
        if icons::button_text(ui, icons::FOLDER, "Группа").on_hover_text("Пустой узел для группировки").clicked() {
            doc.add_group();
        }
        if icons::enabled_button(ui, doc.selected.is_some(), icons::TRASH, "Удалить с потомками (Del)").clicked() {
            doc.delete_selected();
        }
    });
    ui.label(egui::RichText::new("Перетащите слой на другой, чтобы привязать. Shift — диапазон, Ctrl — добавить").small().weak());
    ui.add_space(4.0);

    let rows = doc.project.rig.walk_tree();
    let mut drop: Option<(PartId, Option<PartId>)> = None;
    let mut reorder: Option<(PartId, i32)> = None;
    let mut toggle_vis: Option<(PartId, bool)> = None;

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        for (id, depth) in rows {
            let part = &doc.project.rig.parts[id];
            let name = part.name.clone();
            let is_group = part.sprite.is_none();
            let visible = doc.project.rig.visible_of(id, doc.current_state());
            let selected = doc.is_selected(id);
            let primary = doc.selected == Some(id);

            let row = ui.horizontal(|ui| {
                let eye = if visible { icons::EYE } else { icons::EYE_OFF };
                let img = icons::image(eye, ui).tint(if visible { ui.visuals().text_color() } else { ui.visuals().weak_text_color() });
                if ui.add(egui::Button::image(img).frame(false)).on_hover_text("Видимость").clicked() {
                    toggle_vis = Some((id, !visible));
                }
                ui.add_space(depth as f32 * 14.0);
                let name_for_drag = name.clone();
                let text = egui::RichText::new(name);
                let text = if is_group { text.italics() } else { text };
                let text = if visible { text } else { text.weak() };
                let text = if primary { text.strong() } else { text };
                // своя обвязка вместо dnd_drag_source: тот кладёт поверх метки виджет-драг и съедает клики
                let r = ui.selectable_label(selected, text.clone()).interact(egui::Sense::drag());
                if r.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), id);
                }
                if r.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(p) = ui.ctx().pointer_interact_pos() {
                        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("layer-dnd"));
                        let n = if doc.is_selected(id) { doc.selected_roots().len() } else { 1 };
                        let label = if n > 1 { format!("{n} слоёв") } else { name_for_drag.clone() };
                        ui.ctx().layer_painter(layer).text(
                            p + egui::vec2(12.0, 4.0),
                            egui::Align2::LEFT_TOP,
                            label,
                            egui::FontId::proportional(13.0),
                            ui.visuals().strong_text_color(),
                        );
                    }
                }
                if r.clicked() {
                    let m = ui.input(|i| i.modifiers);
                    doc.select_click(id, m.shift, m.command);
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
        // перетаскивание выделенного слоя переносит всё выделение
        let ids = if doc.is_selected(id) { doc.selected_roots() } else { vec![id] };
        doc.reparent_many(&ids, parent);
    }
    if let Some((id, vis)) = toggle_vis {
        doc.set_visible(id, vis);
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
        doc.key_selection.clear();
    }
    let names: Vec<String> = doc.project.rig.states.iter().map(|s| s.name.clone()).collect();
    for (i, name) in names.iter().enumerate() {
        if ui.selectable_label(doc.state == Some(i), format!("   {name}")).clicked() {
            doc.state = Some(i);
            doc.clamp_frame();
            doc.key_selection.clear();
        }
    }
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
