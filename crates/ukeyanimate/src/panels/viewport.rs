use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke};
use glam::{Affine2, Vec2};
use ukey_core::export::{effect_layers, needs_filter, render_filtered, render_layer, EffectImage};
use ukey_core::{BendAngles, Deform, DrawItem, GridMesh, LayerFx, PartId, Transform, MAX_BEND_POINTS};

use super::guides::{self, GuideDrag, SnapTargets, ViewSettings};
use crate::document::Document;
use crate::i18n::{tf, tr};
use crate::textures::TextureCache;
use crate::util::{tint, to_glam};

pub struct Onion {
    pub enabled: bool,
    pub before: u32,
    pub after: u32,
}

impl Default for Onion {
    fn default() -> Self {
        Self { enabled: false, before: 2, after: 2 }
    }
}

const HANDLE: f32 = 5.0;
/// Зона вращения — за углами рамки, в экранных точках.
const ROTATE_ZONE: f32 = 22.0;

/// Что захвачено мышью.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Move,
    Rotate,
    /// Масштаб вокруг pivot: какие оси меняются.
    Scale {
        x: bool,
        y: bool,
    },
    Pivot,
}

/// Исходное состояние одной части в жесте.
struct Target {
    part: PartId,
    start: Transform,
    parent_inv: Affine2,
}

struct Gesture {
    grab: Grab,
    /// Основная часть — по ней считаются поворот и масштаб.
    primary: Target,
    pivot_world: Vec2,
    ptr_start: Vec2,
    /// Все двигаемые части (корни выделения).
    targets: Vec<Target>,
    /// Точки основной части в мире на старте (углы, центр, pivot) — для привязки.
    snap_points: Vec<Vec2>,
    /// Точки остальных частей (не двигаемых вместе с выделением) — цели привязки «к другим частям».
    other_points: Vec<Vec2>,
}

/// Жест с точкой изгиба: в эталоне точка двигается, в состоянии — сгибает картинку.
struct BendDrag {
    part: PartId,
    index: usize,
    /// Углы и направление на курсор от предыдущей точки на старте жеста (состояние).
    start: BendAngles,
    start_dir: f32,
}

pub struct Viewport {
    /// Сдвиг мирового (0,0) от центра области, в экранных точках.
    pan: Vec2,
    zoom: f32,
    gesture: Option<Gesture>,
    guide_drag: Option<GuideDrag>,
    /// Перетаскиваемый маркер градиента: часть и «начало» (`true`) или «конец».
    grad_drag: Option<(PartId, bool)>,
    /// Перетаскиваемая точка изгиба.
    bend_drag: Option<BendDrag>,
    /// Ведёт перо планшета: системный курсор под XWayland сдвинут, рисуем свой.
    pub pen: bool,
    /// Вписать холст в вьюпорт на следующем кадре (нужен размер вьюпорта).
    pub fit: bool,
    /// Часть вьюпорта, не закрытая плавающими панелями: по ней вписывается холст,
    /// в ней стоят кнопки и подсказка. `None` — весь вьюпорт.
    pub free: Option<Rect>,
    /// Мировые координаты курсора над вьюпортом (для строки состояния).
    pub cursor: Option<Vec2>,
    pub settings: ViewSettings,
    /// Замок у «Масштаба» в «Свойствах»: ручки рамки сохраняют пропорции.
    pub scale_lock: bool,
    /// CPU-текстуры эффектов (тени, размытие) по части; пересчитываются, только когда меняется вход.
    fx_cache: HashMap<FxKey, FxTex>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            pan: Vec2::new(0.0, 80.0),
            zoom: 1.0,
            gesture: None,
            guide_drag: None,
            grad_drag: None,
            bend_drag: None,
            pen: false,
            fit: false,
            free: None,
            cursor: None,
            settings: ViewSettings::default(),
            scale_lock: false,
            fx_cache: HashMap::new(),
        }
    }
}

/// Чья и какая текстура эффекта.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FxKey {
    /// Тень (0) или контур (1) части.
    Layer(PartId, u8),
    /// Элемент с размытием или пикселизацией.
    Filter(PartId),
}

/// Готовая текстура эффекта и её прямоугольник в мире.
struct FxTex {
    key: u64,
    handle: Option<egui::TextureHandle>,
    min: Vec2,
    max: Vec2,
}

/// Текстура, которую надо нарисовать в месте элемента `index`:
/// тень — перед ним, размытый элемент — вместо него.
struct FxDraw {
    index: usize,
    texture: egui::TextureId,
    min: Vec2,
    max: Vec2,
}

#[derive(Default)]
struct FxDraws {
    /// Тени и контуры: перед элементом `index` (или после всех, если `index` = длине списка).
    layers: Vec<FxDraw>,
    /// Размытые и пикселизованные элементы: вместо элемента `index`.
    filtered: Vec<FxDraw>,
}

/// Элемент рисуется CPU-рендером в текстуру: фильтры или обрезка слоем-маской.
fn cpu_drawn(it: &DrawItem<'_>) -> bool {
    needs_filter(it) || !it.clips.is_empty()
}

/// Хэш того, от чего зависит картинка элемента.
fn hash_item(it: &DrawItem<'_>, h: &mut impl Hasher) {
    it.sprite.hash(h);
    it.world.to_cols_array().map(f32::to_bits).hash(h);
    (it.color.mul.map(f32::to_bits), it.color.add.map(f32::to_bits), it.color.alpha.to_bits(), it.blur.to_bits()).hash(h);
    for m in &it.masks {
        (m.world_to_local.to_cols_array().map(f32::to_bits), m.from.to_array().map(f32::to_bits), m.to.to_array().map(f32::to_bits)).hash(h);
    }
    for c in &it.clips {
        (c.sprite, c.world_to_local.to_cols_array().map(f32::to_bits)).hash(h);
    }
    if let Some(d) = &it.deform {
        d.points.iter().for_each(|p| p.to_array().map(f32::to_bits).hash(h));
        d.angles.0.map(f32::to_bits).hash(h);
    }
}

