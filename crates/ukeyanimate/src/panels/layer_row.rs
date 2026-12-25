//! Строка слоя в духе Animate: цветная полоска, иконка, имя, кнопки справа.
//! Используется в таймлайне: дерево частей с отступами, сворачиванием и перетаскиванием.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};
use ukey_core::PartId;

use crate::document::Document;
use crate::i18n::{tf, tr};
use crate::icons;
use crate::theme;
use crate::widgets::icon_toggle;

/// Изменение из строки; применяется после прохода по всем строкам.
pub enum RowAction {
    Click(PartId),
    Visible(PartId, bool),
    Lock(PartId, bool),
    /// Открепить слой вместе с закреплёнными предками.
    Unlock(PartId),
    Color(PartId, [u8; 3]),
    /// Привязать к части (`Some`) или вынести в корень (`None`).
    Drop(PartId, Option<PartId>),
    /// Поставить рядом с частью: перед ней (`false`) или после (`true`).
    DropNear(PartId, PartId, bool),
    Reorder(PartId, i32),
    Toggle(PartId),
    /// Сделать слой маской (`true`) или обычным слоем.
    Mask(PartId, bool),
}

/// Куда упадёт перетаскиваемая строка относительно строки под курсором.
#[derive(Clone, Copy, PartialEq)]
enum DropZone {
    Before,
    Inside,
    After,
}

fn drop_zone(rect: Rect, y: f32) -> DropZone {
    let t = (y - rect.top()) / rect.height();
    if t < 0.28 {
        DropZone::Before
    } else if t > 0.72 {
        DropZone::After
    } else {
        DropZone::Inside
    }
}

#[derive(Clone, Copy)]
pub struct RowOptions {
    /// Отступ по глубине иерархии.
    pub indent: bool,
    /// Кнопка замка (только таймлайн).
    pub lock: bool,
    /// Перетаскивание: привязка и перестановка.
    pub reparent: bool,
}

const CELL: f32 = 28.0;

pub fn right_width(o: RowOptions) -> f32 {
    (if o.lock { 3.0 } else { 2.0 }) * CELL + 6.0
}

/// Ячейка кнопки справа в строке.
fn cell(ui: &mut Ui, rect: Rect, index: usize, o: RowOptions) -> Ui {
    let x = rect.right() - right_width(o) + index as f32 * CELL;
    let r = Rect::from_min_size(Pos2::new(x, rect.top()), egui::vec2(CELL, rect.height()));
    ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)))
}

/// Шапка колонок: глаз и замок переключают все слои.
pub fn header(ui: &mut Ui, doc: &Document, title: &str, o: RowOptions, acts: &mut Vec<RowAction>) -> Rect {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::p().panel);
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::p().separator));
    ui.painter().text(rect.left_center() + egui::vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, title, crate::theme::title(), theme::p().text);

    let rig = &doc.project.rig;
    let ids: Vec<PartId> = rig.walk_tree().into_iter().map(|(p, _)| p).collect();
    let all_visible = ids.iter().all(|id| rig.visible_of(*id, doc.current_state()));
    let all_locked = !ids.is_empty() && ids.iter().all(|id| rig.parts[*id].locked);

    let mut c = cell(ui, rect, 0, o);
    if icon_toggle(&mut c, icons::EYE, all_visible, tr("Показать/скрыть все")).clicked() {
        acts.extend(ids.iter().map(|id| RowAction::Visible(*id, !all_visible)));
    }
    if o.lock {
        let mut c = cell(ui, rect, 1, o);
        if icon_toggle(&mut c, if all_locked { icons::LOCK } else { icons::LOCK_OPEN }, all_locked, tr("Закрепить/открепить все")).clicked()
        {
            acts.extend(ids.iter().map(|id| RowAction::Lock(*id, !all_locked)));
        }
    }
    rect
}

