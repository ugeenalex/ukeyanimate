use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use ukey_core::{Easing, PartId};

use super::viewport::Onion;
use crate::document::{Document, MAX_FRAME};
use crate::icons;

const NAME_W: f32 = 150.0;
const ROW_H: f32 = 20.0;
const RULER_H: f32 = 24.0;
/// Сколько пустых кадров показывать за последним используемым.
const TAIL: u32 = 30;

const END_COLOR: Color32 = Color32::from_rgb(90, 160, 255);
const ONION_BEFORE: Color32 = Color32::from_rgb(90, 140, 255);
const ONION_AFTER: Color32 = Color32::from_rgb(80, 210, 140);

/// Что тащим по таймлайну.
#[derive(Clone, Copy)]
enum Drag {
    Scrub,
    /// Выделенные ключи: исходный кадр захваченного ключа и текущий кадр под курсором.
    Keys { from: u32, to: u32 },
    End,
    OnionBefore,
    OnionAfter,
}

#[derive(Default)]
pub struct Timeline {
    frame_w: f32,
    drag: Option<Drag>,
    /// Ключ, для которого открыто контекстное меню.
    menu_key: Option<(PartId, u32)>,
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
        let state = &doc.project.rig.states[si];
        let used = state.length.max(state.last_key_frame().map_or(0, |f| f + 1)).max(doc.frame + 1);
        let fit = ((ui.available_width() - NAME_W) / self.frame_w).max(0.0) as u32;
        let visible = (used + TAIL).max(fit).min(MAX_FRAME);
        let content = Vec2::new(NAME_W + visible as f32 * self.frame_w, RULER_H + rows.len().max(1) as f32 * ROW_H);

        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(content, Sense::click_and_drag());
            self.body(ui, rect, &resp, doc, si, &rows, visible, onion);
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion) {
        ui.horizontal(|ui| {
            let has_state = doc.state.is_some();
            ui.add_enabled_ui(has_state, |ui| {
                if icons::button(ui, icons::FIRST, "В начало (Home)").clicked() {
                    doc.frame = 0;
                }
                if icons::button(ui, icons::PREV, "Кадр назад (←)").clicked() {
                    doc.set_frame(doc.frame as i64 - 1);
                }
                let (src, hint) = if doc.playing { (icons::PAUSE, "Пауза (Enter)") } else { (icons::PLAY, "Воспроизвести (Enter)") };
                if icons::button(ui, src, hint).clicked() {
                    doc.toggle_play();
                }
                if icons::button(ui, icons::NEXT, "Кадр вперёд (→)").clicked() {
                    doc.set_frame(doc.frame as i64 + 1);
                }
                if icons::button(ui, icons::LAST, "К концу анимации (End)").clicked() {
                    doc.frame = doc.length().saturating_sub(1);
                }
                ui.add(egui::DragValue::new(&mut doc.frame).range(0..=MAX_FRAME).prefix("кадр "));
            });

            ui.separator();
            if let Some(si) = doc.state {
                let st = &doc.project.rig.states[si];
                ui.label(format!("кадров: {}", st.length))
                    .on_hover_text("Конец задаёт синий маркер на линейке. Двойной клик по нему — к последнему ключу");
                let mut looped = st.looped;
                if ui.checkbox(&mut looped, "цикл").changed() {
                    doc.checkpoint();
                    doc.project.rig.states[si].looped = looped;
                }
            }
            ui.add(egui::DragValue::new(&mut doc.project.fps).range(1..=120).suffix(" fps"));

            ui.separator();
            icons::toggle(ui, &mut onion.enabled, icons::ONION, "Onion skin (O). Скобки на линейке задают диапазон");

            ui.separator();
            let can_key = doc.state.is_some() && doc.selected.is_some();
            if icons::enabled_button(ui, can_key, icons::KEY, "Ключ на выбранную часть (K)").clicked() {
                add_key(doc);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Slider::new(&mut self.frame_w, 6.0..=40.0).show_value(false).text("масштаб"));
            });
        });
    }

    fn frame_at(&self, rect: Rect, x: f32) -> u32 {
        (((x - rect.left() - NAME_W) / self.frame_w).floor().max(0.0) as u32).min(MAX_FRAME)
    }

    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut egui::Ui, rect: Rect, resp: &egui::Response, doc: &mut Document, si: usize, rows: &[(PartId, usize)], visible: u32, onion: &mut Onion) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals().clone();
        let state = &doc.project.rig.states[si];
        let len = state.length;
        let fw = self.frame_w;
        let x_of = |f: i64| rect.left() + NAME_W + f as f32 * fw;

        // линейка
        let ruler = Rect::from_min_size(rect.min, Vec2::new(rect.width(), RULER_H));
        painter.rect_filled(ruler, 0.0, visuals.extreme_bg_color);
        let label_every = if fw < 10.0 { 10 } else { 5 };
        for f in 0..=visible {
            let x = x_of(f as i64);
            let major = f % label_every == 0;
            let h = if major { 8.0 } else { 4.0 };
            painter.line_segment([Pos2::new(x, ruler.bottom() - h), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, Color32::from_gray(100)));
            if major && f < visible {
                painter.text(Pos2::new(x + 2.0, ruler.top() + 2.0), egui::Align2::LEFT_TOP, f.to_string(), egui::FontId::monospace(10.0), Color32::from_gray(160));
            }
        }

        // строки частей
        // в момент начала драга смотрим на точку нажатия, а не на позицию после порога
        let pointer = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None }
            .or(resp.interact_pointer_pos())
            .or(resp.hover_pos());
        let mut hovered_key: Option<(PartId, u32)> = None;
        for (row, (id, depth)) in rows.iter().enumerate() {
            let y = rect.top() + RULER_H + row as f32 * ROW_H;
            let row_rect = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), ROW_H));
            let selected = doc.is_selected(*id);
            let bg = if selected {
                visuals.selection.bg_fill.gamma_multiply(0.5)
            } else if row % 2 == 0 {
                visuals.faint_bg_color
            } else {
                Color32::TRANSPARENT
            };
            painter.rect_filled(row_rect, 0.0, bg);
            let [cr, cg, cb] = doc.project.rig.color_of(*id);
            painter.rect_filled(Rect::from_min_size(row_rect.min, Vec2::new(3.0, ROW_H)), 0.0, Color32::from_rgb(cr, cg, cb));

            painter.text(
                Pos2::new(rect.left() + 6.0 + *depth as f32 * 10.0, y + ROW_H * 0.5),
                egui::Align2::LEFT_CENTER,
                &doc.project.rig.parts[*id].name,
                egui::FontId::proportional(13.0),
                visuals.text_color(),
            );

            let Some(tracks) = state.tracks.get(*id) else { continue };
            let frames = tracks.key_frames();
            // полоса анимации между первым и последним ключом
            if let (Some(a), Some(b)) = (frames.first(), frames.last()) {
                if b > a {
                    let bar = Rect::from_min_max(
                        Pos2::new(x_of(*a as i64) + fw * 0.5, y + 6.0),
                        Pos2::new(x_of(*b as i64) + fw * 0.5, y + ROW_H - 6.0),
                    );
                    painter.rect_filled(bar, 2.0, Color32::from_rgba_unmultiplied(40, 170, 150, 70));
                }
            }
            for f in frames {
                let picked = doc.key_selection.contains(&(*id, f));
                let shown = match self.drag {
                    Some(Drag::Keys { from, to }) if picked => (f as i64 + to as i64 - from as i64).max(0),
                    _ => f as i64,
                };
                let c = Pos2::new(x_of(shown) + fw * 0.5, y + ROW_H * 0.5);
                let color = easing_color(tracks.easing_at(f).unwrap_or_default());
                let r = if picked { 6.0 } else { 5.0 };
                let outline = if picked { Stroke::new(2.0, Color32::WHITE) } else { Stroke::new(1.0, Color32::BLACK) };
                let pts = vec![Pos2::new(c.x, c.y - r), Pos2::new(c.x + r, c.y), Pos2::new(c.x, c.y + r), Pos2::new(c.x - r, c.y)];
                painter.add(egui::Shape::convex_polygon(pts, color, outline));
                if pointer.is_some_and(|p| (p - c).length() <= r + 2.0) {
                    hovered_key = Some((*id, f));
                }
            }
        }

        // кадры за маркером конца затемнены
        let tail = Rect::from_min_max(Pos2::new(x_of(len as i64), rect.top() + RULER_H), rect.max);
        painter.rect_filled(tail, 0.0, Color32::from_black_alpha(80));
        painter.line_segment([Pos2::new(rect.left() + NAME_W, rect.top()), Pos2::new(rect.left() + NAME_W, rect.bottom())], Stroke::new(1.0, Color32::from_gray(80)));

        // маркер конца анимации (граница после последнего кадра)
        let end_x = x_of(len as i64);
        painter.line_segment([Pos2::new(end_x, rect.top()), Pos2::new(end_x, rect.bottom())], Stroke::new(1.5, END_COLOR));
        let flag = vec![
            Pos2::new(end_x - 10.0, ruler.top()),
            Pos2::new(end_x, ruler.top()),
            Pos2::new(end_x, ruler.top() + 14.0),
            Pos2::new(end_x - 10.0, ruler.top() + 10.0),
        ];
        painter.add(egui::Shape::convex_polygon(flag, END_COLOR, Stroke::NONE));

        // скобки onion skin вокруг бегунка
        let (ob, oa) = (doc.frame as i64 - onion.before as i64, doc.frame as i64 + onion.after as i64 + 1);
        if onion.enabled {
            let span = Rect::from_min_max(Pos2::new(x_of(ob.max(0)), ruler.top() + 1.0), Pos2::new(x_of(oa), ruler.bottom() - 1.0));
            painter.rect_filled(span, 2.0, Color32::from_rgba_unmultiplied(80, 160, 200, 30));
            if ob >= 0 {
                bracket(&painter, x_of(ob), ruler, true, ONION_BEFORE);
            }
            bracket(&painter, x_of(oa), ruler, false, ONION_AFTER);
        }

        // бегунок
        let px = x_of(doc.frame as i64) + fw * 0.5;
        painter.line_segment([Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())], Stroke::new(1.5, Color32::from_rgb(255, 80, 80)));
        let head = Rect::from_center_size(Pos2::new(px, ruler.center().y), Vec2::new(fw.max(20.0), RULER_H - 6.0));
        painter.rect_filled(head, 3.0, Color32::from_rgb(230, 70, 70));
        painter.text(head.center(), egui::Align2::CENTER_CENTER, doc.frame.to_string(), egui::FontId::monospace(11.0), Color32::WHITE);

        // хиты линейки: маркер конца и скобки onion важнее прокрутки
        let ruler_hit = |p: Pos2| -> Option<Drag> {
            if p.y > ruler.bottom() || p.x < rect.left() + NAME_W {
                return None;
            }
            let near = |x: f32| (p.x - x).abs() <= 5.0;
            if near(end_x) {
                Some(Drag::End)
            } else if onion.enabled && ob >= 0 && near(x_of(ob)) {
                Some(Drag::OnionBefore)
            } else if onion.enabled && near(x_of(oa)) {
                Some(Drag::OnionAfter)
            } else {
                None
            }
        };
        if resp.hover_pos().and_then(ruler_hit).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let hit = pointer.and_then(ruler_hit);

        self.interact(ui, rect, resp, doc, si, rows, hovered_key, hit, onion);
    }

    #[allow(clippy::too_many_arguments)]
    fn interact(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        resp: &egui::Response,
        doc: &mut Document,
        si: usize,
        rows: &[(PartId, usize)],
        hovered_key: Option<(PartId, u32)>,
        ruler_hit: Option<Drag>,
        onion: &mut Onion,
    ) {
        let row_of = |y: f32| {
            let i = ((y - rect.top() - RULER_H) / ROW_H).floor();
            (i >= 0.0).then(|| rows.get(i as usize).map(|r| r.0)).flatten()
        };

        if resp.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            self.drag = match (hovered_key, ruler_hit) {
                (_, Some(Drag::End)) => {
                    doc.checkpoint();
                    Some(Drag::End)
                }
                (_, Some(d)) => Some(d),
                (Some((id, f)), None) => {
                    // тянем невыделенный ключ — выделяем только его
                    if !doc.key_selection.contains(&(id, f)) {
                        doc.key_selection.clear();
                        doc.key_selection.insert((id, f));
                    }
                    doc.selected = Some(id);
                    Some(Drag::Keys { from: f, to: f })
                }
                _ => origin.filter(|p| p.x > rect.left() + NAME_W).map(|_| Drag::Scrub),
            };
        }

        let pos = resp.interact_pointer_pos();
        let f = pos.map(|p| self.frame_at(rect, p.x)).unwrap_or(0);
        // ближайшая граница между кадрами
        let edge = pos.map(|p| ((p.x - rect.left() - NAME_W) / self.frame_w).round().max(0.0) as u32).unwrap_or(0);
        if let (Some(drag), Some(_)) = (&mut self.drag, pos) {
            match drag {
                Drag::Scrub => {
                    doc.frame = f;
                    doc.playing = false;
                }
                Drag::Keys { to, .. } => *to = f,
                Drag::End => {
                    doc.project.rig.states[si].length = edge.clamp(1, MAX_FRAME);
                    doc.dirty = true;
                }
                Drag::OnionBefore => onion.before = doc.frame.saturating_sub(edge).min(30),
                Drag::OnionAfter => onion.after = edge.saturating_sub(doc.frame + 1).min(30),
            }
        }

        if resp.drag_stopped() {
            if let Some(Drag::Keys { from, to }) = self.drag {
                if from != to {
                    doc.checkpoint();
                    doc.shift_selected_keys(to as i64 - from as i64);
                    doc.frame = to;
                }
            }
            self.drag = None;
        }

        if resp.double_clicked() && matches!(ruler_hit, Some(Drag::End)) {
            if let Some(last) = doc.project.rig.states[si].last_key_frame() {
                doc.checkpoint();
                doc.project.rig.states[si].length = last + 1;
            }
        }

        if resp.clicked() && ruler_hit.is_none() {
            if let Some(p) = resp.interact_pointer_pos() {
                let m = ui.input(|i| i.modifiers);
                if let Some((id, f)) = hovered_key {
                    if m.shift || m.command {
                        // добавить/убрать ключ из выделения
                        if !doc.key_selection.remove(&(id, f)) {
                            doc.key_selection.insert((id, f));
                        }
                    } else {
                        doc.key_selection.clear();
                        doc.key_selection.insert((id, f));
                        doc.select_only(Some(id));
                    }
                    doc.frame = f;
                } else {
                    doc.key_selection.clear();
                    if p.x > rect.left() + NAME_W {
                        doc.frame = self.frame_at(rect, p.x);
                        doc.playing = false;
                    }
                    if let Some(id) = row_of(p.y) {
                        if p.x < rect.left() + NAME_W {
                            doc.select_click(id, m.shift, m.command);
                        } else if !doc.is_selected(id) {
                            doc.select_only(Some(id));
                        }
                    }
                }
            }
        }

        if resp.secondary_clicked() {
            self.menu_key = hovered_key;
            // ПКМ по невыделенному ключу — выделить его
            if let Some(k) = hovered_key.filter(|k| !doc.key_selection.contains(k)) {
                doc.key_selection.clear();
                doc.key_selection.insert(k);
            }
            // ПКМ по пустому месту ставит бегунок, чтобы «Вставить» шло туда
            if let (None, Some(p)) = (hovered_key, resp.interact_pointer_pos()) {
                if p.x > rect.left() + NAME_W {
                    doc.frame = self.frame_at(rect, p.x);
                }
            }
        }

        let menu_key = self.menu_key;
        resp.context_menu(|ui| key_menu(ui, doc, si, menu_key));

        if hovered_key.is_some() && ruler_hit.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
}