/// Рамка части на экране.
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

    fn corners(&self) -> [Vec2; 4] {
        [Vec2::ZERO, Vec2::new(self.size.x, 0.0), self.size, Vec2::new(0.0, self.size.y)]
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
        if !inside && self.corners().iter().any(|c| (self.img_to_screen(*c) - p).length() <= ROTATE_ZONE) {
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
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Масштаб холста относительно центра вьюпорта.
    pub fn zoom_by(&mut self, k: f32) {
        let old = self.zoom;
        self.zoom = (self.zoom * k).clamp(0.05, 32.0);
        self.pan *= self.zoom / old;
    }

    /// Масштаб `zoom` (1 — 100 %; центр вьюпорта остаётся на месте).
    pub fn zoom_to(&mut self, zoom: f32) {
        self.zoom_by(zoom / self.zoom);
    }

    fn view(&self, rect: Rect) -> Affine2 {
        let c = to_glam(rect.center().to_vec2()) + self.pan;
        Affine2::from_translation(c) * Affine2::from_scale(Vec2::splat(self.zoom))
    }

    /// Берёт текстуру из кэша или строит её заново через `build` (картинка эффекта в пространстве
    /// `scale(k)`): премультиплицированные пиксели переводятся в мир делением на `k`.
    fn fx_texture(
        &mut self,
        ctx: &egui::Context,
        id: FxKey,
        key: u64,
        k: f32,
        options: egui::TextureOptions,
        build: impl FnOnce() -> Option<EffectImage>,
    ) -> Option<(egui::TextureId, Vec2, Vec2)> {
        if self.fx_cache.get(&id).is_none_or(|t| t.key != key) {
            let old = self.fx_cache.remove(&id).and_then(|t| t.handle);
            let entry = match build() {
                Some(img) => {
                    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    let pixels = img.px.iter().map(|p| Color32::from_rgba_premultiplied(to8(p[0]), to8(p[1]), to8(p[2]), to8(p[3]))).collect();
                    let size = [img.w as usize, img.h as usize];
                    let color = egui::ColorImage { size, source_size: egui::vec2(size[0] as f32, size[1] as f32), pixels };
                    let handle = match old {
                        Some(mut hd) => {
                            hd.set(color, options);
                            hd
                        }
                        None => ctx.load_texture("fx", color, options),
                    };
                    let min = Vec2::new(img.x as f32, img.y as f32) / k;
                    FxTex { key, handle: Some(handle), min, max: min + Vec2::new(img.w as f32, img.h as f32) / k }
                }
                None => FxTex { key, handle: None, min: Vec2::ZERO, max: Vec2::ZERO },
            };
            self.fx_cache.insert(id, entry);
        }
        let t = self.fx_cache.get(&id)?;
        t.handle.as_ref().map(|hd| (hd.id(), t.min, t.max))
    }

    /// Тени, контуры и элементы с размытием или пикселизацией текущего кадра. Считаются тем же
    /// CPU-рендером, что и экспорт, и кэшируются, пока не изменится их вход.
    /// `grid` — начало сетки пикселизации (левый верхний угол холста).
    fn fx_draws(&mut self, ctx: &egui::Context, tex: &mut TextureCache, dir: Option<&std::path::Path>, items: &[DrawItem<'_>], grid: Vec2) -> FxDraws {
        let layers = effect_layers(items);
        let kind = |fx: &LayerFx| match fx {
            LayerFx::Shadow(_) => 0u8,
            LayerFx::Outline(_) => 1,
        };
        self.fx_cache.retain(|key, _| match key {
            FxKey::Layer(p, k) => layers.iter().any(|l| l.owner == *p && kind(&l.fx) == *k),
            FxKey::Filter(p) => items.iter().any(|it| it.part == *p && cpu_drawn(it)),
        });
        let mut out = FxDraws::default();

        for layer in &layers {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            // с обрезкой тень зависит и от всего, что нарисовано под ней
            let (k, below) = match layer.fx {
                LayerFx::Shadow(sh) => {
                    (sh.color, sh.opacity.to_bits(), sh.angle.to_bits(), sh.distance.to_bits(), sh.blur.to_bits(), sh.children, sh.clip).hash(&mut h);
                    // сильно размытую тень можно считать в половинном разрешении
                    (if sh.blur > 8.0 { 0.5f32 } else { 1.0 }, if sh.clip { 0..layer.at } else { 0..0 })
                }
                LayerFx::Outline(o) => {
                    (o.color, o.width.to_bits(), o.position, o.children).hash(&mut h);
                    (1.0, 0..0)
                }
            };
            k.to_bits().hash(&mut h);
            for i in layer.members.iter().copied().chain(below.clone()) {
                i.hash(&mut h);
                hash_item(&items[i], &mut h);
            }
            let found = self.fx_texture(ctx, FxKey::Layer(layer.owner, kind(&layer.fx)), h.finish(), k, egui::TextureOptions::LINEAR, || {
                let lib = tex.cpu_lib(dir, layer.members.iter().copied().chain(below).flat_map(|i| items[i].sprites()));
                render_layer(items, layer, lib, Affine2::from_scale(Vec2::splat(k)), None)
            });
            if let Some((texture, min, max)) = found {
                out.layers.push(FxDraw { index: layer.at, texture, min, max });
            }
        }

        // только обрезка маской — считаем в разрешении экрана (с шагом ×2), чтобы при приближении не мылилось
        let sharp = (2.0f32).powf(self.zoom.log2().ceil()).clamp(1.0, 4.0);
        for (index, it) in items.iter().enumerate().filter(|(_, it)| cpu_drawn(it)) {
            // пиксели должны остаться резкими — считаем 1:1 и рисуем без сглаживания
            let pixelated = it.pixelate > 1.0;
            let k = if pixelated {
                1.0
            } else if it.blur > 8.0 {
                0.5f32
            } else if needs_filter(it) {
                1.0
            } else {
                sharp
            };
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (k.to_bits(), it.pixelate.to_bits(), grid.x.to_bits(), grid.y.to_bits()).hash(&mut h);
            hash_item(it, &mut h);
            let options = if pixelated { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
            let found = self.fx_texture(ctx, FxKey::Filter(it.part), h.finish(), k, options, || {
                let lib = tex.cpu_lib(dir, it.sprites());
                render_filtered(it, lib, Affine2::from_scale(Vec2::splat(k)), None, grid)
            });
            if let Some((texture, min, max)) = found {
                out.filtered.push(FxDraw { index, texture, min, max });
            }
        }
        out
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, onion: &Onion) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, crate::theme::p().viewport);

        self.handle_camera(ui, &resp, rect);
        let free = self.free.map_or(rect, |f| f.intersect(rect));
        if std::mem::take(&mut self.fit) {
            // холст целиком с полями 10 % по меньшей стороне свободной части, по её центру
            let c = &doc.project.canvas;
            let size = c.size();
            self.zoom = ((free.width() / size.x).min(free.height() / size.y) * 0.9).clamp(0.05, 32.0);
            let shift = to_glam(free.center() - rect.center());
            self.pan = shift - (c.world_min() + size * 0.5) * self.zoom;
        }
        let view = self.view(rect);
        self.cursor = resp.hover_pos().map(|p| view.inverse().transform_point2(Vec2::new(p.x, p.y)));
        draw_canvas(&painter, doc, view);

        let ctx = ui.ctx().clone();
        let dir = doc.dir().map(std::path::Path::to_path_buf);
        let rig = &doc.project.rig;
        let state = doc.current_state();

        // onion skin: предыдущие кадры красным, следующие зелёным
        if onion.enabled && doc.state.is_some() && !doc.playing {
            let len = doc.length() as i64;
            let wrap = state.is_some_and(|s| s.looped) && doc.frame < doc.length();
            let mut ghost = |offset: i64, color: Color32, alpha: f32| {
                let f = doc.frame as i64 + offset;
                let f = if wrap { f.rem_euclid(len) } else { f };
                if f < 0 || f == doc.frame as i64 {
                    return;
                }
                let items = rig.evaluate(state, f as f32);
                draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, Look::Ghost(tint(color.r(), color.g(), color.b(), alpha)));
            };
            for k in (1..=onion.before as i64).rev() {
                ghost(-k, crate::theme::GHOST_BEFORE, 0.4 / k as f32);
            }
            for k in (1..=onion.after as i64).rev() {
                ghost(k, crate::theme::GHOST_AFTER, 0.4 / k as f32);
            }
        }

        let items = rig.evaluate(state, doc.frame as f32);
        let fx = self.fx_draws(&ctx, tex, dir.as_deref(), &items, doc.project.canvas.world_min());
        draw_items(&painter, &ctx, tex, dir.as_deref(), &items, view, Look::Effects(&fx));
        // выделенная маска сама не рисуется — показываем её полупрозрачной
        for id in doc.selection.iter().copied().filter(|id| rig.parts.get(*id).is_some_and(|p| p.mask)) {
            let Some(t) = rig.sprite_of(id, state).and_then(|s| tex.get(&ctx, dir.as_deref(), s)) else { continue };
            let m = view * rig.world(id, state, doc.frame as f32);
            let mut mesh = egui::Mesh::with_texture(t.handle.id());
            let c = Color32::from_rgba_unmultiplied(0x00, 0xC8, 0xE6, 70);
            let corners = [Vec2::ZERO, Vec2::new(t.size.x, 0.0), t.size, Vec2::new(0.0, t.size.y)];
            for (p, uv) in corners.iter().zip([Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)]) {
                mesh.vertices.push(egui::epaint::Vertex { pos: to_pos(m.transform_point2(*p)), uv, color: c });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(Shape::mesh(mesh));
        }

        // остальные выделенные — тонкой рамкой, основная — с ручками
        for id in doc.selection.clone() {
            if Some(id) != doc.selected {
                if let Some(f) = part_frame(doc, tex, &ctx, view, id) {
                    let pts = f.corners().map(|p| f.img_to_screen(p));
                    let [r, g, b] = doc.project.rig.color_of(id);
                    painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(1.5, Color32::from_rgb(r, g, b))));
                }
            }
        }
        let frame = doc.selected.and_then(|id| part_frame(doc, tex, &ctx, view, id));
        if let Some(f) = &frame {
            let [r, g, b] = doc.project.rig.color_of(f.part);
            draw_gizmo(&painter, f, Color32::from_rgb(r, g, b), doc.project.rig.locked_of(f.part));
        }

        if self.settings.guides {
            guides::draw_guides(&painter, rect, &doc.project.guides, view, self.guide_drag);
        }

        let grad_busy = self.gradient_handles(ui, &painter, &resp, doc, view) || self.bend_handles(ui, &painter, &resp, doc, view);
        let guide_busy = grad_busy || self.handle_guides(ui, &resp, doc, rect, view);
        if !guide_busy {
            self.handle_edit(ui, &resp, doc, tex, view, frame.as_ref());
        }

        if self.settings.rulers {
            guides::draw_rulers(&painter, rect, view, self.zoom, resp.hover_pos());
        }

        // «Вписать холст» и подсказка «?» — в правом верхнем углу свободной части
        let top = free.top().max(rect.top() + guides::RULER) + 10.0;
        let btn = Rect::from_min_size(egui::pos2(free.right() - 40.0, top), egui::vec2(30.0, 28.0));
        let buttons = uare_ui::float::fits_view_buttons(free);
        if buttons {
            let home = ui.put(btn, egui::Button::image(crate::icons::image(crate::icons::HOME, ui))).on_hover_text(tr("Вписать холст (Ctrl+0)"));
            if home.clicked() {
                self.fit = true;
            }
        }

        if let Some(p) = resp.hover_pos().filter(|_| self.pen) {
            ui.ctx().set_cursor_icon(CursorIcon::None);
            uare_ui::pen::paint_cursor(&painter, p, true);
        }
        // масштаб — в строке состояния
        let hint = if doc.bend_editing().is_some() {
            tr("точки изгиба: клик — добавить (от основания к кончику) · тянуть — двигать · ПКМ — удалить · Esc — готово")
        } else {
            tr("рамка — двигать · ручки — масштаб (Shift — пропорц., с замком — свободно) · за углами — вращение · точка — центр вращения · из линейки — направляющая · Alt — без привязки")
        };
        if doc.bend_editing().is_some() {
            // режим расстановки точек — подсказка видна всегда, внизу свободной части
            painter.text(
                egui::pos2(free.left().max(rect.left() + guides::RULER) + 8.0, free.bottom() - 8.0),
                egui::Align2::LEFT_BOTTOM,
                hint,
                crate::theme::body(),
                crate::theme::p().viewport_text,
            );
        } else if buttons {
            let help = Rect::from_min_size(egui::pos2(btn.left() - 36.0, top), egui::vec2(30.0, 28.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(help).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)));
            uare_ui::controls::help(&mut child, hint);
        }
    }

    /// Маркеры градиентной прозрачности выбранной части (когда в панели эффектов открыт градиент).
    /// `true`, если жест занят маркером.
    fn gradient_handles(&mut self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, doc: &mut Document, view: Affine2) -> bool {
        let id = doc.selected.filter(|id| doc.selection.len() == 1 && doc.project.rig.parts.contains_key(*id));
        let show = doc.fx_panel_visible && doc.fx_tab == crate::document::FxTab::Gradient;
        let Some(id) = id.filter(|id| show && doc.project.rig.parts[*id].effect.gradient.on) else {
            self.grad_drag = None;
            return false;
        };
        let world = doc.project.rig.world(id, doc.current_state(), doc.frame as f32);
        let g = doc.project.rig.parts[id].effect.gradient;
        let a = to_pos(view.transform_point2(world.transform_point2(g.from)));
        let b = to_pos(view.transform_point2(world.transform_point2(g.to)));
        let accent = crate::theme::GUIDE;
        painter.line_segment([a, b], Stroke::new(1.5, accent));
        painter.circle(a, 6.0, Color32::WHITE, Stroke::new(2.0, accent));
        painter.circle(b, 6.0, crate::theme::p().handle_fill, Stroke::new(2.0, accent));
        painter.text(a + egui::vec2(9.0, -9.0), egui::Align2::LEFT_BOTTOM, "100%", crate::theme::body(), accent);
        painter.text(b + egui::vec2(9.0, -9.0), egui::Align2::LEFT_BOTTOM, "0%", crate::theme::body(), accent);

        let near = |p: Pos2, q: Pos2| (p - q).length() <= 9.0;
        if let Some(p) = resp.hover_pos() {
            if near(p, a) || near(p, b) {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                if near(p, a) || near(p, b) {
                    doc.checkpoint();
                    self.grad_drag = Some((id, near(p, a)));
                }
            }
        }
        let Some((gid, start)) = self.grad_drag else { return false };
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let local = world.inverse().transform_point2(view.inverse().transform_point2(Vec2::new(p.x, p.y)));
            let g = &mut doc.project.rig.parts[gid].effect.gradient;
            if start {
                g.from = local;
            } else {
                g.to = local;
            }
            doc.touch();
        }
        if resp.drag_stopped() {
            self.grad_drag = None;
        }
        true
    }

    /// Точки изгиба выбранной части. В эталоне (режим расстановки) клик добавляет точку, перетаскивание
    /// двигает, ПКМ удаляет. В состоянии точку тянут, и картинка сгибается в предыдущей точке.
    /// `true`, если жест занят точками.
    fn bend_handles(&mut self, ui: &egui::Ui, painter: &egui::Painter, resp: &egui::Response, doc: &mut Document, view: Affine2) -> bool {
        let editing = doc.bend_editing();
        if editing.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            doc.bend_edit = false;
        }
        let posing = || {
            doc.selected.filter(|id| {
                doc.state.is_some()
                    && doc.selection.len() == 1
                    && !doc.project.rig.locked_of(*id)
                    && doc.project.rig.parts.get(*id).is_some_and(|p| p.bendable())
            })
        };
        // в эталоне вне расстановки цепочка только показывается
        let shown = || doc.selected.filter(|id| doc.selection.len() == 1 && doc.project.rig.parts.get(*id).is_some_and(|p| p.bendable()));
        let Some(id) = editing.or_else(posing).or_else(shown) else {
            self.bend_drag = None;
            return false;
        };
        let interactive = editing.is_some() || posing().is_some();
        let rig = &doc.project.rig;
        let (state, frame) = (doc.current_state(), doc.frame as f32);
        let m = view * rig.world(id, state, frame);
        let points = rig.parts[id].bend.clone();
        let angles = rig.bend_of(id, state, frame);
        let joints = if points.len() >= 2 { Deform { points: points.clone(), angles }.joints() } else { points.clone() };
        let screen: Vec<Pos2> = joints.iter().map(|p| to_pos(m.transform_point2(*p))).collect();

        let accent = crate::theme::GUIDE;
        if screen.len() >= 2 {
            painter.add(Shape::line(screen.clone(), Stroke::new(2.0, accent)));
        }
        for (k, p) in screen.iter().enumerate() {
            // основание — закрашенное: от него идёт цепочка
            let fill = if k == 0 { accent } else { crate::theme::p().handle_fill };
            painter.circle(*p, 5.5, fill, Stroke::new(2.0, accent));
        }

        if !interactive {
            self.bend_drag = None;
            return false;
        }
        let to_local = |p: Pos2| m.inverse().transform_point2(Vec2::new(p.x, p.y));
        // в состоянии основание не тянется: сгибаются точки после него
        let first = if editing.is_some() { 0 } else { 1 };
        let hit = |p: Pos2| screen.iter().enumerate().skip(first).find(|(_, q)| (**q - p).length() <= 9.0).map(|(k, _)| k);
        let hovered = resp.hover_pos().and_then(hit);
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        } else if editing.is_some() && resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }

        if editing.is_some() {
            let pos = resp.interact_pointer_pos();
            if resp.secondary_clicked() {
                if let Some(k) = pos.and_then(hit) {
                    doc.checkpoint();
                    doc.project.rig.parts[id].bend.remove(k);
                    doc.touch();
                }
            } else if resp.clicked() && pos.and_then(hit).is_none() && points.len() < MAX_BEND_POINTS {
                if let Some(p) = pos {
                    doc.checkpoint();
                    doc.project.rig.parts[id].bend.push(to_local(p));
                    doc.touch();
                }
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(index) = ui.input(|i| i.pointer.press_origin()).and_then(hit) {
                doc.checkpoint();
                let origin = ui.input(|i| i.pointer.press_origin()).map(to_local).unwrap_or_default();
                let start_dir = if index > 0 { (origin - joints[index - 1]).to_angle() } else { 0.0 };
                self.bend_drag = Some(BendDrag { part: id, index, start: angles, start_dir });
            }
        }
        let busy = editing.is_some() || hovered.is_some();
        let Some(drag) = self.bend_drag.as_ref().filter(|d| d.part == id) else { return busy };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let local = to_local(p);
            if editing.is_some() {
                doc.project.rig.parts[id].bend[drag.index] = local;
                doc.touch();
            } else {
                let j = drag.index - 1;
                let turn = (local - joints[j]).to_angle() - drag.start_dir;
                let mut a = drag.start;
                // кратчайший поворот: без скачка через ±180°
                a.0[j] += (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                doc.write_bend(id, a);
            }
        }
        if resp.drag_stopped() {
            self.bend_drag = None;
        }
        true
    }

    /// Создание и перетаскивание направляющих. `true`, если жест занят направляющей.
    fn handle_guides(&mut self, ui: &egui::Ui, resp: &egui::Response, doc: &mut Document, rect: Rect, view: Affine2) -> bool {
        let inv = view.inverse();
        let to_world = |p: Pos2| inv.transform_point2(Vec2::new(p.x, p.y));
        let space = ui.input(|i| i.key_down(egui::Key::Space));

        if self.guide_drag.is_none() && self.gesture.is_none() && !space {
            if let Some(p) = resp.hover_pos() {
                if let Some((axis, _)) = guides::hit(rect, p, &doc.project.guides, view, &self.settings) {
                    ui.ctx().set_cursor_icon(guides::cursor(axis));
                }
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) && !space {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(p) = origin {
                if let Some((axis, index)) = guides::hit(rect, p, &doc.project.guides, view, &self.settings) {
                    self.settings.guides = true;
                    self.guide_drag = Some(guides::begin(&mut doc.project.guides, axis, index, to_world(p)));
                    doc.touch();
                }
            }
        }

        let Some(d) = self.guide_drag else { return false };
        ui.ctx().set_cursor_icon(guides::cursor(d.axis));
        let latest = ui.input(|i| i.pointer.latest_pos());
        if let Some(p) = latest {
            let ctrl = ui.input(|i| i.modifiers.ctrl);
            guides::update(&mut doc.project.guides, d, to_world(p), ctrl);
        }
        if resp.drag_stopped() {
            guides::finish(&mut doc.project.guides, d, rect, latest);
            self.guide_drag = None;
        }
        true
    }

    /// Колесо — масштаб вокруг курсора, зажатое колесо или пробел + ЛКМ — рука (общее с UDrawThis).
    fn handle_camera(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect) {
        let space = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space));
        let cam = uare_ui::camera::input(resp, space);
        self.pan += to_glam(cam.pan);
        if (cam.zoom - 1.0).abs() > f32::EPSILON {
            let old = self.zoom;
            self.zoom = (self.zoom * cam.zoom).clamp(0.05, 32.0);
            if let Some(p) = cam.anchor {
                let cursor = to_glam(p.to_vec2()) - to_glam(rect.center().to_vec2());
                self.pan = cursor - (cursor - self.pan) * (self.zoom / old);
            }
        }
    }

    fn handle_edit(&mut self, ui: &egui::Ui, resp: &egui::Response, doc: &mut Document, tex: &mut TextureCache, view: Affine2, frame: Option<&Frame>) {
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let mods = ui.input(|i| i.modifiers);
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
                // клик по ручке основной части не меняет выделение
                if frame.and_then(|f| f.hit(p)).is_none_or(|g| g == Grab::Move) || mods.shift || mods.command {
                    match pick(doc, tex, ui.ctx(), ptr_world(p)) {
                        // во вьюпорте и Shift, и Ctrl добавляют/убирают часть
                        Some(id) if mods.shift || mods.command => doc.select_click(id, false, true),
                        Some(id) => doc.select_only(Some(id)),
                        None if !(mods.shift || mods.command) => doc.select_only(None),
                        None => {}
                    }
                }
            }
        }

        if resp.drag_started_by(egui::PointerButton::Primary) && !space {
            // точка нажатия, а не позиция после порога начала драга — иначе часть «отстаёт» от курсора
            let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if let Some(p) = origin {
                self.begin_gesture(doc, tex, ui.ctx(), frame, p, ptr_world(p), mods.shift);
            }
        }

        if let Some(g) = &self.gesture {
            ui.ctx().set_cursor_icon(cursor_for(g.grab));
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                    let c = doc.project.canvas;
                    let vs = &self.settings;
                    let snap = (vs.snap && !mods.alt)
                        .then(|| SnapTargets::new(&doc.project.guides, c.world_min(), c.size(), self.zoom, vs.guides, vs.snap_to, &g.other_points));
                    apply_gesture(doc, g, ptr_world(p), mods.shift != self.scale_lock, mods.ctrl, snap.as_ref());
                }
            }
            if resp.drag_stopped() {
                self.gesture = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_gesture(&mut self, doc: &mut Document, tex: &mut TextureCache, ctx: &egui::Context, frame: Option<&Frame>, p: Pos2, w: Vec2, shift: bool) {
        // ручки основной части важнее того, что под курсором
        let (id, grab) = match frame.and_then(|f| f.hit(p).map(|g| (f.part, g))) {
            Some(hit) => hit,
            None => match pick(doc, tex, ctx, w) {
                Some(id) => (id, Grab::Move),
                None => return,
            },
        };
        if doc.project.rig.locked_of(id) {
            return;
        }
        let grab = if grab == Grab::Move && shift { Grab::Rotate } else { grab };
        // тянем невыделенную часть — выделяем только её
        if !doc.is_selected(id) {
            doc.select_only(Some(id));
        }
        doc.selected = Some(id);
        doc.checkpoint();

        let rig = &doc.project.rig;
        let state = doc.current_state();
        let f = doc.frame as f32;
        let target = |part: PartId| Target { part, start: rig.local(part, state, f), parent_inv: rig.parent_world(part, state, f).inverse() };

        let world = rig.world(id, state, f);
        let pivot_img = rig.parts[id].pivot;
        let size = rig.sprite_of(id, state).and_then(|k| tex.size(ctx, doc.dir(), k)).unwrap_or(Vec2::ZERO);
        let mut snap_points: Vec<Vec2> = [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y), size * 0.5]
            .into_iter()
            .filter(|_| size != Vec2::ZERO)
            .map(|c| world.transform_point2(c))
            .collect();
        snap_points.push(world.transform_point2(pivot_img));

        let targets: Vec<Target> = if grab == Grab::Pivot { Vec::new() } else { doc.selected_roots().into_iter().map(target).collect() };
        let other_points = if self.settings.snap_to.parts { other_points(doc, tex, ctx, id, &targets) } else { Vec::new() };
        self.gesture =
            Some(Gesture { grab, primary: target(id), pivot_world: world.transform_point2(pivot_img), ptr_start: w, targets, snap_points, other_points });
    }
}

