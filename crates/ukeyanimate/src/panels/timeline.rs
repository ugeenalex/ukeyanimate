//! Таймлайн в духе Animate: слева слои, справа сетка кадров с ключами.
//! Кадры в интерфейсе нумеруются с 1, внутри — с 0.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use uare_ui::shortcuts as sc;
use ukey_core::{Easing, PartId};

use super::fx_panel;
use super::layer_row::{self, RowAction, RowOptions};
use super::viewport::Onion;
use crate::document::{Document, MAX_FRAME};
use crate::i18n::{tf, tr};
use crate::icons;
use crate::textures::TextureCache;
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

/// Сетка после раскладки: прямоугольник, отклик, ключ под курсором.
type GridInfo = (Rect, egui::Response, Option<(PartId, u32)>);

/// Действия, которые выполняет App (файловые диалоги).
pub enum TimelineAction {
    ImportSprites,
    /// Новая маска: выбрать картинку и вложить в неё выделенные слои.
    NewMask,
}

/// Что тащим по таймлайну.
#[derive(Clone, Copy)]
enum Drag {
    Scrub,
    /// Выделенные ключи: исходный кадр захваченного ключа и текущий кадр под курсором.
    Keys {
        from: u32,
        to: u32,
    },
    End,
    OnionBefore,
    OnionAfter,
    Scrollbar {
        grab: f32,
    },
    /// Рамка выделения ключей от точки нажатия (с Shift/Ctrl — добавляет к прежнему выделению).
    Marquee {
        origin: Pos2,
    },
}

