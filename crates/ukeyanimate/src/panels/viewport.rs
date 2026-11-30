use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke};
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
        Self { enabled: true, before: 2, after: 1 }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Move,
    Rotate,
}

struct Gesture {
    part: PartId,
    mode: Mode,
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
        Self { pan: Vec2::ZERO, zoom: 1.0, gesture: None }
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
        painter.rect_filled(rect, 0.0, Color32::from_gray(38));

        self.handle_camera(ui, &resp, rect);
        let view = self.view(rect);
        draw_axes(&painter, rect, view);

        let ctx = ui.ctx().clone();
        let dir = doc.dir().map(|p| p.to_path_buf());
        let rig = &doc.project.rig;
        let state = doc.current_state();

        // onion skin: предыдущие кадры красным, следующие зелёным
        if onion.enabled && doc.state.is_some() && !doc.playing {
            let len = doc.length() as i64;
            let looped = state.is_some_and(|s| s.looped);
            let mut ghost = |offset: i64, rgb: (u8, u8, u8), alpha: f32| {
                let f = doc.frame as i64 + offset;
                let f = if looped { f.rem_euclid(len) } else if (0..len).contains(&f) { f } else { return };
                if f == doc.frame as i64 {
                    return;
                }
                let items = rig.evaluate(state, f as f32);
                draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, tint(rgb.0, rgb.1, rgb.2, alpha));
            };
            for k in (1..=onion.before as i64).rev() {
                ghost(-k, (255, 90, 90), 0.35 / k as f32);
            }
            for k in (1..=onion.after as i64).rev() {
                ghost(k, (90, 255, 140), 0.35 / k as f32);
            }
        }

        let items = rig.evaluate(state, doc.frame as f32);
        draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, Color32::WHITE);

        // выделение
        if let Some(id) = doc.selected.filter(|id| rig.parts.contains_key(*id)) {
            let world = rig.world(id, state, doc.frame as f32);
            let m = view * world;
            if let Some(size) = rig.sprite_of(id, state).and_then(|k| tex.size(&ctx, dir.as_deref(), k)) {
                let pts = [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)]
                    .map(|p| to_pos(m.transform_point2(p)));
                painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(1.5, Color32::from_rgb(255, 200, 60))));
            }
            let pivot = to_pos(m.transform_point2(rig.parts[id].pivot));
            painter.circle(pivot, 4.0, Color32::from_rgb(255, 200, 60), Stroke::new(1.0, Color32::BLACK));
        }

        self.handle_edit(ui, &resp, doc, tex, view);

        painter.text(
            rect.left_bottom() + egui::vec2(8.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            format!(
                "{:.0}%   ЛКМ — двигать · Shift+ЛКМ — вращать · СКМ/Пробел+ЛКМ — камера · колесо — зум",
                self.zoom * 100.0
            ),
            egui::FontId::proportional(12.0),
            Color32::from_gray(150),
        );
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

    fn handle_edit(&mut self, ui: &egui::Ui, resp: &egui::Response, doc: &mut Document, tex: &mut TextureCache, view: Affine2) {
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let inv_view = view.inverse();
        let ptr_world = |p: Pos2| inv_view.transform_point2(Vec2::new(p.x, p.y));

        if resp.clicked() && !space {
            if let Some(p) = resp.interact_pointer_pos() {
                doc.selected = pick(doc, tex, ui.ctx(), ptr_world(p));
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) && !space {
            // точка нажатия, а не позиция после порога начала драга — иначе часть «отстаёт» от курсора
            let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if let Some(p) = origin {
                let w = ptr_world(p);
                let target = pick(doc, tex, ui.ctx(), w).or(doc.selected);
                if let Some(id) = target {
                    doc.selected = Some(id);
                    doc.checkpoint();
                    let rig = &doc.project.rig;
                    let state = doc.current_state();
                    let f = doc.frame as f32;
                    let world = rig.world(id, state, f);
                    self.gesture = Some(Gesture {
                        part: id,
                        mode: if ui.input(|i| i.modifiers.shift) { Mode::Rotate } else { Mode::Move },
                        start: rig.local(id, state, f),
                        parent_inv: rig.parent_world(id, state, f).inverse(),
                        pivot_world: world.transform_point2(rig.parts[id].pivot),
                        ptr_start: w,
                    });
                }
            }
        }

        if let Some(g) = &self.gesture {
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                    let w = ptr_world(p);
                    let mut t = g.start;
                    match g.mode {
                        Mode::Move => t.pos = g.start.pos + g.parent_inv.transform_vector2(w - g.ptr_start),
                        Mode::Rotate => {
                            let a0 = (g.ptr_start - g.pivot_world).to_angle();
                            let a1 = (w - g.pivot_world).to_angle();
                            let mut d = a1 - a0;
                            if ui.input(|i| i.modifiers.ctrl) {
                                let snap = 15f32.to_radians();
                                d = (d / snap).round() * snap;
                            }
                            t.rot = g.start.rot + d;
                        }
                    }
                    doc.write_local(g.part, t);
                }
            }
            if resp.drag_stopped() {
                self.gesture = None;
            }
        }
    }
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

fn draw_axes(painter: &egui::Painter, rect: Rect, view: Affine2) {
    let o = to_pos(view.transform_point2(Vec2::ZERO));
    let s = Stroke::new(1.0, Color32::from_gray(70));
    painter.line_segment([Pos2::new(rect.left(), o.y), Pos2::new(rect.right(), o.y)], s);
    painter.line_segment([Pos2::new(o.x, rect.top()), Pos2::new(o.x, rect.bottom())], s);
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