fn part_frame(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, view: Affine2, id: PartId) -> Option<Frame> {
    let rig = &doc.project.rig;
    if !rig.parts.contains_key(id) {
        return None;
    }
    let state = doc.current_state();
    let world = rig.world(id, state, doc.frame as f32);
    let size = rig.sprite_of(id, state).and_then(|k| tex.size(ctx, doc.dir(), k)).unwrap_or(Vec2::ZERO);
    Some(Frame { part: id, m: view * world, size, pivot: rig.parts[id].pivot })
}

/// Множители масштаба ручки: `u0` → `u1` — курсор относительно центра вращения.
/// `uniform` — обе оси одинаково: у угловой ручки по ходу вдоль её направления.
fn scale_factors(u0: Vec2, u1: Vec2, (x, y): (bool, bool), uniform: bool) -> Vec2 {
    let ratio = |a: f32, b: f32| if a.abs() < 1e-3 { 1.0 } else { b / a };
    let k = Vec2::new(if x { ratio(u0.x, u1.x) } else { 1.0 }, if y { ratio(u0.y, u1.y) } else { 1.0 });
    match (uniform, x, y) {
        (false, ..) => k,
        (true, true, true) if u0.length_squared() < 1e-6 => Vec2::ONE,
        (true, true, true) => Vec2::splat(u0.dot(u1) / u0.length_squared()),
        (true, true, false) => Vec2::splat(k.x),
        (true, ..) => Vec2::splat(k.y),
    }
}