pub struct Timeline {
    /// Выделение ключей до начала рамки (для Shift/Ctrl + рамка).
    marquee_base: Vec<(PartId, u32)>,
    frame_w: f32,
    scroll_x: f32,
    drag: Option<Drag>,
    /// Ключ, для которого открыто контекстное меню.
    menu_key: Option<(PartId, u32)>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self { marquee_base: Vec::new(), frame_w: BASE_FRAME_W, scroll_x: 0.0, drag: None, menu_key: None }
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
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        doc: &mut Document,
        tex: &mut TextureCache,
        onion: &mut Onion,
        preview: &mut bool,
        dock: &mut uare_ui::float::Dock,
    ) -> Option<TimelineAction> {
        doc.fx_panel_visible = false;
        // содержимое всегда занимает всю панель: иначе изменяемая панель
        // подстраивается под содержимое и «уезжает» при каждой перерисовке
        let rest = (ui.max_rect().bottom() - ui.cursor().top()).max(0.0);
        ui.set_min_height(rest);
        Self::toolbar(ui, doc, onion, preview, dock);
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
            layer_row::header(&mut child, doc, tr("Слои"), opts, &mut acts);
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
            Self::draw_ruler(ui, ruler, geo, doc, onion);
        } else {
            ui.painter().rect_filled(ruler, 0.0, theme::p().panel);
            ui.painter().line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0, theme::p().separator));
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
                ui.painter().rect_filled(names, 0.0, theme::p().bg);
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
                        ui.painter().rect_stroke(free.shrink(2.0), 3.0, Stroke::new(1.5, theme::p().accent), egui::StrokeKind::Inside);
                        ui.painter().text(
                            free.center_top() + Vec2::new(0.0, 14.0),
                            egui::Align2::CENTER_CENTER,
                            tr("в корень"),
                            theme::body(),
                            theme::p().text_weak,
                        );
                    }
                    if let Some(src) = r.dnd_release_payload::<PartId>() {
                        acts.push(RowAction::Drop(*src, None));
                    }
                }
                let resp = ui.interact(grid, ui.scope_id().with("tl-grid"), Sense::click_and_drag());
                // рисуем внутри области прокрутки — она обрезает строки, не влезшие по высоте
                let hovered = if let Some(si) = si {
                    self.draw_grid(ui, grid, &resp, geo, doc, si, &rows)
                } else {
                    // в эталоне кадров нет — на их месте панель эффектов слоя
                    ui.painter_at(grid).rect_filled(grid, 0.0, theme::p().grid_bg);
                    let view = ui.clip_rect().intersect(grid);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(view));
                    fx_panel::ui(&mut child, view, doc, tex);
                    None
                };
                grid_info = Some((grid, resp, hovered));
            });
        let (grid, grid_resp, hovered_key) = grid_info?;
        let body_view = out.inner_rect;

        // нижняя полоса: кнопки слоёв | прокрутка кадров | масштаб
        let (footer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FOOTER_H), Sense::hover());
        ui.painter().rect_filled(footer, 0.0, theme::p().panel);
        ui.painter().line_segment([footer.left_top(), footer.right_top()], Stroke::new(1.0, theme::p().separator));
        let left = Rect::from_min_size(footer.min, Vec2::new(NAME_W, FOOTER_H));
        let zoom = Rect::from_min_max(Pos2::new(footer.right() - ZOOM_W, footer.top()), footer.max);
        let track = Rect::from_min_max(Pos2::new(ruler.left(), footer.center().y - 5.0), Pos2::new(zoom.left() - 10.0, footer.center().y + 5.0));
        let action = Self::footer_buttons(ui, left, doc);
        self.scrollbar(ui, track, visible as f32 * self.frame_w, grid_w, max_scroll);
        self.zoom_controls(ui, zoom);

        if let Some(si) = si {
            let visible_grid = grid.intersect(body_view);
            Self::draw_playhead_line(ui, visible_grid.union(ruler), geo, doc, ruler);
            self.wheel(ui, ruler.union(visible_grid), &ruler_resp, &grid_resp, max_scroll);
            self.interact(ui, geo, ruler, &ruler_resp, grid, &grid_resp, doc, si, &rows, hovered_key, onion);
        }
        layer_row::apply(ui, doc, acts);
        action
    }

    fn footer_buttons(ui: &mut egui::Ui, rect: Rect, doc: &mut Document) -> Option<TimelineAction> {
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        let mut action = None;
        if icons::button(ui, icons::IMAGE, tr("Импорт… (Ctrl+I)")).clicked() {
            action = Some(TimelineAction::ImportSprites);
        }
        if icons::button(ui, icons::FOLDER, tr("Новая группа")).clicked() {
            doc.add_group();
        }
        if icons::button(ui, icons::MASK, tr("Новая маска: картинка-маска, выделенные слои окажутся внутри")).clicked()
        {
            action = Some(TimelineAction::NewMask);
        }
        if icons::enabled_button(ui, !doc.selection.is_empty(), icons::TRASH, tr("Удалить выделенные части (Del)")).clicked() {
            doc.delete_selected();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sel = doc.selected;
            if icons::enabled_button(ui, sel.is_some(), icons::CHEVRON_DOWN, tr("Ниже")).clicked() {
                if let Some(id) = sel {
                    doc.checkpoint();
                    doc.project.rig.move_sibling(id, 1);
                }
            }
            if icons::enabled_button(ui, sel.is_some(), icons::CHEVRON_UP, tr("Выше")).clicked() {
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
        // масштаб кадров — общий ползунок uare-ui: дорожка, поле и «%» за ним
        let k = 100.0 / BASE_FRAME_W;
        let mut pct = self.frame_w * k;
        let slider = uare_ui::number::Slider::new(&mut pct, MIN_FRAME_W * k..=MAX_FRAME_W * k)
            .unit("%")
            .fixed_decimals(0)
            .width((ui.available_width() - 90.0).max(40.0));
        if ui.add(slider).on_hover_text(tr("Масштаб кадров (Ctrl+колесо)")).changed() {
            self.frame_w = (pct / k).clamp(MIN_FRAME_W, MAX_FRAME_W);
        }
    }

    /// Панель над таймлайном в три зоны: слева onion skin, предпросмотр и ключ; по центру
    /// воспроизведение, текущий кадр и время; справа длина анимации. Частота — в «Настройках проекта».
    fn toolbar(ui: &mut egui::Ui, doc: &mut Document, onion: &mut Onion, preview: &mut bool, dock: &mut uare_ui::float::Dock) {
        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
        let zone = |layout: egui::Layout| egui::UiBuilder::new().max_rect(row).layout(layout);

        let mut left = ui.new_child(zone(egui::Layout::left_to_right(egui::Align::Center)));
        icons::toggle(&mut left, &mut onion.enabled, icons::ONION, tr("Onion skin (O). Скобки на линейке задают диапазон"));
        icons::toggle(&mut left, preview, icons::PREVIEW, tr("Предпросмотр (P): кадр так, как он будет в экспорте"));
        let can_key = doc.state.is_some() && !doc.selection.is_empty();
        if icons::enabled_button(&mut left, can_key, icons::KEY, tr("Ключ на выделенные слои (K)")).clicked() {
            add_key(doc);
        }
        let left_end = left.min_rect().right();

        let mut right = ui.new_child(zone(egui::Layout::right_to_left(egui::Align::Center)));
        uare_ui::float::collapse_button(&mut right, dock);
        right.add_space(4.0);
        if let Some(st) = doc.current_state() {
            right
                .label(egui::RichText::new(tf("{} кадр.", &[&st.length])).color(theme::p().text_weak))
                .on_hover_text(tr("Длина анимации. Конец — синий маркер на линейке, двойной клик по нему — к последнему ключу"));
        }
        let right_start = right.min_rect().left();

        // центр: ширина группы с прошлого кадра, чтобы встать ровно посередине панели
        let id = egui::Id::unique("timeline-center-w");
        let w: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(300.0);
        let x = (row.center().x - w / 2.0).clamp(left_end + 12.0, (right_start - 12.0 - w).max(left_end + 12.0));
        let center_rect = egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w + 40.0, row.height()));
        let mut center = ui.new_child(egui::UiBuilder::new().max_rect(center_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let has_state = doc.state.is_some();
        center.add_enabled_ui(has_state, |ui| {
            if icons::button(ui, icons::FIRST, tr("В начало (Home)")).clicked() {
                doc.frame = 0;
            }
            if icons::button(ui, icons::PREV, tr("Кадр назад (←)")).clicked() {
                doc.set_frame(doc.frame as i64 - 1);
            }
            let (src, hint) = if doc.playing { (icons::PAUSE, tr("Пауза (Enter)")) } else { (icons::PLAY, tr("Воспроизвести (Enter)")) };
            if icons::button(ui, src, hint).clicked() {
                doc.toggle_play();
            }
            if icons::button(ui, icons::NEXT, tr("Кадр вперёд (→)")).clicked() {
                doc.set_frame(doc.frame as i64 + 1);
            }
            if icons::button(ui, icons::LAST, tr("К концу анимации (End)")).clicked() {
                doc.frame = doc.length().saturating_sub(1);
            }
            if let Some(si) = doc.state {
                let mut looped = doc.project.rig.states[si].looped;
                if icons::toggle(ui, &mut looped, icons::LOOP, tr("Зациклить воспроизведение")).clicked() {
                    doc.checkpoint();
                    doc.project.rig.states[si].looped = looped;
                }
            }
            ui.add_space(8.0);
            // кадры в интерфейсе — с 1
            let mut shown = doc.frame + 1;
            if widgets::int(ui, &mut shown, "", "", 1..=MAX_FRAME + 1, 56.0).on_hover_text(tr("Текущий кадр")).changed() {
                doc.frame = shown - 1;
                doc.playing = false;
            }
            let secs = doc.frame as f32 / doc.project.fps.max(1) as f32;
            ui.label(egui::RichText::new(format!("{secs:.2} s")).monospace().color(theme::p().text_weak))
                .on_hover_text(tf("Время от начала при {} fps", &[&doc.project.fps]));
        });
        let used = center.min_rect().width();
        if (used - w).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }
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

    fn draw_ruler(ui: &egui::Ui, ruler: Rect, g: Geo, doc: &Document, onion: &Onion) {
        let painter = ui.painter_at(ruler);
        painter.rect_filled(ruler, 0.0, theme::p().panel);
        painter.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0, theme::p().separator));
        let len = doc.length() as i64;
        let (first, last) = (g.frame_at(ruler.left()) as i64, g.frame_at(ruler.right()) as i64 + 1);
        let label_every = if g.fw < 10.0 { 10 } else { 5 };
        for f in first..=last {
            let x = g.x(f);
            // метки как в Animate: 1, 5, 10, 15…
            let n = f + 1;
            let major = n % label_every == 0;
            let h = if major { 7.0 } else { 4.0 };
            painter.line_segment([Pos2::new(x, ruler.bottom() - h), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, theme::p().tick));
            if major || f == 0 {
                painter.text(
                    Pos2::new(x + g.fw * 0.5, ruler.center().y - 2.0),
                    egui::Align2::CENTER_CENTER,
                    n.to_string(),
                    crate::theme::mono(),
                    theme::p().text_weak,
                );
            }
        }

        // скобки onion skin вокруг бегунка
        if onion.enabled {
            let (ob, oa) = (doc.frame as i64 - onion.before as i64, doc.frame as i64 + onion.after as i64 + 1);
            let span = Rect::from_min_max(Pos2::new(g.x(ob.max(0)), ruler.top() + 2.0), Pos2::new(g.x(oa), ruler.bottom() - 2.0));
            painter.rect_filled(span, 2.0, Color32::from_rgba_unmultiplied(80, 160, 200, 28));
            if ob >= 0 {
                bracket(&painter, g.x(ob), ruler, true, theme::ONION_BEFORE);
            }
            bracket(&painter, g.x(oa), ruler, false, theme::ONION_AFTER);
        }

        // маркер конца анимации
        let ex = g.x(len);
        let flag = vec![
            Pos2::new(ex - 9.0, ruler.top() + 2.0),
            Pos2::new(ex, ruler.top() + 2.0),
            Pos2::new(ex, ruler.top() + 15.0),
            Pos2::new(ex - 9.0, ruler.top() + 11.0),
        ];
        painter.add(egui::Shape::convex_polygon(flag, theme::END_MARKER, Stroke::NONE));
        painter.line_segment([Pos2::new(ex, ruler.top() + 2.0), Pos2::new(ex, ruler.bottom())], Stroke::new(1.5, theme::END_MARKER));

        // головка бегунка
        let px = g.x(doc.frame as i64) + g.fw * 0.5;
        let label = (doc.frame + 1).to_string();
        let w = (label.len() as f32 * 7.5 + 12.0).max(g.fw).max(22.0);
        let head = Rect::from_center_size(Pos2::new(px, ruler.center().y), Vec2::new(w, RULER_H - 6.0));
        painter.rect_filled(head, 4.0, theme::PLAYHEAD);
        painter.text(head.center(), egui::Align2::CENTER_CENTER, label, crate::theme::mono(), Color32::WHITE);
    }

    fn draw_playhead_line(ui: &egui::Ui, area: Rect, g: Geo, doc: &Document, ruler: Rect) {
        let px = g.x(doc.frame as i64) + g.fw * 0.5;
        if px < ruler.left() || px > ruler.right() {
            return;
        }
        // в слое самой панели таймлайна, после сетки и ключей: панели теперь плавающие, и
        // отдельный фоновый слой оказывался под ними — линию не было видно
        let p = ui.painter().with_clip_rect(area);
        p.line_segment([Pos2::new(px, ruler.bottom()), Pos2::new(px, area.bottom())], Stroke::new(1.5, theme::PLAYHEAD));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_grid(
        &self,
        ui: &egui::Ui,
        grid: Rect,
        resp: &egui::Response,
        g: Geo,
        doc: &Document,
        si: usize,
        rows: &[(PartId, usize)],
    ) -> Option<(PartId, u32)> {
        let painter = ui.painter_at(grid);
        let st = &doc.project.rig.states[si];
        let len = st.length as i64;
        let (first, last) = (g.frame_at(grid.left()) as i64, g.frame_at(grid.right()) as i64 + 1);
        let pointer = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()) } else { None }.or(resp.interact_pointer_pos()).or(resp.hover_pos());
        let mut hovered = None;

        painter.rect_filled(grid, 0.0, theme::p().grid_bg);
        // полосы каждые 5 кадров и линии между кадрами
        for f in first..=last {
            let x = g.x(f);
            if (f + 1) % 5 == 0 {
                painter.rect_filled(Rect::from_min_max(Pos2::new(x, grid.top()), Pos2::new(x + g.fw, grid.bottom())), 0.0, theme::p().grid_band);
            }
            if g.fw >= 8.0 {
                painter.line_segment([Pos2::new(x, grid.top()), Pos2::new(x, grid.bottom())], Stroke::new(1.0, theme::p().grid_line));
            }
        }

        for (row, (id, _)) in rows.iter().enumerate() {
            let y = grid.top() + row as f32 * theme::LAYER_H;
            let rr = Rect::from_min_size(Pos2::new(grid.left(), y), Vec2::new(grid.width(), theme::LAYER_H));
            if doc.is_selected(*id) {
                // та же «таблетка», что у строки слоя слева
                painter.rect_filled(uare_ui::widgets::row_pill(rr), uare_ui::theme::RADIUS, theme::p().selection.gamma_multiply(0.45));
            }
            painter.line_segment([rr.left_bottom(), rr.right_bottom()], Stroke::new(1.0, theme::p().bg));

            // у свёрнутой части — метки ключей скрытых потомков
            let part = &doc.project.rig.parts[*id];
            if part.collapsed && !part.children.is_empty() {
                let mut hidden: Vec<u32> =
                    st.tracks.iter().filter(|(p, _)| *p != *id && doc.project.rig.is_ancestor(*id, *p)).flat_map(|(_, t)| t.key_frames()).collect();
                hidden.sort_unstable();
                hidden.dedup();
                for f in hidden {
                    let cx = g.x(f as i64) + g.fw * 0.5;
                    painter.rect_filled(
                        Rect::from_center_size(Pos2::new(cx, y + theme::LAYER_H - 7.0), Vec2::new((g.fw - 4.0).max(3.0), 3.0)),
                        1.0,
                        theme::p().hold_bar,
                    );
                }
            }

            let Some(tracks) = st.tracks.get(*id) else { continue };
            let frames = tracks.key_frames();
            let key = |f: i64| key_rect(g, f, y);
            let rounding = key(0).width().min(key(0).height()) * 0.22;

            // анимация между ключами — скруглённая полоса от ключа до ключа, как твин в Animate
            for w in frames.windows(2) {
                let (a, b) = (w[0] as i64, w[1] as i64);
                if b > a + 1 && tracks.easing_at(w[0]) != Some(Easing::Step) {
                    let (ka, kb) = (key(a), key(b));
                    let r = Rect::from_min_max(Pos2::new(ka.right() + KEY_GAP, ka.top()), Pos2::new(kb.left() - KEY_GAP, kb.bottom()));
                    if r.width() > 0.0 {
                        painter.rect_filled(r, rounding, theme::p().tween);
                    }
                }
            }

            for f in frames {
                let picked = doc.key_selection.contains(&(*id, f));
                let shown = match self.drag {
                    Some(Drag::Keys { from, to }) if picked => (f as i64 + to as i64 - from as i64).max(0),
                    _ => f as i64,
                };
                let c = key(shown);
                let (fill, dot) = if picked { (theme::p().accent, Color32::WHITE) } else { (theme::p().key_cell, theme::p().key_dot) };
                painter.rect_filled(c, rounding, fill);
                let r = (c.width().min(c.height()) * 0.26).clamp(2.5, 6.5);
                easing_glyph(&painter, c.center(), r, tracks.easing_at(f).unwrap_or_default(), dot);
                if pointer.is_some_and(|p| c.expand(1.0).contains(p)) {
                    hovered = Some((*id, f));
                }
            }

            if doc.project.rig.parts[*id].locked {
                painter.rect_filled(rr, 0.0, Color32::from_black_alpha(if theme::is_light() { 20 } else { 50 }));
            }
        }

        if let (Some(Drag::Marquee { origin, .. }), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
            let area = Rect::from_two_pos(origin, p);
            painter.rect_filled(area, 2.0, theme::p().accent.gamma_multiply(0.15));
            painter.rect_stroke(area, 2.0, Stroke::new(1.0, theme::p().accent), egui::StrokeKind::Inside);
        }

        // кадры за маркером конца затемнены
        let tail = Rect::from_min_max(Pos2::new(g.x(len).max(grid.left()), grid.top()), grid.max);
        painter.rect_filled(tail, 0.0, Color32::from_black_alpha(if theme::is_light() { 28 } else { 90 }));
        painter.line_segment([Pos2::new(g.x(len), grid.top()), Pos2::new(g.x(len), grid.bottom())], Stroke::new(1.5, theme::END_MARKER));

        // подсказка: какой easing у ключа под курсором
        if let (Some((id, f)), None) = (hovered, self.drag) {
            if let Some(e) = st.tracks.get(id).and_then(|t| t.easing_at(f)) {
                resp.clone().on_hover_text_at_pointer(tf("Easing: {}", &[&e.label()]));
            }
        }
        hovered
    }

    fn scrollbar(&mut self, ui: &egui::Ui, track: Rect, total: f32, view: f32, max_scroll: f32) {
        let painter = ui.painter_at(track);
        painter.rect_filled(track, 5.0, theme::p().field);
        if max_scroll <= 0.0 {
            // прокручивать нечего — ползунок во всю ширину, неактивный
            painter.rect_filled(track, 5.0, theme::p().scroll_track);
            return;
        }
        let thumb_w = (view / total * track.width()).max(30.0);
        let x = track.left() + self.scroll_x / max_scroll * (track.width() - thumb_w);
        let thumb = Rect::from_min_size(Pos2::new(x, track.top()), Vec2::new(thumb_w, track.height()));
        let resp = ui.interact(track, ui.scope_id().with("tl-hscroll"), Sense::click_and_drag());
        let hot = resp.hovered() || matches!(self.drag, Some(Drag::Scrollbar { .. }));
        painter.rect_filled(thumb, 5.0, if hot { theme::p().scroll_thumb_hot } else { theme::p().scroll_thumb });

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
                // с пустого места — рамка выделения ключей (бегунок двигают по линейке)
                None => {
                    let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
                    let m = ui.input(|i| i.modifiers);
                    self.marquee_base = if m.shift || m.command { doc.key_selection.iter().copied().collect() } else { Vec::new() };
                    Some(Drag::Marquee { origin })
                }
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
                    doc.touch();
                }
                Drag::OnionBefore => onion.before = doc.frame.saturating_sub(g.edge_at(p.x)).min(30),
                Drag::OnionAfter => onion.after = g.edge_at(p.x).saturating_sub(doc.frame + 1).min(30),
                Drag::Scrollbar { .. } => {}
                Drag::Marquee { origin, .. } => {
                    let area = Rect::from_two_pos(*origin, p);
                    let st = &doc.project.rig.states[si];
                    let mut sel: std::collections::BTreeSet<(PartId, u32)> = self.marquee_base.iter().copied().collect();
                    for (row, (id, _)) in rows.iter().enumerate() {
                        let y = grid.top() + row as f32 * theme::LAYER_H;
                        let Some(t) = st.tracks.get(*id) else { continue };
                        sel.extend(t.key_frames().into_iter().filter(|f| key_rect(g, *f as i64, y).intersects(area)).map(|f| (*id, f)));
                    }
                    doc.key_selection = sel.into_iter().collect();
                }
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
            if let Some(Drag::Marquee { .. }) = self.drag {
                // слои с выделенными ключами — выделены и в дереве
                let mut parts: Vec<PartId> = doc.key_selection.iter().map(|(p, _)| *p).collect();
                parts.sort_unstable();
                parts.dedup();
                if !parts.is_empty() {
                    doc.select_only(parts.first().copied());
                    doc.selection = parts;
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

use crate::widgets::menu::{self, Mark};

fn key_menu(ui: &mut egui::Ui, doc: &mut Document, si: usize, menu_key: Option<(PartId, u32)>) {
    ui.set_min_width(crate::widgets::menu::MENU_W * 0.8);
    let n = doc.key_selection.len();
    if menu_key.is_some() {
        ui.label(if n > 1 { tf("Ключей: {}", &[&n]) } else { tf("Ключ: кадр {}", &[&(menu_key.map_or(0, |k| k.1) + 1)]) });
        ui.separator();
        // easing общий для всех выделенных, если совпадает
        let st = &doc.project.rig.states[si];
        let easings: Vec<Option<Easing>> = doc.key_selection.iter().map(|(p, f)| st.tracks.get(*p).and_then(|t| t.easing_at(*f))).collect();
        let current = easings.first().copied().flatten().filter(|e| easings.iter().all(|x| *x == Some(*e)));
        for e in Easing::ALL {
            if menu::row(ui, true, Mark::Radio(current == Some(e)), e.label(), "").clicked() {
                doc.checkpoint();
                let keys: Vec<(PartId, u32)> = doc.key_selection.iter().copied().collect();
                for (p, f) in keys {
                    doc.project.rig.states[si].tracks_mut(p).set_easing(f, e);
                }
                ui.close();
            }
        }
        ui.separator();
        if menu::row(ui, true, Mark::Space, tr("Копировать"), &sc::COPY.label()).clicked() {
            doc.copy_keys();
            ui.close();
        }
    }
    if menu::row(ui, doc.has_key_clipboard(), Mark::Space, &tf("Вставить на кадр {}", &[&(doc.frame + 1)]), &sc::PASTE.label()).clicked() {
        doc.paste_keys();
        ui.close();
    }
    if menu_key.is_some() && menu::row(ui, true, Mark::Space, tr("Удалить"), &sc::DELETE.label()).clicked() {
        doc.delete_keys();
        ui.close();
    }
}

/// Скобка onion skin: `[` слева или `]` справа.
/// Значок easing внутри ключа, как в After Effects: Linear — круг, Ease In — треугольник вправо,
/// Ease Out — треугольник влево, Ease In-Out — ромб, Step — квадрат.
fn easing_glyph(painter: &egui::Painter, c: Pos2, r: f32, e: Easing, color: Color32) {
    let p = |x: f32, y: f32| Pos2::new(c.x + x * r, c.y + y * r);
    let poly = |pts: Vec<Pos2>| painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    match e {
        Easing::Linear => {
            painter.circle_filled(c, r, color);
        }
        Easing::EaseIn => {
            poly(vec![p(-0.75, -1.0), p(1.0, 0.0), p(-0.75, 1.0)]);
        }
        Easing::EaseOut => {
            poly(vec![p(0.75, -1.0), p(0.75, 1.0), p(-1.0, 0.0)]);
        }
        Easing::EaseInOut => {
            poly(vec![p(0.0, -1.15), p(1.15, 0.0), p(0.0, 1.15), p(-1.15, 0.0)]);
        }
        Easing::Step => {
            painter.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.7)), 1.0, color);
        }
    }
}

/// Зазор между ключом и полосой анимации.
const KEY_GAP: f32 = 2.0;

/// Ключ в ячейке кадра: во всю высоту строки (с отступами), шириной в кадр,
/// но не шире высоты — при крупном масштабе ключ становится квадратом по центру кадра.
fn key_rect(g: Geo, f: i64, row_top: f32) -> Rect {
    // ключ ниже строки — между слоями остаётся воздух
    let pad = 7.0;
    let h = theme::LAYER_H - pad * 2.0;
    let w = (g.fw - 2.0).min(h).max(2.0);
    let cx = g.x(f) + g.fw * 0.5;
    Rect::from_center_size(Pos2::new(cx, row_top + theme::LAYER_H * 0.5), Vec2::new(w, h))
}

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
