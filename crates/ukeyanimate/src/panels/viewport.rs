use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke};
use glam::{Affine2, Vec2};
use ukey_core::{DrawItem, PartId, Transform};

use crate::document::Document;
use crate::textures::TextureCache;
use crate::util::{tint, to_glam};

pub struct Onion {
    pub enabled: bool,
    pub before: u32,
    pub after: u32,
}

impl Default for Onion {
    fn default() -> Self {
        Self { enabled: true, before: 2, after: 2 }
    }
}

const ACCENT: Color32 = Color32::from_rgb(255, 200, 60);
const HANDLE: f32 = 5.0;
/// Зона вращения — за углами рамки, в экранных точках.
const ROTATE_ZONE: f32 = 22.0;

/// Что захвачено мышью.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Move,
    Rotate,
    /// Масштаб вокруг pivot: какие оси меняются.
    Scale { x: bool, y: bool },
    Pivot,
}

struct Gesture {
    part: PartId,
    grab: Grab,
    start: Transform,
    parent_inv: Affine2,
    pivot_world: Vec2,
    ptr_start: Vec2,
}

pub struct Viewport {
    /// Сдвиг мирового (0,0) от центра области, в экранных точках.
    pan: Vec2,
    zoom: f32,
    gesture: Option<Gesture>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self { pan: Vec2::new(0.0, 80.0), zoom: 1.0, gesture: None }
    }
}

/// Рамка выбранной части на экране.
struct Frame {
    part: PartId,
    /// Экран ← пиксели изображения.
    m: Affine2,
    size: Vec2,
    pivot: Vec2,
}

impl Frame {
    fn img_to_screen(&self, p: Vec2) -> Pos2 {
        to_pos(self.m.transform_point2(p))
    }

    /// Ручки масштаба: (точка в пикселях изображения, ось X, ось Y).
    fn handles(&self) -> [(Vec2, bool, bool); 8] {
        let (w, h) = (self.size.x, self.size.y);
        [
            (Vec2::new(0.0, 0.0), true, true),
            (Vec2::new(w, 0.0), true, true),
            (Vec2::new(w, h), true, true),
            (Vec2::new(0.0, h), true, true),
            (Vec2::new(w * 0.5, 0.0), false, true),
            (Vec2::new(w, h * 0.5), true, false),
            (Vec2::new(w * 0.5, h), false, true),
            (Vec2::new(0.0, h * 0.5), true, false),
        ]
    }

    fn hit(&self, p: Pos2) -> Option<Grab> {
        if (self.img_to_screen(self.pivot) - p).length() <= HANDLE + 3.0 {
            return Some(Grab::Pivot);
        }
        if self.size == Vec2::ZERO {
            return None;
        }
        for (h, x, y) in self.handles() {
            if (self.img_to_screen(h) - p).length() <= HANDLE + 3.0 {
                return Some(Grab::Scale { x, y });
            }
        }
        let inside = self.contains(p);
        let corners = [Vec2::ZERO, Vec2::new(self.size.x, 0.0), self.size, Vec2::new(0.0, self.size.y)];
        if !inside && corners.iter().any(|c| (self.img_to_screen(*c) - p).length() <= ROTATE_ZONE) {
            return Some(Grab::Rotate);
        }
        inside.then_some(Grab::Move)
    }

    fn contains(&self, p: Pos2) -> bool {
        let l = self.m.inverse().transform_point2(Vec2::new(p.x, p.y));
        l.x >= 0.0 && l.y >= 0.0 && l.x <= self.size.x && l.y <= self.size.y
    }
}

fn cursor_for(g: Grab) -> CursorIcon {
    match g {
        Grab::Move => CursorIcon::Move,
        Grab::Rotate => CursorIcon::Alias,
        Grab::Pivot => CursorIcon::Crosshair,
        Grab::Scale { x: true, y: true } => CursorIcon::ResizeNwSe,
        Grab::Scale { x: true, .. } => CursorIcon::ResizeHorizontal,
        Grab::Scale { .. } => CursorIcon::ResizeVertical,
    }
}

impl Viewport {
    pub fn reset_camera(&mut self) {
        *self = Self::default();
    }