pub fn row(ui: &mut Ui, doc: &Document, id: PartId, depth: usize, height: f32, o: RowOptions, acts: &mut Vec<RowAction>) -> egui::Response {
    let rig = &doc.project.rig;
    let part = &rig.parts[id];
    let visible = rig.visible_of(id, doc.current_state());
    let locked = rig.locked_of(id);
    let selected = doc.is_selected(id);
    let primary = doc.selected == Some(id);
    let [r, g, b] = rig.color_of(id);
    let color = Color32::from_rgb(r, g, b);

    let sense = if o.reparent { Sense::click_and_drag() } else { Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), sense);
    let painter = ui.painter_at(rect);

    let pointer_y = ui.ctx().pointer_interact_pos().map(|p| p.y);
    let drop_hover = o.reparent && resp.dnd_hover_payload::<PartId>().is_some_and(|src| *src != id);
    let zone = pointer_y.map(|y| drop_zone(rect, y)).unwrap_or(DropZone::Inside);
    // без полосы цвета слоя и линий: цвет — круглым маркером справа, выделение — «таблеткой»
    uare_ui::widgets::paint_row(&painter, rect, resp.hovered(), selected, false);
    if drop_hover {
        // подсказка, куда встанет строка: линия сверху/снизу или рамка «внутрь»
        let s = Stroke::new(2.0, theme::p().accent);
        let x0 = rect.left() + 12.0 + if o.indent { depth as f32 * 16.0 } else { 0.0 };
        match zone {
            DropZone::Before => painter.line_segment([Pos2::new(x0, rect.top() + 1.0), Pos2::new(rect.right(), rect.top() + 1.0)], s),
            DropZone::After => painter.line_segment([Pos2::new(x0, rect.bottom() - 1.0), Pos2::new(rect.right(), rect.bottom() - 1.0)], s),
            DropZone::Inside => {
                painter.rect_stroke(uare_ui::widgets::row_pill(rect), uare_ui::theme::RADIUS, Stroke::new(1.5, theme::p().accent), egui::StrokeKind::Inside)
            }
        };
    }

    // стрелка свёртки (только у частей с детьми), иконка типа и имя
    let x_arrow = rect.left() + 8.0 + if o.indent { depth as f32 * 16.0 } else { 0.0 };
    if !part.children.is_empty() {
        let ar = Rect::from_min_size(Pos2::new(x_arrow, rect.top()), egui::vec2(18.0, rect.height()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ar).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
        let src = if part.collapsed { icons::CHEVRON_RIGHT } else { icons::CHEVRON_DOWN };
        let img = egui::Image::new(src).fit_to_exact_size(egui::vec2(14.0, 14.0)).tint(theme::p().text_weak);
        let hint = if part.collapsed { tr("Развернуть") } else { tr("Свернуть") };
        if c.add(egui::Button::image(img).frame(false)).on_hover_text(hint).clicked() {
            acts.push(RowAction::Toggle(id));
        }
    }
    let x0 = x_arrow + 18.0;
    let icon = match (part.sprite.is_some(), part.mask) {
        (true, true) => icons::MASK,
        (true, false) => icons::IMAGE,
        (false, _) => icons::FOLDER,
    };
    let icon_rect = Rect::from_center_size(Pos2::new(x0 + 8.0, rect.center().y), egui::vec2(16.0, 16.0));
    egui::Image::new(icon).tint(theme::p().text_weak).paint_at(ui, icon_rect);
    let name_color = if visible { theme::p().text } else { theme::p().text_weak };
    let name_rect = Rect::from_min_max(Pos2::new(x0 + 24.0, rect.top()), Pos2::new(rect.right() - right_width(o) - 6.0, rect.bottom()));
    let galley = painter.layout(part.name.clone(), crate::theme::body(), name_color, f32::INFINITY);
    let name_w = galley.size().x;
    painter.with_clip_rect(name_rect).galley(Pos2::new(name_rect.left(), rect.center().y - galley.size().y * 0.5), galley, name_color);
    // пометка «есть эффект» (во вьюпорте сложные эффекты показываются условно)
    let has_fx = !part.effect.is_identity() || doc.current_state().and_then(|s| s.tracks.get(id)).is_some_and(|t| !t.fx.is_empty());
    let mut name_w = name_w;
    if has_fx {
        let r = Rect::from_center_size(Pos2::new(name_rect.left() + name_w + 12.0, rect.center().y), egui::vec2(14.0, 14.0));
        if r.right() < name_rect.right() {
            egui::Image::new(icons::FX).tint(theme::p().accent).paint_at(ui, r);
            name_w += 20.0;
        }
    }
    if primary {
        // маркер основного выделения — цветной квадрат у имени, как в Animate
        let mx = (name_rect.left() + name_w + 10.0).min(name_rect.right() - 6.0);
        let m = Rect::from_center_size(Pos2::new(mx, rect.center().y), egui::vec2(9.0, 9.0));
        painter.rect(m, 1.0, color.gamma_multiply(0.4), Stroke::new(1.5, color), egui::StrokeKind::Inside);
    }

    // кнопки справа добавляются после строки и перехватывают её клики
    let mut i = 0;
    let mut c = cell(ui, rect, i, o);
    // скрытый родитель прячет и детей: их глаз открыт, но приглушён
    let hidden_by_parent = visible && !rig.shown(id, doc.current_state());
    let hint = if hidden_by_parent { tr("Скрыт вместе с родителем") } else { tr("Видимость") };
    if icon_toggle(&mut c, if visible { icons::EYE } else { icons::EYE_OFF }, visible && !hidden_by_parent, hint).clicked() {
        acts.push(RowAction::Visible(id, !visible));
    }
    i += 1;
    if o.lock {
        let mut c = cell(ui, rect, i, o);
        // замок родителя действует и на детей: у них он приглушён
        let inherited = locked && !part.locked;
        let hint = if inherited {
            tr("Открепить вместе с родителем")
        } else {
            tr("Закрепить: нельзя выбрать и двигать во вьюпорте")
        };
        if icon_toggle(&mut c, if locked { icons::LOCK } else { icons::LOCK_OPEN }, part.locked, hint).clicked() {
            acts.push(if locked { RowAction::Unlock(id) } else { RowAction::Lock(id, true) });
        }
        i += 1;
    }
    let mut c = cell(ui, rect, i, o);
    let mut rgb = [r, g, b];
    c.scope(|ui| {
        if uare_ui::color::edit_marker(ui, &mut rgb, 12.0).on_hover_text(tr("Цвет слоя")).changed() {
            acts.push(RowAction::Color(id, rgb));
        }
    });

    if resp.clicked() {
        acts.push(RowAction::Click(id));
    }
    if o.reparent {
        if resp.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), id);
        }
        if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("layer-dnd"));
                let n = if selected { doc.selected_roots().len() } else { 1 };
                let label = if n > 1 { tf("{} слоёв", &[&n]) } else { part.name.clone() };
                ui.ctx().layer_painter(layer).text(p + egui::vec2(12.0, 4.0), egui::Align2::LEFT_TOP, label, crate::theme::body(), theme::p().text);
            }
        }
        if let Some(src) = resp.dnd_release_payload::<PartId>() {
            if *src != id {
                acts.push(match zone {
                    DropZone::Inside => RowAction::Drop(*src, Some(id)),
                    DropZone::Before => RowAction::DropNear(*src, id, false),
                    DropZone::After => RowAction::DropNear(*src, id, true),
                });
            }
        }
        let (is_sprite, is_mask) = (part.sprite.is_some(), part.mask);
        resp.context_menu(|ui| {
            if uare_ui::menu::item(ui, tr("Выше"), "").clicked() {
                acts.push(RowAction::Reorder(id, -1));
            }
            if uare_ui::menu::item(ui, tr("Ниже"), "").clicked() {
                acts.push(RowAction::Reorder(id, 1));
            }
            if uare_ui::menu::item(ui, tr("Сделать корневым"), "").clicked() {
                acts.push(RowAction::Drop(id, None));
            }
            if is_sprite {
                ui.separator();
                let (label, hint) = if is_mask {
                    (tr("Обычный слой"), tr("Слой снова рисуется, вложенные слои не обрезаются"))
                } else {
                    (tr("Сделать маской"), tr("Слой перестанет рисоваться и будет обрезать вложенные в него слои"))
                };
                if uare_ui::menu::item(ui, label, "").on_hover_text(hint).clicked() {
                    acts.push(RowAction::Mask(id, !is_mask));
                }
            }
        });
    }
    resp
}