fn key_menu(ui: &mut egui::Ui, doc: &mut Document, si: usize, menu_key: Option<(PartId, u32)>) {
    let n = doc.key_selection.len();
    if menu_key.is_some() {
        ui.label(if n > 1 { format!("Ключей: {n}") } else { format!("Ключ: кадр {}", menu_key.map_or(0, |k| k.1)) });
        ui.separator();
        // easing общий для всех выделенных, если совпадает
        let st = &doc.project.rig.states[si];
        let easings: Vec<Option<Easing>> = doc.key_selection.iter().map(|(p, f)| st.tracks.get(*p).and_then(|t| t.easing_at(*f))).collect();
        let current = easings.first().copied().flatten().filter(|e| easings.iter().all(|x| *x == Some(*e)));
        for e in Easing::ALL {
            if ui.radio(current == Some(e), e.label()).clicked() {
                doc.checkpoint();
                let keys: Vec<(PartId, u32)> = doc.key_selection.iter().copied().collect();
                for (p, f) in keys {
                    doc.project.rig.states[si].tracks_mut(p).set_easing(f, e);
                }
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Копировать   Ctrl+C").clicked() {
            doc.copy_keys();
            ui.close();
        }
    }
    if ui.add_enabled(doc.has_key_clipboard(), egui::Button::new(format!("Вставить на кадр {}   Ctrl+V", doc.frame))).clicked() {
        doc.paste_keys();
        ui.close();
    }
    if menu_key.is_some() && icons::button_text(ui, icons::TRASH, "Удалить   Del").clicked() {
        doc.delete_keys();
        ui.close();
    }
}

/// Скобка onion skin: `[` слева или `]` справа.
fn bracket(painter: &egui::Painter, x: f32, ruler: Rect, left: bool, color: Color32) {
    let dx = if left { 5.0 } else { -5.0 };
    let (t, b) = (ruler.top() + 2.0, ruler.bottom() - 2.0);
    let s = Stroke::new(2.0, color);
    painter.line_segment([Pos2::new(x, t), Pos2::new(x, b)], s);
    painter.line_segment([Pos2::new(x, t), Pos2::new(x + dx, t)], s);
    painter.line_segment([Pos2::new(x, b), Pos2::new(x + dx, b)], s);
}

/// Ключ на текущий кадр всем выделенным частям.
pub fn add_key(doc: &mut Document) {
    let Some(si) = doc.state else { return };
    if doc.selection.is_empty() {
        return;
    }
    doc.checkpoint();
    for id in doc.selection.clone() {
        doc.project.rig.add_key(id, si, doc.frame);
    }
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
