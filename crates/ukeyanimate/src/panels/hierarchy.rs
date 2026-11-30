use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};
use ukey_core::PartId;

use crate::document::Document;
use crate::theme;
use crate::widgets::{self, icon_toggle};
use crate::icons;

/// Действия, требующие файловых диалогов, выполняет App.
pub enum HierarchyAction {
    ImportSprites,
}

/// Изменение, собранное за проход по строкам и применяемое после (без конфликтов заимствований).
enum RowAction {
    Click(PartId),
    Visible(PartId, bool),
    Lock(PartId, bool),
    Color(PartId, [u8; 3]),
    Drop(PartId, Option<PartId>),
    Reorder(PartId, i32),
}

pub fn ui(ui: &mut Ui, doc: &mut Document) -> Option<HierarchyAction> {
    let mut action = None;

    widgets::section(ui, "sec-states", "Состояния", |ui| states(ui, doc));

    // заголовок слоёв с кнопками — как в Animate
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(egui::RichText::new("Слои").size(14.5).color(theme::TEXT));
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

    let rows = doc.project.rig.walk_tree();
    let mut acts: Vec<RowAction> = Vec::new();

    // шапка колонок: глаз / замок применяются ко всем слоям
    header_row(ui, doc, &mut acts);

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (id, depth) in &rows {
            layer_row(ui, doc, *id, *depth, &mut acts);
        }
        // свободная зона внизу — отвязать от родителя
        ui.add_space(4.0);
        let (_, zone) = ui.dnd_drop_zone::<PartId, ()>(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)), |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("перетащите сюда — в корень").small().color(theme::TEXT_WEAK));
        });
        if let Some(src) = zone {
            acts.push(RowAction::Drop(*src, None));
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Shift — диапазон, Ctrl — добавить. Перетащите слой на другой, чтобы привязать").small().color(theme::TEXT_WEAK));
    });

    for a in acts {
        match a {
            RowAction::Click(id) => {
                let m = ui.input(|i| i.modifiers);
                doc.select_click(id, m.shift, m.command);
            }
            RowAction::Visible(id, v) => doc.set_visible(id, v),
            RowAction::Lock(id, v) => {
                doc.checkpoint();
                doc.project.rig.parts[id].locked = v;
            }
            RowAction::Color(id, c) => {
                doc.checkpoint();
                doc.project.rig.parts[id].color = Some(c);
            }
            RowAction::Drop(id, parent) => {
                // перетаскивание выделенного слоя переносит всё выделение
                let ids = if doc.is_selected(id) { doc.selected_roots() } else { vec![id] };
                doc.reparent_many(&ids, parent);
            }
            RowAction::Reorder(id, d) => {
                doc.checkpoint();
                doc.project.rig.move_sibling(id, d);
            }
        }
    }
    action
}

/// Правая часть строки: глаз, замок, цвет. Возвращает ширину блока.
const RIGHT_W: f32 = 3.0 * 28.0 + 6.0;

fn header_row(ui: &mut Ui, doc: &mut Document, acts: &mut Vec<RowAction>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::SEPARATOR));
    let rig = &doc.project.rig;
    let all_visible = rig.parts.keys().all(|id| rig.visible_of(id, doc.current_state()));
    let all_locked = !rig.parts.is_empty() && rig.parts.values().all(|p| p.locked);
    let mut x = rect.right() - RIGHT_W;
    let mut cell = |ui: &mut Ui| {
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), egui::vec2(28.0, 26.0));
        x += 28.0;
        ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)))
    };
    let ids: Vec<PartId> = rig.walk_tree().into_iter().map(|(p, _)| p).collect();
    let mut c = cell(ui);
    if icon_toggle(&mut c, icons::EYE, all_visible, "Показать/скрыть все").clicked() {
        acts.extend(ids.iter().map(|id| RowAction::Visible(*id, !all_visible)));
    }
    let mut c = cell(ui);
    if icon_toggle(&mut c, if all_locked { icons::LOCK } else { icons::LOCK_OPEN }, all_locked, "Закрепить/открепить все").clicked() {
        acts.extend(ids.iter().map(|id| RowAction::Lock(*id, !all_locked)));
    }
}

