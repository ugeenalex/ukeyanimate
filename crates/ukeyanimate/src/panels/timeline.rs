//! Таймлайн в духе Animate: слева слои, справа сетка кадров с ключами.
//! Кадры в интерфейсе нумеруются с 1, внутри — с 0.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use ukey_core::{Easing, PartId};

use super::layer_row::{self, RowAction, RowOptions};
use super::viewport::Onion;
use crate::document::{Document, MAX_FRAME};
use crate::icons;
use crate::theme;
use crate::widgets;

const NAME_W: f32 = 290.0;
const RULER_H: f32 = 28.0;
const FOOTER_H: f32 = 36.0;
const ZOOM_W: f32 = 190.0;
const BASE_FRAME_W: f32 = 16.0;
const MIN_FRAME_W: f32 = 6.0;
const MAX_FRAME_W: f32 = 40.0;
/// Сколько пустых кадров показывать за последним используемым.
const TAIL: u32 = 10;

const END_COLOR: Color32 = Color32::from_rgb(90, 160, 255);
const ONION_BEFORE: Color32 = Color32::from_rgb(90, 140, 255);
const ONION_AFTER: Color32 = Color32::from_rgb(80, 210, 140);
const PLAYHEAD: Color32 = Color32::from_rgb(235, 72, 60);
const GRID_BG: Color32 = Color32::from_rgb(29, 30, 33);
const GRID_BAND: Color32 = Color32::from_rgb(35, 36, 40);
const GRID_LINE: Color32 = Color32::from_rgb(24, 25, 27);
const TWEEN: Color32 = Color32::from_rgb(38, 120, 108);
const KEY_CELL: Color32 = Color32::from_rgb(120, 122, 128);

/// Сетка после раскладки: прямоугольник, отклик, ключ под курсором.
type GridInfo = (Rect, egui::Response, Option<(PartId, u32)>);

/// Действия, которые выполняет App (файловые диалоги).
pub enum TimelineAction {
    ImportSprites,
}

/// Что тащим по таймлайну.
#[derive(Clone, Copy)]
enum Drag {
    Scrub,
    /// Выделенные ключи: исходный кадр захваченного ключа и текущий кадр под курсором.
    Keys { from: u32, to: u32 },
    End,
    OnionBefore,
    OnionAfter,
    Scrollbar { grab: f32 },
}

pub struct Timeline {
    frame_w: f32,
    scroll_x: f32,
    drag: Option<Drag>,
    /// Ключ, для которого открыто контекстное меню.
    menu_key: Option<(PartId, u32)>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { frame_w: BASE_FRAME_W, scroll_x: 0.0, drag: None, menu_key: None }
    }
}

/// Геометрия сетки: экранная X кадра с учётом прокрутки.
#[derive(Clone, Copy)]
struct Geo {
    left: f32,
    fw: f32,
    scroll: f32,
}

impl Geo {
    fn x(&self, f: i64) -> f32 {
        self.left + f as f32 * self.fw - self.scroll
    }
    fn frame_at(&self, x: f32) -> u32 {
        (((x - self.left + self.scroll) / self.fw).floor().max(0.0) as u32).min(MAX_FRAME)
    }
    /// Ближайшая граница между кадрами.
    fn edge_at(&self, x: f32) -> u32 {
        ((x - self.left + self.scroll) / self.fw).round().max(0.0) as u32
    }
}

