use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use ukey_core::{Easing, PartId};

use super::viewport::Onion;
use crate::document::Document;

const NAME_W: f32 = 150.0;
const ROW_H: f32 = 20.0;
const RULER_H: f32 = 22.0;

#[derive(Default)]
pub struct Timeline {
    frame_w: f32,
    /// Ключ под перетаскиванием: (часть, исходный кадр, текущий кадр).
    drag_key: Option<(PartId, u32, u32)>,
    /// Ключ, для которого открыто контекстное меню.
    menu_key: Option<(PartId, u32)>,
    scrubbing: bool,
}

impl Timeline {
    pub fn ui(&mut self, ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion) {
        if self.frame_w == 0.0 {
            self.frame_w = 16.0;
        }
        self.toolbar(ui, doc, onion);
        ui.separator();

        let Some(si) = doc.state else {
            ui.centered_and_justified(|ui| {
                ui.label("Эталон — базовая поза персонажа. Выберите или создайте состояние, чтобы анимировать.");
            });
            return;
        };

        let rows = doc.project.rig.walk_tree();
        let len = doc.project.rig.states[si].length;
        let content = Vec2::new(NAME_W + len as f32 * self.frame_w + 40.0, RULER_H + rows.len().max(1) as f32 * ROW_H);

        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(content, Sense::click_and_drag());
            self.body(ui, rect, &resp, doc, si, &rows);
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion) {
        ui.horizontal(|ui| {
            let has_state = doc.state.is_some();
            ui.add_enabled_ui(has_state, |ui| {
                if ui.button("|<").on_hover_text("В начало (Home)").clicked() {
                    doc.frame = 0;
                }
                if ui.button("<").on_hover_text("Кадр назад (←)").clicked() {
                    doc.set_frame(doc.frame as i64 - 1);
                }
                let play = if doc.playing { "Пауза" } else { "Пуск" };
                if ui.button(play).on_hover_text("Воспроизвести (Enter)").clicked() {
                    doc.toggle_play();
                }
                if ui.button(">").on_hover_text("Кадр вперёд (→)").clicked() {
                    doc.set_frame(doc.frame as i64 + 1);
                }
                let max = doc.length().saturating_sub(1);
                ui.add(egui::DragValue::new(&mut doc.frame).range(0..=max).prefix("кадр "));
            });

            ui.separator();
            if let Some(si) = doc.state {
                let mut len = doc.project.rig.states[si].length;
                let r = ui.add(egui::DragValue::new(&mut len).range(1..=10_000).prefix("длина "));
                if r.drag_started() || r.gained_focus() {
                    doc.checkpoint();
                }
                if r.changed() {
                    doc.project.rig.states[si].length = len;
                    doc.clamp_frame();
                }
                let mut looped = doc.project.rig.states[si].looped;
                if ui.checkbox(&mut looped, "цикл").changed() {
                    doc.checkpoint();
                    doc.project.rig.states[si].looped = looped;
                }
            }
            ui.add(egui::DragValue::new(&mut doc.project.fps).range(1..=120).suffix(" fps"));

            ui.separator();
            ui.toggle_value(&mut onion.enabled, "Onion");
            ui.add(egui::DragValue::new(&mut onion.before).range(0..=8).prefix("-"));
            ui.add(egui::DragValue::new(&mut onion.after).range(0..=8).prefix("+"));

            ui.separator();
            let can_key = doc.state.is_some() && doc.selected.is_some();
            if ui.add_enabled(can_key, egui::Button::new("+ Ключ")).on_hover_text("Ключ на выбранную часть (K)").clicked() {
                add_key(doc);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Slider::new(&mut self.frame_w, 6.0..=40.0).show_value(false).text("масштаб"));
            });
        });
    }

    fn frame_at(&self, rect: Rect, x: f32, len: u32) -> u32 {
        (((x - rect.left() - NAME_W) / self.frame_w).floor().max(0.0) as u32).min(len.saturating_sub(1))
    }

    fn body(&mut self, ui: &mut egui::Ui, rect: Rect, resp: &egui::Response, doc: &mut Document, si: usize, rows: &[(PartId, usize)]) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals().clone();
        let len = doc.project.rig.states[si].length;
        let fw = self.frame_w;
        let x_of = |f: u32| rect.left() + NAME_W + f as f32 * fw;

        // линейка
        let ruler = Rect::from_min_size(rect.min, Vec2::new(rect.width(), RULER_H));
        painter.rect_filled(ruler, 0.0, visuals.extreme_bg_color);
        let label_every = if fw < 10.0 { 10 } else { 5 };
        for f in 0..=len {
            let x = x_of(f);
            let major = f % label_every == 0;
            let h = if major { 8.0 } else { 4.0 };
            painter.line_segment([Pos2::new(x, ruler.bottom() - h), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, Color32::from_gray(110)));
            if major && f < len {
                painter.text(Pos2::new(x + 2.0, ruler.top() + 2.0), egui::Align2::LEFT_TOP, f.to_string(), egui::FontId::monospace(10.0), Color32::from_gray(170));
            }
        }

        // строки частей
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let mut hovered_key: Option<(PartId, u32)> = None;
        let state = &doc.project.rig.states[si];
        for (row, (id, depth)) in rows.iter().enumerate() {
            let y = rect.top() + RULER_H + row as f32 * ROW_H;
            let row_rect = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), ROW_H));
            let selected = doc.selected == Some(*id);
            let bg = if selected { visuals.selection.bg_fill.gamma_multiply(0.5) } else if row % 2 == 0 { visuals.faint_bg_color } else { Color32::TRANSPARENT };
            painter.rect_filled(row_rect, 0.0, bg);

            // кадры за пределами длины затемняем
            let name = &doc.project.rig.parts[*id].name;
            painter.text(
                Pos2::new(rect.left() + 6.0 + *depth as f32 * 10.0, y + ROW_H * 0.5),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(13.0),
                visuals.text_color(),
            );

            if let Some(tracks) = state.tracks.get(*id) {
                for f in tracks.key_frames() {
                    let shown = match self.drag_key {
                        Some((did, from, to)) if did == *id && from == f => to,
                        _ => f,
                    };
                    let c = Pos2::new(x_of(shown) + fw * 0.5, y + ROW_H * 0.5);
                    let easing = tracks.easing_at(f).unwrap_or_default();
                    let color = easing_color(easing);
                    let r = 5.0;
                    let pts = vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)];
                    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::new(1.0, Color32::BLACK)));
                    if pointer.is_some_and(|p| (p - c).length() <= r + 2.0) {
                        hovered_key = Some((*id, f));
                    }
                }
            }
        }

        // граница имён и плейхед
        painter.line_segment([Pos2::new(rect.left() + NAME_W, rect.top()), Pos2::new(rect.left() + NAME_W, rect.bottom())], Stroke::new(1.0, Color32::from_gray(80)));
        let px = x_of(doc.frame) + fw * 0.5;
        painter.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.5, Color32::from_rgb(255, 80, 80)));

        self.interact(ui, rect, resp, doc, si, rows, hovered_key, len);
    }

    #[allow(clippy::too_many_arguments)]
    fn interact(&mut self, ui: &egui::Ui, rect: Rect, resp: &egui::Response, doc: &mut Document, si: usize, rows: &[(PartId, usize)], hovered_key: Option<(PartId, u32)>, len: u32) {
        let row_of = |y: f32| {
            let i = ((y - rect.top() - RULER_H) / ROW_H).floor();
            (i >= 0.0).then(|| rows.get(i as usize).map(|r| r.0)).flatten()
        };

        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some((id, f)) = hovered_key {
                self.drag_key = Some((id, f, f));
                doc.selected = Some(id);
            } else if let Some(p) = resp.interact_pointer_pos() {
                self.scrubbing = p.x > rect.left() + NAME_W;
            }
        }

        if let Some(p) = resp.interact_pointer_pos() {
            let f = self.frame_at(rect, p.x, len);
            if let Some((_, _, to)) = &mut self.drag_key {
                *to = f;
            } else if self.scrubbing {
                doc.frame = f;
                doc.playing = false;
            }
        }

        if resp.drag_stopped() {
            if let Some((id, from, to)) = self.drag_key.take() {
                if from != to {
                    doc.checkpoint();
                    doc.project.rig.states[si].tracks_mut(id).move_key(from, to);
                    doc.frame = to;
                }
            }
            self.scrubbing = false;
        }

        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some((id, f)) = hovered_key {
                    doc.selected = Some(id);
                    doc.frame = f;
                } else if p.x < rect.left() + NAME_W {
                    if let Some(id) = row_of(p.y) {
                        doc.selected = Some(id);
                    }
                } else {
                    doc.frame = self.frame_at(rect, p.x, len);
                    if let Some(id) = row_of(p.y) {
                        doc.selected = Some(id);
                    }
                }
            }
        }

        if resp.secondary_clicked() {
            self.menu_key = hovered_key;
        }

        let menu_key = self.menu_key;
        resp.context_menu(|ui| {
            let Some((id, f)) = menu_key else {
                ui.label("ПКМ по ключу — easing и удаление");
                return;
            };
            ui.label(format!("Ключ: кадр {f}"));
            ui.separator();
            let current = doc.project.rig.states[si].tracks.get(id).and_then(|t| t.easing_at(f));
            for e in Easing::ALL {
                if ui.radio(current == Some(e), e.label()).clicked() {
                    doc.checkpoint();
                    doc.project.rig.states[si].tracks_mut(id).set_easing(f, e);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Удалить ключ").clicked() {
                doc.checkpoint();
                doc.project.rig.states[si].tracks_mut(id).remove_key(f);
                ui.close();
            }
        });

        if hovered_key.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
}

pub fn add_key(doc: &mut Document) {
    if let (Some(si), Some(id)) = (doc.state, doc.selected) {
        doc.checkpoint();
        doc.project.rig.add_key(id, si, doc.frame);
    }
}

pub fn delete_key(doc: &mut Document) -> bool {
    let (Some(si), Some(id)) = (doc.state, doc.selected) else { return false };
    let has = doc.project.rig.states[si].tracks.get(id).is_some_and(|t| t.key_frames().contains(&doc.frame));
    if has {
        doc.checkpoint();
        doc.project.rig.states[si].tracks_mut(id).remove_key(doc.frame);
    }
    has
}

fn easing_color(e: Easing) -> Color32 {
    match e {
        Easing::Linear => Color32::from_rgb(200, 200, 200),
        Easing::EaseIn => Color32::from_rgb(120, 180, 255),
        Easing::EaseOut => Color32::from_rgb(255, 170, 90),
        Easing::EaseInOut => Color32::from_rgb(250, 220, 90),
        Easing::Step => Color32::from_rgb(220, 110, 220),
    }
}