fn layer_row(ui: &mut Ui, doc: &Document, id: PartId, depth: usize, acts: &mut Vec<RowAction>) {
    let rig = &doc.project.rig;
    let part = &rig.parts[id];
    let state = doc.current_state();
    let visible = rig.visible_of(id, state);
    let locked = part.locked;
    let selected = doc.is_selected(id);
    let primary = doc.selected == Some(id);
    let [r, g, b] = rig.color_of(id);
    let color = Color32::from_rgb(r, g, b);

    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), theme::LAYER_H), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    // фон: выделение, наведение, подсветка цели перетаскивания
    let drop_hover = resp.dnd_hover_payload::<PartId>().is_some_and(|src| *src != id);
    let bg = if selected {
        theme::SELECTION
    } else if resp.hovered() {
        Color32::from_rgb(42, 43, 48)
    } else {
        Color32::from_rgb(33, 34, 37)
    };
    painter.rect_filled(rect, 0.0, bg);
    if drop_hover {
        painter.rect_stroke(rect.shrink(1.0), 2.0, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Inside);
    }
    // цветная полоска слоя
    painter.rect_filled(Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())), 0.0, color);

    // иконка типа и имя
    let x0 = rect.left() + 12.0 + depth as f32 * 16.0;
    let icon = if part.sprite.is_some() { icons::IMAGE } else { icons::FOLDER };
    let icon_rect = Rect::from_center_size(Pos2::new(x0 + 8.0, rect.center().y), egui::vec2(16.0, 16.0));
    egui::Image::new(icon).tint(theme::TEXT_WEAK).paint_at(ui, icon_rect);
    let name_color = if visible { theme::TEXT } else { theme::TEXT_WEAK };
    let font = egui::FontId::proportional(14.0);
    let name_rect = Rect::from_min_max(Pos2::new(x0 + 24.0, rect.top()), Pos2::new(rect.right() - RIGHT_W - 6.0, rect.bottom()));
    let galley = painter.layout(part.name.clone(), font, name_color, f32::INFINITY);
    let name_w = galley.size().x;
    painter.with_clip_rect(name_rect).galley(Pos2::new(name_rect.left(), rect.center().y - galley.size().y * 0.5), galley, name_color);
    if primary {
        // маркер основного выделения, как цветной квадрат у имени в Animate
        let m = Rect::from_center_size(Pos2::new((name_rect.left() + name_w + 10.0).min(name_rect.right() - 6.0), rect.center().y), egui::vec2(9.0, 9.0));
        painter.rect(m, 1.0, color.gamma_multiply(0.4), Stroke::new(1.5, color), egui::StrokeKind::Inside);
    }

    // кнопки справа — добавляются после строки, поэтому перехватывают клики
    let mut x = rect.right() - RIGHT_W;
    let mut cell = |ui: &mut Ui| {
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), egui::vec2(28.0, rect.height()));
        x += 28.0;
        ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)))
    };
    let mut c = cell(ui);
    if icon_toggle(&mut c, if visible { icons::EYE } else { icons::EYE_OFF }, visible, "Видимость").clicked() {
        acts.push(RowAction::Visible(id, !visible));
    }
    let mut c = cell(ui);
    if icon_toggle(&mut c, if locked { icons::LOCK } else { icons::LOCK_OPEN }, locked, "Закрепить: нельзя выбрать и двигать во вьюпорте").clicked() {
        acts.push(RowAction::Lock(id, !locked));
    }
    let mut c = cell(ui);
    let mut rgb = [r, g, b];
    c.scope(|ui| {
        ui.spacing_mut().interact_size = egui::vec2(14.0, 14.0);
        let swatch = ui.color_edit_button_srgb(&mut rgb).on_hover_text("Цвет слоя");
        if swatch.changed() {
            acts.push(RowAction::Color(id, rgb));
        }
    });

    // выбор и перетаскивание
    if resp.clicked() {
        acts.push(RowAction::Click(id));
    }
    if resp.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), id);
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(p) = ui.ctx().pointer_interact_pos() {
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("layer-dnd"));
            let n = if selected { doc.selected_roots().len() } else { 1 };
            let label = if n > 1 { format!("{n} слоёв") } else { part.name.clone() };
            ui.ctx().layer_painter(layer).text(p + egui::vec2(12.0, 4.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(13.0), theme::TEXT);
        }
    }
    if let Some(src) = resp.dnd_release_payload::<PartId>() {
        if *src != id {
            acts.push(RowAction::Drop(*src, Some(id)));
        }
    }
    resp.context_menu(|ui| {
        if ui.button("Выше").clicked() {
            acts.push(RowAction::Reorder(id, -1));
            ui.close();
        }
        if ui.button("Ниже").clicked() {
            acts.push(RowAction::Reorder(id, 1));
            ui.close();
        }
        if ui.button("Сделать корневым").clicked() {
            acts.push(RowAction::Drop(id, None));
            ui.close();
        }
    });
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