    fn view(&self, rect: Rect) -> Affine2 {
        let c = to_glam(rect.center().to_vec2()) + self.pan;
        Affine2::from_translation(c) * Affine2::from_scale(Vec2::splat(self.zoom))
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, onion: &Onion) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_gray(30));

        self.handle_camera(ui, &resp, rect);
        let view = self.view(rect);
        draw_canvas(&painter, doc, view);

        let ctx = ui.ctx().clone();
        let dir = doc.dir().map(|p| p.to_path_buf());
        let rig = &doc.project.rig;
        let state = doc.current_state();

        // onion skin: предыдущие кадры красным, следующие зелёным
        if onion.enabled && doc.state.is_some() && !doc.playing {
            let len = doc.length() as i64;
            let wrap = state.is_some_and(|s| s.looped) && doc.frame < doc.length();
            let mut ghost = |offset: i64, rgb: (u8, u8, u8), alpha: f32| {
                let f = doc.frame as i64 + offset;
                let f = if wrap { f.rem_euclid(len) } else { f };
                if f < 0 || f == doc.frame as i64 {
                    return;
                }
                let items = rig.evaluate(state, f as f32);
                draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, tint(rgb.0, rgb.1, rgb.2, alpha));
            };
            for k in (1..=onion.before as i64).rev() {
                ghost(-k, (255, 90, 90), 0.4 / k as f32);
            }
            for k in (1..=onion.after as i64).rev() {
                ghost(k, (90, 255, 140), 0.4 / k as f32);
            }
        }

        let items = rig.evaluate(state, doc.frame as f32);
        draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, Color32::WHITE);

        let frame = self.selection_frame(doc, tex, &ctx, view);
        if let Some(f) = &frame {
            draw_gizmo(&painter, f);
        }

        self.handle_edit(ui, &resp, doc, tex, view, frame.as_ref());

        // кнопка сброса камеры в углу вьюпорта
        let btn = Rect::from_min_size(rect.right_top() + egui::vec2(-34.0, 6.0), egui::vec2(28.0, 26.0));
        let home = ui.put(btn, egui::Button::image(crate::icons::image(crate::icons::HOME, ui))).on_hover_text("Сбросить камеру");
        if home.clicked() {
            self.reset_camera();
        }

        painter.text(
            rect.left_bottom() + egui::vec2(8.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            format!(
                "{:.0}%   рамка — двигать · ручки — масштаб (Shift — пропорц.) · за углами — вращение (Ctrl — 15°) · точка — центр вращения · СКМ/Пробел — камера",
                self.zoom * 100.0
            ),
            egui::FontId::proportional(12.0),
            Color32::from_gray(140),
        );
    }

    fn selection_frame(&self, doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, view: Affine2) -> Option<Frame> {
        let rig = &doc.project.rig;
        let id = doc.selected.filter(|id| rig.parts.contains_key(*id))?;
        let state = doc.current_state();
        let world = rig.world(id, state, doc.frame as f32);
        let size = rig.sprite_of(id, state).and_then(|k| tex.size(ctx, doc.dir(), k)).unwrap_or(Vec2::ZERO);
        Some(Frame { part: id, m: view * world, size, pivot: rig.parts[id].pivot })
    }

    fn handle_camera(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect) {
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        if resp.dragged_by(egui::PointerButton::Middle) || (space && resp.dragged_by(egui::PointerButton::Primary)) {
            self.pan += to_glam(resp.drag_delta());
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let old = self.zoom;
                self.zoom = (self.zoom * (scroll * 0.0015).exp()).clamp(0.05, 32.0);
                // зум относительно курсора
                if let Some(p) = resp.hover_pos() {
                    let c = to_glam(rect.center().to_vec2());
                    let cursor = to_glam(p.to_vec2()) - c;
                    self.pan = cursor - (cursor - self.pan) * (self.zoom / old);
                }
            }
        }
    }

    fn handle_edit(&mut self, ui: &egui::Ui, resp: &egui::Response, doc: &mut Document, tex: &mut TextureCache, view: Affine2, frame: Option<&Frame>) {
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let inv_view = view.inverse();
        let ptr_world = |p: Pos2| inv_view.transform_point2(Vec2::new(p.x, p.y));

        // курсор над ручками
        if self.gesture.is_none() && !space {
            if let (Some(p), Some(f)) = (resp.hover_pos(), frame) {
                if let Some(g) = f.hit(p) {
                    ui.ctx().set_cursor_icon(cursor_for(g));
                }
            }
        }

        if resp.clicked() && !space {
            if let Some(p) = resp.interact_pointer_pos() {
                // клик по ручке выбранной части не сбрасывает выделение
                if frame.and_then(|f| f.hit(p)).is_none_or(|g| g == Grab::Move) {
                    doc.selected = pick(doc, tex, ui.ctx(), ptr_world(p));
                }
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) && !space {
            // точка нажатия, а не позиция после порога начала драга — иначе часть «отстаёт» от курсора
            let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if let Some(p) = origin {
                let w = ptr_world(p);
                // ручки выбранной части важнее того, что под курсором
                let target = match frame.and_then(|f| f.hit(p).map(|g| (f.part, g))) {
                    Some(hit) => Some(hit),
                    None => pick(doc, tex, ui.ctx(), w).map(|id| (id, Grab::Move)),
                };
                if let Some((id, grab)) = target {
                    let grab = if grab == Grab::Move && ui.input(|i| i.modifiers.shift) { Grab::Rotate } else { grab };
                    doc.selected = Some(id);
                    doc.checkpoint();
                    let rig = &doc.project.rig;
                    let state = doc.current_state();
                    let f = doc.frame as f32;
                    let world = rig.world(id, state, f);
                    self.gesture = Some(Gesture {
                        part: id,
                        grab,
                        start: rig.local(id, state, f),
                        parent_inv: rig.parent_world(id, state, f).inverse(),
                        pivot_world: world.transform_point2(rig.parts[id].pivot),
                        ptr_start: w,
                    });
                }
            }
        }

        if let Some(g) = &self.gesture {
            ui.ctx().set_cursor_icon(cursor_for(g.grab));
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.ctrl));
                    apply_gesture(doc, g, ptr_world(p), shift, ctrl);
                }
            }
            if resp.drag_stopped() {
                self.gesture = None;
            }
        }
    }
}