/// `uniform` — масштаб ручками пропорционально: замок у «Масштаба», Shift — наоборот.
fn apply_gesture(doc: &mut Document, g: &Gesture, w: Vec2, uniform: bool, ctrl: bool, snap: Option<&SnapTargets>) {
    let p = &g.primary;
    match g.grab {
        Grab::Move => {
            let mut delta = w - g.ptr_start;
            if let Some(s) = snap {
                let moved: Vec<Vec2> = g.snap_points.iter().map(|pt| *pt + delta).collect();
                delta += s.correction(&moved);
            }
            for t in &g.targets {
                let mut x = t.start;
                x.pos = t.start.pos + t.parent_inv.transform_vector2(delta);
                doc.write_local(t.part, x);
            }
        }
        Grab::Rotate => {
            let a0 = (g.ptr_start - g.pivot_world).to_angle();
            let a1 = (w - g.pivot_world).to_angle();
            let mut d = a1 - a0;
            if ctrl {
                let step = 15f32.to_radians();
                d = (d / step).round() * step;
            }
            // каждая часть вращается вокруг своего центра
            for t in &g.targets {
                let mut x = t.start;
                x.rot = t.start.rot + d;
                doc.write_local(t.part, x);
            }
        }
        Grab::Scale { x, y } => {
            // курсор в пространстве основной части до масштаба: R⁻¹·(P⁻¹·w − pos); масштаб вокруг pivot
            let unrot = Affine2::from_angle(-p.start.rot);
            let to_local = |q: Vec2| unrot.transform_vector2(p.parent_inv.transform_point2(q) - p.start.pos);
            let k = scale_factors(to_local(g.ptr_start), to_local(w), (x, y), uniform);
            for t in &g.targets {
                let mut s = t.start;
                s.scale = t.start.scale * k;
                doc.write_local(t.part, s);
            }
        }
        Grab::Pivot => {
            let w = snap.map_or(w, |s| s.snap_point(w));
            // новая точка вращения в пикселях изображения на текущем кадре
            let rig = &doc.project.rig;
            let world = rig.world(p.part, doc.current_state(), doc.frame as f32);
            let local = world.inverse().transform_point2(w);
            // Ctrl или привязка к пикселям — точка вращения на целом пикселе изображения
            let local = if ctrl || snap.is_some_and(|s| s.pixels) { local.round() } else { local };
            doc.set_pivot(p.part, local);
        }
    }
}