impl Timeline {
    pub fn ui(&mut self, ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion, preview: &mut bool) -> Option<TimelineAction> {
        // содержимое всегда занимает всю панель: иначе изменяемая панель
        // подстраивается под содержимое и «уезжает» при каждой перерисовке
        let rest = (ui.max_rect().bottom() - ui.cursor().top()).max(0.0);
        ui.set_min_height(rest);
        self.toolbar(ui, doc, onion, preview);
        ui.add_space(2.0);
        // дальше блоки стыкуются без промежутков — высоты считаются точно до низа панели
        ui.spacing_mut().item_spacing.y = 0.0;

        // в эталоне слои доступны (дерево, привязка, видимость), а сетка кадров — нет
        let si = doc.state;

        // дерево частей; потомки свёрнутых скрыты
        let rows = doc.project.rig.walk_visible();
        let used = si.map_or(1, |si| {
            let st = &doc.project.rig.states[si];
            st.length.max(st.last_key_frame().map_or(0, |f| f + 1)).max(doc.frame + 1)
        });

        // шапка: «Слои» слева, линейка справа
        let opts = RowOptions { indent: true, lock: true, reparent: true };
        let mut acts: Vec<RowAction> = Vec::new();
        let (top, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), RULER_H), Sense::hover());
        let header_rect = Rect::from_min_size(top.min, Vec2::new(NAME_W, RULER_H));
        let ruler = Rect::from_min_max(Pos2::new(top.left() + NAME_W, top.top()), top.max);
        {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(header_rect));
            layer_row::header(&mut child, doc, "Слои", opts, &mut acts);
        }

        let grid_w = ruler.width();
        // прокрутка появляется, только когда кадры не помещаются в ширину
        let fit = (grid_w / self.frame_w).floor() as u32;
        let visible = (used + TAIL).max(fit).min(MAX_FRAME);
        let max_scroll = (visible as f32 * self.frame_w - grid_w).max(0.0);
        self.follow_playhead(doc, grid_w);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);
        let geo = Geo { left: ruler.left(), fw: self.frame_w, scroll: self.scroll_x };

        let ruler_resp = ui.interact(ruler, ui.scope_id().with("tl-ruler"), Sense::click_and_drag());
        if si.is_some() {
            self.draw_ruler(ui, ruler, geo, doc, onion);
        } else {
            ui.painter().rect_filled(ruler, 0.0, theme::PANEL);
            ui.painter().line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0, theme::SEPARATOR));
        }

        // тело: слои + сетка до низа панели, под ним — прибитая полоса с кнопками и прокруткой
        let body_h = (ui.max_rect().bottom() - ui.cursor().top() - FOOTER_H).max(theme::LAYER_H);
        let mut grid_info: Option<GridInfo> = None;
        let out = egui::ScrollArea::vertical()
            .id_salt("tl-body")
            .max_height(body_h)
            .min_scrolled_height(body_h)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                let rows_h = rows.len() as f32 * theme::LAYER_H;
                // сетка тянется до низа, даже если слоёв мало
                let h = rows_h.max(body_h);
                let (content, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
                let names = Rect::from_min_size(content.min, Vec2::new(NAME_W, h));
                let grid = Rect::from_min_max(Pos2::new(content.left() + NAME_W, content.top()), content.max);
                ui.painter().rect_filled(names, 0.0, theme::BG);
                {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(names));
                    child.spacing_mut().item_spacing.y = 0.0;
                    for (id, depth) in &rows {
                        layer_row::row(&mut child, doc, *id, *depth, theme::LAYER_H, opts, &mut acts);
                    }
                }
                // пустое место под слоями — бросить сюда, чтобы вынести часть в корень
                let free = Rect::from_min_max(Pos2::new(names.left(), names.top() + rows_h), names.max);
                if free.height() > 4.0 {
                    let r = ui.interact(free, ui.scope_id().with("tl-root-drop"), Sense::hover());
                    if r.dnd_hover_payload::<PartId>().is_some() {
                        ui.painter().rect_stroke(free.shrink(2.0), 3.0, Stroke::new(1.5, theme::ACCENT), egui::StrokeKind::Inside);
                        ui.painter().text(free.center_top() + Vec2::new(0.0, 14.0), egui::Align2::CENTER_CENTER, "в корень", theme::body(), theme::TEXT_WEAK);
                    }
                    if let Some(src) = r.dnd_release_payload::<PartId>() {
                        acts.push(RowAction::Drop(*src, None));
                    }
                }
                let resp = ui.interact(grid, ui.scope_id().with("tl-grid"), Sense::click_and_drag());
                // рисуем внутри области прокрутки — она обрезает строки, не влезшие по высоте
                let hovered = match si {
                    Some(si) => self.draw_grid(ui, grid, &resp, geo, doc, si, &rows),
                    None => {
                        let p = ui.painter_at(grid);
                        p.rect_filled(grid, 0.0, GRID_BG);
                        let view = ui.clip_rect().intersect(grid);
                        p.text(
                            view.center(),
                            egui::Align2::CENTER_CENTER,
                            "Эталон — базовая поза. Выберите состояние, чтобы анимировать",
                            theme::body(),
                            theme::TEXT_WEAK,
                        );
                        None
                    }
                };
                grid_info = Some((grid, resp, hovered));
            });
        let (grid, grid_resp, hovered_key) = grid_info?;
        let body_view = out.inner_rect;

        // нижняя полоса: кнопки слоёв | прокрутка кадров | масштаб
        let (footer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FOOTER_H), Sense::hover());
        ui.painter().rect_filled(footer, 0.0, theme::PANEL);
        ui.painter().line_segment([footer.left_top(), footer.right_top()], Stroke::new(1.0, theme::SEPARATOR));
        let left = Rect::from_min_size(footer.min, Vec2::new(NAME_W, FOOTER_H));
        let zoom = Rect::from_min_max(Pos2::new(footer.right() - ZOOM_W, footer.top()), footer.max);
        let track = Rect::from_min_max(Pos2::new(ruler.left(), footer.center().y - 5.0), Pos2::new(zoom.left() - 10.0, footer.center().y + 5.0));
        let action = self.footer_buttons(ui, left, doc);
        self.scrollbar(ui, track, visible as f32 * self.frame_w, grid_w, max_scroll);
        self.zoom_controls(ui, zoom);

        if let Some(si) = si {
            let visible_grid = grid.intersect(body_view);
            self.draw_playhead_line(ui, visible_grid.union(ruler), geo, doc, ruler);
            self.wheel(ui, ruler.union(visible_grid), &ruler_resp, &grid_resp, max_scroll);
            self.interact(ui, geo, ruler, &ruler_resp, grid, &grid_resp, doc, si, &rows, hovered_key, onion);
        } else if grid_resp.clicked() {
            // в эталоне клик по строке сетки выбирает часть
            let i = grid_resp.interact_pointer_pos().map(|p| ((p.y - grid.top()) / theme::LAYER_H).floor() as i64);
            match i.and_then(|i| usize::try_from(i).ok()).and_then(|i| rows.get(i)) {
                Some((id, _)) => doc.select_only(Some(*id)),
                None => doc.select_only(None),
            }
        }
        layer_row::apply(ui, doc, acts);
        action
    }

    fn footer_buttons(&self, ui: &mut egui::Ui, rect: Rect, doc: &mut Document) -> Option<TimelineAction> {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        let mut action = None;
        if icons::button(ui, icons::IMAGE, "Импорт PNG как частей").clicked() {
            action = Some(TimelineAction::ImportSprites);
        }
        if icons::button(ui, icons::FOLDER, "Новая группа").clicked() {
            doc.add_group();
        }
        if icons::enabled_button(ui, !doc.selection.is_empty(), icons::TRASH, "Удалить выделенные части (Del)").clicked() {
            doc.delete_selected();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sel = doc.selected;
            if icons::enabled_button(ui, sel.is_some(), icons::CHEVRON_DOWN, "Ниже").clicked() {
                if let Some(id) = sel {
                    doc.checkpoint();
                    doc.project.rig.move_sibling(id, 1);
                }
            }
            if icons::enabled_button(ui, sel.is_some(), icons::CHEVRON_UP, "Выше").clicked() {
                if let Some(id) = sel {
                    doc.checkpoint();
                    doc.project.rig.move_sibling(id, -1);
                }
            }
        });
        action
    }

    fn zoom_controls(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        let mut pct = self.frame_w / BASE_FRAME_W * 100.0;
        if widgets::num_w(ui, &mut pct, "", " %", 1.0, 0, 70.0).on_hover_text("Масштаб кадров (Ctrl+колесо)").changed() {
            self.frame_w = (pct / 100.0 * BASE_FRAME_W).clamp(MIN_FRAME_W, MAX_FRAME_W);
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(40.0);
        ui.add(egui::Slider::new(&mut self.frame_w, MIN_FRAME_W..=MAX_FRAME_W).show_value(false));
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion, preview: &mut bool) {
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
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
                if let Some(si) = doc.state {
                    let mut looped = doc.project.rig.states[si].looped;
                    if icons::toggle(ui, &mut looped, icons::LOOP, "Зациклить воспроизведение").clicked() {
                        doc.checkpoint();
                        doc.project.rig.states[si].looped = looped;
                    }
                }
            });

            ui.separator();
            icons::toggle(ui, &mut onion.enabled, icons::ONION, "Onion skin (O). Скобки на линейке задают диапазон");
            icons::toggle(ui, preview, icons::PREVIEW, "Предпросмотр (P): кадр так, как он будет в экспорте");
            let can_key = doc.state.is_some() && !doc.selection.is_empty();
            if icons::enabled_button(ui, can_key, icons::KEY, "Ключ на выделенные слои (K)").clicked() {
                add_key(doc);
            }

            ui.separator();
            ui.add_enabled_ui(has_state, |ui| {
                // кадры в интерфейсе — с 1
                let mut shown = doc.frame + 1;
                if widgets::int(ui, &mut shown, "", "", 1..=MAX_FRAME + 1, 56.0).on_hover_text("Текущий кадр").changed() {
                    doc.frame = shown - 1;
                    doc.playing = false;
                }
            });
            widgets::int(ui, &mut doc.project.fps, "", " fps", 1..=120, 76.0).on_hover_text("Кадров в секунду");
            let secs = doc.frame as f32 / doc.project.fps.max(1) as f32;
            ui.label(egui::RichText::new(format!("{secs:.2} s")).monospace().color(theme::TEXT_WEAK));
            if let Some(st) = doc.current_state() {
                ui.label(egui::RichText::new(format!("· {} кадр.", st.length)).color(theme::TEXT_WEAK))
                    .on_hover_text("Длина анимации. Конец — синий маркер на линейке, двойной клик по нему — к последнему ключу");
            }

        });
    }

    fn follow_playhead(&mut self, doc: &Document, grid_w: f32) {
        if !doc.playing && !matches!(self.drag, Some(Drag::Scrub)) {
            return;
        }
        let x = doc.frame as f32 * self.frame_w;
        if x < self.scroll_x {
            self.scroll_x = x;
        } else if x + self.frame_w > self.scroll_x + grid_w {
            self.scroll_x = x + self.frame_w - grid_w;
        }
    }

    fn draw_ruler(&self, ui: &egui::Ui, ruler: Rect, g: Geo, doc: &Document, onion: &Onion) {
        let painter = ui.painter_at(ruler);
        painter.rect_filled(ruler, 0.0, theme::PANEL);
        painter.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0, theme::SEPARATOR));
        let len = doc.length() as i64;
        let (first, last) = (g.frame_at(ruler.left()) as i64, g.frame_at(ruler.right()) as i64 + 1);
        let label_every = if g.fw < 10.0 { 10 } else { 5 };
        for f in first..=last {
            let x = g.x(f);
            // метки как в Animate: 1, 5, 10, 15…
            let n = f + 1;
            let major = n % label_every == 0;
            let h = if major { 7.0 } else { 4.0 };
            painter.line_segment([Pos2::new(x, ruler.bottom() - h), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, Color32::from_gray(90)));
            if major || f == 0 {
                painter.text(Pos2::new(x + g.fw * 0.5, ruler.center().y - 2.0), egui::Align2::CENTER_CENTER, n.to_string(), crate::theme::mono(), theme::TEXT_WEAK);
            }
        }

        // скобки onion skin вокруг бегунка
        if onion.enabled {
            let (ob, oa) = (doc.frame as i64 - onion.before as i64, doc.frame as i64 + onion.after as i64 + 1);
            let span = Rect::from_min_max(Pos2::new(g.x(ob.max(0)), ruler.top() + 2.0), Pos2::new(g.x(oa), ruler.bottom() - 2.0));
            painter.rect_filled(span, 2.0, Color32::from_rgba_unmultiplied(80, 160, 200, 28));
            if ob >= 0 {
                bracket(&painter, g.x(ob), ruler, true, ONION_BEFORE);
            }
            bracket(&painter, g.x(oa), ruler, false, ONION_AFTER);
        }

        // маркер конца анимации
        let ex = g.x(len);
        let flag = vec![Pos2::new(ex - 9.0, ruler.top() + 2.0), Pos2::new(ex, ruler.top() + 2.0), Pos2::new(ex, ruler.top() + 15.0), Pos2::new(ex - 9.0, ruler.top() + 11.0)];
        painter.add(egui::Shape::convex_polygon(flag, END_COLOR, Stroke::NONE));
        painter.line_segment([Pos2::new(ex, ruler.top() + 2.0), Pos2::new(ex, ruler.bottom())], Stroke::new(1.5, END_COLOR));

        // головка бегунка
        let px = g.x(doc.frame as i64) + g.fw * 0.5;
        let label = (doc.frame + 1).to_string();
        let w = (label.len() as f32 * 7.5 + 12.0).max(g.fw).max(22.0);
        let head = Rect::from_center_size(Pos2::new(px, ruler.center().y), Vec2::new(w, RULER_H - 6.0));
        painter.rect_filled(head, 4.0, PLAYHEAD);
        painter.text(head.center(), egui::Align2::CENTER_CENTER, label, crate::theme::mono(), Color32::WHITE);
    }

    fn draw_playhead_line(&self, ui: &egui::Ui, area: Rect, g: Geo, doc: &Document, ruler: Rect) {
        let px = g.x(doc.frame as i64) + g.fw * 0.5;
        if px < ruler.left() || px > ruler.right() {
            return;
        }
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tl-playhead"))).with_clip_rect(area);
        p.line_segment([Pos2::new(px, ruler.bottom()), Pos2::new(px, area.bottom())], Stroke::new(1.5, PLAYHEAD));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_grid(&self, ui: &egui::Ui, grid: Rect, resp: &egui::Response, g: Geo, doc: &Document, si: usize, rows: &[(PartId, usize)]) -> Option<(PartId, u32)> {
        let painter = ui.painter_at(grid);
        let st = &doc.project.rig.states[si];
        let len = st.length as i64;
        let (first, last) = (g.frame_at(grid.left()) as i64, g.frame_at(grid.right()) as i64 + 1);
        let pointer = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None }
            .or(resp.interact_pointer_pos())
            .or(resp.hover_pos());
        let mut hovered = None;

        painter.rect_filled(grid, 0.0, GRID_BG);
        // полосы каждые 5 кадров и линии между кадрами
        for f in first..=last {
            let x = g.x(f);
            if (f + 1) % 5 == 0 {
                painter.rect_filled(Rect::from_min_max(Pos2::new(x, grid.top()), Pos2::new(x + g.fw, grid.bottom())), 0.0, GRID_BAND);
            }
            if g.fw >= 8.0 {
                painter.line_segment([Pos2::new(x, grid.top()), Pos2::new(x, grid.bottom())], Stroke::new(1.0, GRID_LINE));
            }
        }

        for (row, (id, _)) in rows.iter().enumerate() {
            let y = grid.top() + row as f32 * theme::LAYER_H;
            let rr = Rect::from_min_size(Pos2::new(grid.left(), y), Vec2::new(grid.width(), theme::LAYER_H));
            if doc.is_selected(*id) {
                painter.rect_filled(rr, 0.0, theme::SELECTION.gamma_multiply(0.45));
            }
            painter.line_segment([rr.left_bottom(), rr.right_bottom()], Stroke::new(1.0, theme::BG));

            // у свёрнутой части — метки ключей скрытых потомков
            let part = &doc.project.rig.parts[*id];
            if part.collapsed && !part.children.is_empty() {
                let mut hidden: Vec<u32> = st
                    .tracks
                    .iter()
                    .filter(|(p, _)| *p != *id && doc.project.rig.is_ancestor(*id, *p))
                    .flat_map(|(_, t)| t.key_frames())
                    .collect();
                hidden.sort_unstable();
                hidden.dedup();
                for f in hidden {
                    let cx = g.x(f as i64) + g.fw * 0.5;
                    painter.rect_filled(Rect::from_center_size(Pos2::new(cx, y + theme::LAYER_H - 7.0), Vec2::new((g.fw - 4.0).max(3.0), 3.0)), 1.0, Color32::from_gray(110));
                }
            }

            let Some(tracks) = st.tracks.get(*id) else { continue };
            let frames = tracks.key_frames();
            let cell = |f: i64| Rect::from_min_max(Pos2::new(g.x(f) + 1.0, y + 3.0), Pos2::new(g.x(f + 1) - 1.0, y + theme::LAYER_H - 3.0));

            // анимация между ключами — заливка, как твин в Animate
            for w in frames.windows(2) {
                let (a, b) = (w[0] as i64, w[1] as i64);
                if b > a + 1 && tracks.easing_at(w[0]) != Some(Easing::Step) {
                    let r = Rect::from_min_max(cell(a + 1).min, cell(b - 1).max);
                    painter.rect_filled(r, 0.0, TWEEN);
                }
            }

            for f in frames {
                let picked = doc.key_selection.contains(&(*id, f));
                let shown = match self.drag {
                    Some(Drag::Keys { from, to }) if picked => (f as i64 + to as i64 - from as i64).max(0),
                    _ => f as i64,
                };
                let c = cell(shown);
                painter.rect_filled(c, 2.0, if picked { theme::ACCENT } else { KEY_CELL });
                let r = (g.fw * 0.28).clamp(2.5, 5.0);
                painter.circle_filled(c.center(), r, Color32::from_gray(15));
                // цвет easing — полоска внизу ячейки
                let e = easing_color(tracks.easing_at(f).unwrap_or_default());
                painter.rect_filled(Rect::from_min_max(Pos2::new(c.left(), c.bottom() - 3.0), c.max), 0.0, e);
                if pointer.is_some_and(|p| c.expand(1.0).contains(p)) {
                    hovered = Some((*id, f));
                }
            }

            if doc.project.rig.parts[*id].locked {
                painter.rect_filled(rr, 0.0, Color32::from_black_alpha(50));
            }
        }

        // кадры за маркером конца затемнены
        let tail = Rect::from_min_max(Pos2::new(g.x(len).max(grid.left()), grid.top()), grid.max);
        painter.rect_filled(tail, 0.0, Color32::from_black_alpha(90));
        painter.line_segment([Pos2::new(g.x(len), grid.top()), Pos2::new(g.x(len), grid.bottom())], Stroke::new(1.5, END_COLOR));
        hovered
    }

    fn scrollbar(&mut self, ui: &egui::Ui, track: Rect, total: f32, view: f32, max_scroll: f32) {
        let painter = ui.painter_at(track);
        painter.rect_filled(track, 5.0, theme::FIELD);
        if max_scroll <= 0.0 {
            // прокручивать нечего — ползунок во всю ширину, неактивный
            painter.rect_filled(track, 5.0, Color32::from_gray(58));
            return;
        }
        let thumb_w = (view / total * track.width()).max(30.0);
        let x = track.left() + self.scroll_x / max_scroll * (track.width() - thumb_w);
        let thumb = Rect::from_min_size(Pos2::new(x, track.top()), Vec2::new(thumb_w, track.height()));
        let resp = ui.interact(track, ui.scope_id().with("tl-hscroll"), Sense::click_and_drag());
        let hot = resp.hovered() || matches!(self.drag, Some(Drag::Scrollbar { .. }));
        painter.rect_filled(thumb, 5.0, if hot { Color32::from_gray(110) } else { Color32::from_gray(80) });

        if resp.drag_started() {
            let p = ui.input(|i| i.pointer.press_origin()).unwrap_or(thumb.center());
            let grab = if thumb.contains(p) { p.x - thumb.left() } else { thumb_w * 0.5 };
            self.drag = Some(Drag::Scrollbar { grab });
        }
        if let (Some(Drag::Scrollbar { grab }), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
            let t = ((p.x - grab - track.left()) / (track.width() - thumb_w)).clamp(0.0, 1.0);
            self.scroll_x = t * max_scroll;
        }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let t = ((p.x - thumb_w * 0.5 - track.left()) / (track.width() - thumb_w)).clamp(0.0, 1.0);
                self.scroll_x = t * max_scroll;
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
    }

    /// Колесо: над линейкой — горизонтальная прокрутка; Shift+колесо — тоже; Ctrl+колесо — масштаб.
    fn wheel(&mut self, ui: &egui::Ui, area: Rect, ruler: &egui::Response, grid: &egui::Response, max_scroll: f32) {
        let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p)) else { return };
        let (delta, mods, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers, i.zoom_delta()));
        // Ctrl+колесо egui превращает в zoom_delta
        if zoom != 1.0 || (mods.command && delta.y != 0.0) {
            let k = if zoom != 1.0 { zoom } else { (delta.y * 0.002).exp() };
            let old = self.frame_w;
            self.frame_w = (self.frame_w * k).clamp(MIN_FRAME_W, MAX_FRAME_W);
            // масштаб относительно курсора
            let rel = p.x - area.left() + self.scroll_x;
            self.scroll_x = (rel * self.frame_w / old - (p.x - area.left())).clamp(0.0, max_scroll.max(0.0) * self.frame_w / old);
        } else if delta != egui::Vec2::ZERO && (mods.shift || delta.x != 0.0 || ruler.hovered()) {
            let d = if delta.x != 0.0 { delta.x } else { delta.y };
            self.scroll_x = (self.scroll_x - d).clamp(0.0, max_scroll);
        }
        let _ = grid;
    }

    #[allow(clippy::too_many_arguments)]
    fn interact(
        &mut self,
        ui: &egui::Ui,
        g: Geo,
        ruler: Rect,
        ruler_resp: &egui::Response,
        grid: Rect,
        grid_resp: &egui::Response,
        doc: &mut Document,
        si: usize,
        rows: &[(PartId, usize)],
        hovered_key: Option<(PartId, u32)>,
        onion: &mut Onion,
    ) {
        let len = doc.project.rig.states[si].length as i64;
        let (ob, oa) = (doc.frame as i64 - onion.before as i64, doc.frame as i64 + onion.after as i64 + 1);
        let ruler_hit = |p: Pos2| -> Option<Drag> {
            if !ruler.contains(p) {
                return None;
            }
            let near = |x: f32| (p.x - x).abs() <= 5.0;
            if near(g.x(len)) {
                Some(Drag::End)
            } else if onion.enabled && ob >= 0 && near(g.x(ob)) {
                Some(Drag::OnionBefore)
            } else if onion.enabled && near(g.x(oa)) {
                Some(Drag::OnionAfter)
            } else {
                None
            }
        };
        if ruler_resp.hover_pos().and_then(ruler_hit).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else if hovered_key.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let row_of = |y: f32| {
            let i = ((y - grid.top()) / theme::LAYER_H).floor();
            (i >= 0.0).then(|| rows.get(i as usize).map(|r| r.0)).flatten()
        };

        // --- линейка: прокрутка, маркер конца, скобки onion ---
        if ruler_resp.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.drag = Some(match origin.and_then(ruler_hit) {
                Some(Drag::End) => {
                    doc.checkpoint();
                    Drag::End
                }
                Some(d) => d,
                None => Drag::Scrub,
            });
        }
        if ruler_resp.clicked() && ruler_resp.interact_pointer_pos().and_then(ruler_hit).is_none() {
            if let Some(p) = ruler_resp.interact_pointer_pos() {
                doc.frame = g.frame_at(p.x);
                doc.playing = false;
            }
        }
        if ruler_resp.double_clicked() && ruler_resp.interact_pointer_pos().and_then(ruler_hit).is_some_and(|d| matches!(d, Drag::End)) {
            if let Some(last) = doc.project.rig.states[si].last_key_frame() {
                doc.checkpoint();
                doc.project.rig.states[si].length = last + 1;
            }
        }

        // --- сетка: ключи, прокрутка кадра ---
        if grid_resp.drag_started_by(egui::PointerButton::Primary) {
            self.drag = match hovered_key {
                Some((id, f)) => {
                    // тянем невыделенный ключ — выделяем только его
                    if !doc.key_selection.contains(&(id, f)) {
                        doc.key_selection.clear();
                        doc.key_selection.insert((id, f));
                    }
                    doc.selected = Some(id);
                    Some(Drag::Keys { from: f, to: f })
                }
                None => Some(Drag::Scrub),
            };
        }

        let pos = ruler_resp.interact_pointer_pos().or(grid_resp.interact_pointer_pos());
        if let (Some(drag), Some(p)) = (&mut self.drag, pos) {
            match drag {
                Drag::Scrub => {
                    doc.frame = g.frame_at(p.x);
                    doc.playing = false;
                }
                Drag::Keys { to, .. } => *to = g.frame_at(p.x),
                Drag::End => {
                    doc.project.rig.states[si].length = g.edge_at(p.x).clamp(1, MAX_FRAME);
                    doc.dirty = true;
                    doc.edits += 1;
                }
                Drag::OnionBefore => onion.before = doc.frame.saturating_sub(g.edge_at(p.x)).min(30),
                Drag::OnionAfter => onion.after = g.edge_at(p.x).saturating_sub(doc.frame + 1).min(30),
                Drag::Scrollbar { .. } => {}
            }
        }

        if ruler_resp.drag_stopped() || grid_resp.drag_stopped() {
            if let Some(Drag::Keys { from, to }) = self.drag {
                if from != to {
                    doc.checkpoint();
                    doc.shift_selected_keys(to as i64 - from as i64);
                    doc.frame = to;
                }
            }
            self.drag = None;
        }

        if grid_resp.clicked() {
            if let Some(p) = grid_resp.interact_pointer_pos() {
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
                    doc.frame = g.frame_at(p.x);
                    doc.playing = false;
                    if let Some(id) = row_of(p.y) {
                        if m.shift || m.command {
                            doc.select_click(id, m.shift, m.command);
                        } else if !doc.is_selected(id) {
                            doc.select_only(Some(id));
                        }
                    }
                }
            }
        }

        if grid_resp.secondary_clicked() {
            self.menu_key = hovered_key;
            // ПКМ по невыделенному ключу — выделить его
            if let Some(k) = hovered_key.filter(|k| !doc.key_selection.contains(k)) {
                doc.key_selection.clear();
                doc.key_selection.insert(k);
            }
            // ПКМ по пустому месту ставит бегунок, чтобы «Вставить» шло туда
            if let (None, Some(p)) = (hovered_key, grid_resp.interact_pointer_pos()) {
                doc.frame = g.frame_at(p.x);
            }
        }
        let menu_key = self.menu_key;
        grid_resp.context_menu(|ui| key_menu(ui, doc, si, menu_key));
    }
}

fn key_menu(ui: &mut egui::Ui, doc: &mut Document, si: usize, menu_key: Option<(PartId, u32)>) {
    let n = doc.key_selection.len();
    if menu_key.is_some() {
        ui.label(if n > 1 { format!("Ключей: {n}") } else { format!("Ключ: кадр {}", menu_key.map_or(0, |k| k.1) + 1) });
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
    if ui.add_enabled(doc.has_key_clipboard(), egui::Button::new(format!("Вставить на кадр {}   Ctrl+V", doc.frame + 1))).clicked() {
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
    let (t, b) = (ruler.top() + 3.0, ruler.bottom() - 3.0);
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