fn apply_gesture(doc: &mut Document, g: &Gesture, w: Vec2, shift: bool, ctrl: bool) {
    let mut t = g.start;
    match g.grab {
        Grab::Move => t.pos = g.start.pos + g.parent_inv.transform_vector2(w - g.ptr_start),
        Grab::Rotate => {
            let a0 = (g.ptr_start - g.pivot_world).to_angle();
            let a1 = (w - g.pivot_world).to_angle();
            let mut d = a1 - a0;
            if ctrl {
                let snap = 15f32.to_radians();
                d = (d / snap).round() * snap;
            }
            t.rot = g.start.rot + d;
        }
        Grab::Scale { x, y } => {
            // курсор в пространстве части до масштаба: R⁻¹·(P⁻¹·w − pos); масштаб вокруг pivot
            let unrot = Affine2::from_angle(-g.start.rot);
            let to_local = |p: Vec2| unrot.transform_vector2(g.parent_inv.transform_point2(p) - g.start.pos);
            let (u0, u1) = (to_local(g.ptr_start), to_local(w));
            let ratio = |a: f32, b: f32| if a.abs() < 1e-3 { 1.0 } else { b / a };
            let mut k = Vec2::new(if x { ratio(u0.x, u1.x) } else { 1.0 }, if y { ratio(u0.y, u1.y) } else { 1.0 });
            if shift {
                let m = match (x, y) {
                    (true, true) => (k.x + k.y) * 0.5,
                    (true, false) => k.x,
                    _ => k.y,
                };
                k = Vec2::splat(m);
            }
            t.scale = g.start.scale * k;
        }
        Grab::Pivot => {
            // новая точка вращения в пикселях изображения на текущем кадре
            let rig = &doc.project.rig;
            let world = rig.world(g.part, doc.current_state(), doc.frame as f32);
            let p = world.inverse().transform_point2(w);
            let p = if ctrl { p.round() } else { p };
            doc.set_pivot(g.part, p);
            return;
        }
    }
    doc.write_local(g.part, t);
}