pub fn apply(ui: &Ui, doc: &mut Document, acts: Vec<RowAction>) {
    // массовые переключатели из шапки — одним шагом истории
    let mut checkpointed = false;
    let mut cp = |doc: &mut Document| {
        if !checkpointed {
            doc.checkpoint();
            checkpointed = true;
        }
    };
    for a in acts {
        match a {
            RowAction::Click(id) => {
                let m = ui.input(|i| i.modifiers);
                doc.select_click(id, m.shift, m.command);
            }
            RowAction::Visible(id, v) => {
                cp(doc);
                doc.write_visible(id, v);
            }
            RowAction::Lock(id, v) => {
                cp(doc);
                doc.project.rig.parts[id].locked = v;
            }
            RowAction::Unlock(id) => {
                cp(doc);
                doc.project.rig.unlock(id);
            }
            RowAction::Color(id, c) => {
                cp(doc);
                doc.project.rig.parts[id].color = Some(c);
            }
            RowAction::Drop(id, parent) => {
                // перетаскивание выделенного слоя переносит всё выделение
                let ids = if doc.is_selected(id) { doc.selected_roots() } else { vec![id] };
                doc.reparent_many(&ids, parent);
            }
            RowAction::DropNear(id, target, after) => {
                let ids = if doc.is_selected(id) { doc.selected_roots() } else { vec![id] };
                doc.place_many(&ids, target, after);
            }
            RowAction::Reorder(id, d) => {
                cp(doc);
                doc.project.rig.move_sibling(id, d);
            }
            RowAction::Mask(id, on) => {
                cp(doc);
                doc.project.rig.parts[id].mask = on;
                doc.touch();
            }
            RowAction::Toggle(id) => {
                // свёртка — вид, а не правка: без шага истории
                let p = &mut doc.project.rig.parts[id];
                p.collapsed = !p.collapsed;
                doc.touch();
            }
        }
    }
}