/// Углы, центры и точки вращения видимых частей, которые не двигаются вместе с жестом:
/// не сама часть `id`, не двигаемые корни и не их потомки.
fn other_points(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, id: PartId, targets: &[Target]) -> Vec<Vec2> {
    let rig = &doc.project.rig;
    let moving = |mut part: PartId| loop {
        if part == id || targets.iter().any(|t| t.part == part) {
            return true;
        }
        match rig.parts[part].parent {
            Some(p) => part = p,
            None => return false,
        }
    };
    let mut out = Vec::new();
    for it in rig.evaluate(doc.current_state(), doc.frame as f32) {
        if moving(it.part) {
            continue;
        }
        if let Some(size) = tex.size(ctx, doc.dir(), it.sprite) {
            out.extend([Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y), size * 0.5].map(|c| it.world.transform_point2(c)));
        }
        out.push(it.world.transform_point2(rig.parts[it.part].pivot));
    }
    out
}

/// Верхняя часть под курсором (по прямоугольнику спрайта).
fn pick(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, w: Vec2) -> Option<PartId> {
    let rig = &doc.project.rig;
    let dir = doc.dir();
    let items = rig.evaluate(doc.current_state(), doc.frame as f32);
    items.iter().rev().find_map(|it| {
        if rig.locked_of(it.part) {
            return None;
        }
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
    paint_canvas_fill(painter, doc, r);
    painter.rect_stroke(
        r,
        0.0,
        Stroke::new(1.0, if active { crate::theme::p().canvas_stroke } else { crate::theme::p().canvas_stroke_off }),
        egui::StrokeKind::Outside,
    );
    painter.text(
        r.left_top() + egui::vec2(0.0, -4.0),
        egui::Align2::LEFT_BOTTOM,
        tf("холст {}×{}{}", &[&c.width, &c.height, &(if active { "" } else { tr(" (экспорт по содержимому)") })]),
        crate::theme::body(),
        crate::theme::p().viewport_text,
    );
    let o = to_pos(view.transform_point2(Vec2::ZERO));
    let s = Stroke::new(1.0, crate::theme::p().canvas_stroke);
    painter.line_segment([o - egui::vec2(8.0, 0.0), o + egui::vec2(8.0, 0.0)], s);
    painter.line_segment([o - egui::vec2(0.0, 8.0), o + egui::vec2(0.0, 8.0)], s);
}

/// Подложка холста в прямоугольнике `r`: фон проекта, под прозрачным — шахматка.
/// Одна для вьюпорта и окна предпросмотра, чтобы прозрачность выглядела одинаково.
pub fn paint_canvas_fill(painter: &egui::Painter, doc: &Document, r: Rect) {
    let background = doc.project.background;
    if background.is_none_or(|c| c[3] < 255) {
        uare_ui::export::checkerboard(painter, r);
    }
    // фон проекта — как он ляжет в экспорт
    if let Some([cr, cg, cb, ca]) = background {
        painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(cr, cg, cb, ca));
    }
}

fn draw_gizmo(painter: &egui::Painter, f: &Frame, color: Color32, locked: bool) {
    let stroke = Stroke::new(1.5, color);
    if locked {
        // закреплённый слой: только контур, без ручек
        let pts = f.corners().map(|p| f.img_to_screen(p));
        painter.add(Shape::dashed_line(&[pts[0], pts[1], pts[2], pts[3], pts[0]], stroke, 4.0, 3.0));
        return;
    }
    if f.size != Vec2::ZERO {
        let pts = f.corners().map(|p| f.img_to_screen(p));
        painter.add(Shape::closed_line(pts.to_vec(), stroke));
        for (h, _, _) in f.handles() {
            let c = f.img_to_screen(h);
            painter.rect(
                Rect::from_center_size(c, egui::vec2(HANDLE * 2.0, HANDLE * 2.0)),
                1.0,
                crate::theme::p().handle_fill,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
    }
    let pivot = f.img_to_screen(f.pivot);
    painter.circle(pivot, HANDLE, crate::theme::p().handle_fill, Stroke::new(2.0, crate::theme::p().gizmo));
    painter.circle_filled(pivot, 1.5, crate::theme::p().gizmo);
}

/// Как рисовать список.
enum Look<'a> {
    /// С эффектами частей; тени вставляются перед своими элементами.
    Effects(&'a FxDraws),
    /// Единым цветом (onion skin).
    Ghost(Color32),
}

fn draw_items(
    painter: &egui::Painter,
    ctx: &egui::Context,
    tex: &mut TextureCache,
    dir: Option<&std::path::Path>,
    items: &[DrawItem<'_>],
    view: Affine2,
    look: Look<'_>,
) {
    let empty = FxDraws::default();
    let (color, fx_draws) = match look {
        Look::Ghost(c) => (Some(c), &empty),
        Look::Effects(f) => (None, f),
    };
    let tex_quad = |d: &FxDraw| {
        let r = Rect::from_min_max(to_pos(view.transform_point2(d.min)), to_pos(view.transform_point2(d.max)));
        painter.image(d.texture, r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    };
    let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    // обычный спрайт — квад; с градиентной маской или изгибом — сетка (маска по вершинам, изгиб — сдвигом вершин)
    let sprite_mesh = |handle: egui::TextureId, size: Vec2, it: &DrawItem<'_>, c: Color32, masks: bool| {
        let masks = masks && !it.masks.is_empty();
        let mut mesh = egui::Mesh::with_texture(handle);
        let n = if masks { 16 } else { 1 };
        let grid = GridMesh::new(size, it.deform.as_ref(), n);
        let m = view * it.world;
        for (rest, bent) in grid.rest.iter().zip(&grid.bent) {
            let col = if masks {
                let k = ukey_core::effects::mask_factor(&it.masks, it.world.transform_point2(*rest));
                Color32::from_rgba_premultiplied((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8, (c.a() as f32 * k) as u8)
            } else {
                c
            };
            let uv = *rest / size;
            mesh.vertices.push(egui::epaint::Vertex { pos: to_pos(m.transform_point2(*bent)), uv: Pos2::new(uv.x, uv.y), color: col });
        }
        for [a, b, c] in grid.triangles() {
            mesh.add_triangle(a as u32, b as u32, c as u32);
        }
        Shape::mesh(mesh)
    };
    for (index, it) in items.iter().enumerate() {
        for d in fx_draws.layers.iter().filter(|d| d.index == index) {
            tex_quad(d);
        }
        // размытый элемент уже отрисован на CPU со всеми эффектами
        if let Some(d) = fx_draws.filtered.iter().find(|d| d.index == index) {
            tex_quad(d);
            continue;
        }
        let Some(t) = tex.get(ctx, dir, it.sprite) else { continue };
        let (id, size) = (t.handle.id(), t.size);
        let fx = it.color;
        // проход 1: умножение цвета и прозрачность (вершинный цвет премультиплицирован)
        let c = color.unwrap_or_else(|| {
            let a = fx.alpha;
            Color32::from_rgba_premultiplied(to8(fx.mul[0] * a), to8(fx.mul[1] * a), to8(fx.mul[2] * a), to8(a))
        });
        painter.add(sprite_mesh(id, size, it, c, color.is_none()));
        // проход 2: добавка цвета (тон, осветление) — белый силуэт с нулевой альфой = аддитивное смешение
        if color.is_none() && fx.has_add() {
            if let Some(sil) = tex.silhouette(ctx, dir, it.sprite) {
                let a = fx.alpha;
                let add = Color32::from_rgba_premultiplied(to8(fx.add[0] * a), to8(fx.add[1] * a), to8(fx.add[2] * a), 0);
                painter.add(sprite_mesh(sil, size, it, add, true));
            }
        }
    }
    // контуры поверх всего поддерева, если оно последнее в списке
    for d in fx_draws.layers.iter().filter(|d| d.index == items.len()) {
        tex_quad(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_scale_keeps_proportions() {
        let (u0, corner) = (Vec2::new(40.0, 20.0), (true, true));
        assert_eq!(scale_factors(u0, Vec2::new(80.0, 20.0), corner, false), Vec2::new(2.0, 1.0));
        assert_eq!(scale_factors(u0, u0 * 1.5, corner, true), Vec2::splat(1.5));
        // Через центр — зеркально, а не в ноль.
        assert_eq!(scale_factors(u0, -u0, corner, true), Vec2::splat(-1.0));
        let k = scale_factors(u0, Vec2::new(80.0, 20.0), corner, true);
        assert!(k.x == k.y && k.x > 1.0 && k.x < 2.0);
        // Боковая ручка ведёт обе оси.
        assert_eq!(scale_factors(u0, Vec2::new(80.0, -7.0), (true, false), true), Vec2::splat(2.0));
        assert_eq!(scale_factors(u0, Vec2::new(-7.0, 10.0), (false, true), true), Vec2::splat(0.5));
        assert_eq!(scale_factors(Vec2::ZERO, u0, corner, true), Vec2::ONE);
    }
}