/// Верхняя часть под курсором (по прямоугольнику спрайта).
fn pick(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, w: Vec2) -> Option<PartId> {
    let rig = &doc.project.rig;
    let dir = doc.dir();
    let items = rig.evaluate(doc.current_state(), doc.frame as f32);
    items.iter().rev().find_map(|it| {
        let size = tex.size(ctx, dir, it.sprite)?;
        let local = it.world.inverse().transform_point2(w);
        (local.x >= 0.0 && local.y >= 0.0 && local.x <= size.x && local.y <= size.y).then_some(it.part)
    })
}

fn to_pos(v: Vec2) -> Pos2 {
    Pos2::new(v.x, v.y)
}

/// Холст экспорта: светлый прямоугольник с размером и крестик в начале координат.
fn draw_canvas(painter: &egui::Painter, doc: &Document, view: Affine2) {
    let c = doc.project.canvas;
    let min = to_pos(view.transform_point2(c.world_min()));
    let max = to_pos(view.transform_point2(c.world_min() + c.size()));
    let r = Rect::from_min_max(min, max);
    let active = doc.project.export_canvas;
    painter.rect_filled(r, 0.0, Color32::from_gray(if active { 46 } else { 36 }));
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(if active { 110 } else { 70 })), egui::StrokeKind::Outside);
    painter.text(
        r.left_top() + egui::vec2(0.0, -4.0),
        egui::Align2::LEFT_BOTTOM,
        format!("холст {}×{}{}", c.width, c.height, if active { "" } else { " (экспорт по содержимому)" }),
        egui::FontId::proportional(11.0),
        Color32::from_gray(130),
    );
    let o = to_pos(view.transform_point2(Vec2::ZERO));
    let s = Stroke::new(1.0, Color32::from_gray(110));
    painter.line_segment([o - egui::vec2(8.0, 0.0), o + egui::vec2(8.0, 0.0)], s);
    painter.line_segment([o - egui::vec2(0.0, 8.0), o + egui::vec2(0.0, 8.0)], s);
}

fn draw_gizmo(painter: &egui::Painter, f: &Frame) {
    let stroke = Stroke::new(1.5, ACCENT);
    if f.size != Vec2::ZERO {
        let pts = [Vec2::ZERO, Vec2::new(f.size.x, 0.0), f.size, Vec2::new(0.0, f.size.y)].map(|p| f.img_to_screen(p));
        painter.add(Shape::closed_line(pts.to_vec(), stroke));
        for (h, _, _) in f.handles() {
            let c = f.img_to_screen(h);
            painter.rect(Rect::from_center_size(c, egui::vec2(HANDLE * 2.0, HANDLE * 2.0)), 1.0, Color32::from_gray(25), stroke, egui::StrokeKind::Middle);
        }
    }
    let pivot = f.img_to_screen(f.pivot);
    painter.circle(pivot, HANDLE, Color32::from_gray(25), Stroke::new(2.0, ACCENT));
    painter.circle_filled(pivot, 1.5, ACCENT);
}

fn draw_items(
    painter: &egui::Painter,
    ctx: &egui::Context,
    tex: &mut TextureCache,
    dir: Option<&std::path::Path>,
    items: &[DrawItem<'_>],
    view: Affine2,
    color: Color32,
) {
    for it in items {
        let Some(t) = tex.get(ctx, dir, it.sprite) else { continue };
        let m = view * it.world;
        let s = t.size;
        let mut mesh = egui::Mesh::with_texture(t.handle.id());
        let corners = [(Vec2::ZERO, (0.0, 0.0)), (Vec2::new(s.x, 0.0), (1.0, 0.0)), (s, (1.0, 1.0)), (Vec2::new(0.0, s.y), (0.0, 1.0))];
        for (p, (u, v)) in corners {
            mesh.vertices.push(egui::epaint::Vertex { pos: to_pos(m.transform_point2(p)), uv: Pos2::new(u, v), color });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
}
