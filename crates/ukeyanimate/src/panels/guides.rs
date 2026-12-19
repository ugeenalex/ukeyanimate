//! Линейки и направляющие вьюпорта, цели привязки.

use egui::{CursorIcon, Pos2, Rect, Stroke};
use glam::{Affine2, Vec2};
use ukey_core::project::Guides;

pub const RULER: f32 = 22.0;
/// Радиус захвата направляющей, экранные точки.
const GRAB: f32 = 4.0;
/// Радиус привязки, экранные точки.
pub const SNAP_PX: f32 = 7.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Axis {
    /// Вертикальная линия (координата X).
    Vertical,
    /// Горизонтальная линия (координата Y).
    Horizontal,
}

/// Настройки вида: общие для всех вкладок.
#[derive(Clone)]
pub struct ViewSettings {
    pub rulers: bool,
    pub guides: bool,
    pub lock_guides: bool,
    /// Привязка вообще (Ctrl+Shift+;); к чему именно — в `snap_to`.
    pub snap: bool,
    pub snap_to: SnapTo,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self { rulers: true, guides: true, lock_guides: false, snap: true, snap_to: SnapTo::default() }
    }
}

/// Типы привязки — тумблеры в разделе «Привязка».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapTo {
    /// К направляющим (если они видны).
    pub guides: bool,
    /// К краям и центру холста и к точке 0,0.
    pub canvas: bool,
    /// К углам, центрам и точкам вращения других частей.
    pub parts: bool,
    /// К целым пикселям — по оси, где не сработала другая привязка.
    pub pixels: bool,
}

impl Default for SnapTo {
    fn default() -> Self {
        Self { guides: true, canvas: true, parts: false, pixels: false }
    }
}

/// Цели привязки в мировых координатах.
pub struct SnapTargets {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    /// Допуск в мировых единицах.
    pub tol: f32,
    /// Довести до целого пикселя, если по оси нет другой цели.
    pub pixels: bool,
}

impl SnapTargets {
    /// `parts` — точки других частей (углы, центры, точки вращения) на старте жеста.
    pub fn new(guides: &Guides, canvas_min: Vec2, canvas_size: Vec2, zoom: f32, guides_visible: bool, to: SnapTo, parts: &[Vec2]) -> Self {
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        if to.canvas {
            xs.extend([0.0, canvas_min.x, canvas_min.x + canvas_size.x, canvas_min.x + canvas_size.x * 0.5]);
            ys.extend([0.0, canvas_min.y, canvas_min.y + canvas_size.y, canvas_min.y + canvas_size.y * 0.5]);
        }
        if to.guides && guides_visible {
            xs.extend(&guides.vertical);
            ys.extend(&guides.horizontal);
        }
        if to.parts {
            xs.extend(parts.iter().map(|p| p.x));
            ys.extend(parts.iter().map(|p| p.y));
        }
        Self { xs, ys, tol: SNAP_PX / zoom, pixels: to.pixels }
    }

    fn nearest(targets: &[f32], v: f32, tol: f32) -> Option<f32> {
        targets.iter().map(|t| t - v).filter(|d| d.abs() <= tol).min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    /// Поправка к сдвигу: ближайшая по каждой оси пара «точка — цель»; если цели нет, а включена
    /// привязка к пикселям, первая точка доводится до целого пикселя.
    pub fn correction(&self, points: &[Vec2]) -> Vec2 {
        self.correction_with(points, self.pixels)
    }

    fn correction_with(&self, points: &[Vec2], pixels: bool) -> Vec2 {
        let best = |coord: fn(&Vec2) -> f32, targets: &[f32]| {
            points.iter().filter_map(|p| Self::nearest(targets, coord(p), self.tol)).min_by(|a, b| a.abs().total_cmp(&b.abs()))
        };
        let pixel = |coord: fn(&Vec2) -> f32| if pixels { points.first().map_or(0.0, |p| coord(p).round() - coord(p)) } else { 0.0 };
        Vec2::new(best(|p| p.x, &self.xs).unwrap_or_else(|| pixel(|p| p.x)), best(|p| p.y, &self.ys).unwrap_or_else(|| pixel(|p| p.y)))
    }

    /// Точка к целям привязки, без доводки до пикселя (её делает вызывающий в своих координатах).
    pub fn snap_point(&self, p: Vec2) -> Vec2 {
        p + self.correction_with(&[p], false)
    }
}

/// Перетаскиваемая направляющая: ось и индекс в списке.
#[derive(Clone, Copy, Debug)]
pub struct GuideDrag {
    pub axis: Axis,
    pub index: usize,
}

fn list(guides: &mut Guides, axis: Axis) -> &mut Vec<f32> {
    match axis {
        Axis::Vertical => &mut guides.vertical,
        Axis::Horizontal => &mut guides.horizontal,
    }
}

pub fn top_ruler(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + egui::vec2(RULER, 0.0), Pos2::new(rect.right(), rect.top() + RULER))
}

pub fn left_ruler(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + egui::vec2(0.0, RULER), Pos2::new(rect.left() + RULER, rect.bottom()))
}

/// Что под курсором: линейка (новая направляющая) или существующая направляющая.
pub fn hit(rect: Rect, p: Pos2, guides: &Guides, view: Affine2, settings: &ViewSettings) -> Option<(Axis, Option<usize>)> {
    if settings.rulers && top_ruler(rect).contains(p) {
        return Some((Axis::Horizontal, None));
    }
    if settings.rulers && left_ruler(rect).contains(p) {
        return Some((Axis::Vertical, None));
    }
    if !settings.guides || settings.lock_guides {
        return None;
    }
    let near = |a: f32, b: f32| (a - b).abs() <= GRAB;
    for (i, x) in guides.vertical.iter().enumerate() {
        if near(view.transform_point2(Vec2::new(*x, 0.0)).x, p.x) {
            return Some((Axis::Vertical, Some(i)));
        }
    }
    for (i, y) in guides.horizontal.iter().enumerate() {
        if near(view.transform_point2(Vec2::new(0.0, *y)).y, p.y) {
            return Some((Axis::Horizontal, Some(i)));
        }
    }
    None
}

pub fn cursor(axis: Axis) -> CursorIcon {
    match axis {
        Axis::Vertical => CursorIcon::ResizeHorizontal,
        Axis::Horizontal => CursorIcon::ResizeVertical,
    }
}

/// Начать перетаскивание: из линейки создаётся новая направляющая.
pub fn begin(guides: &mut Guides, axis: Axis, index: Option<usize>, world: Vec2) -> GuideDrag {
    let index = index.unwrap_or_else(|| {
        let l = list(guides, axis);
        l.push(match axis {
            Axis::Vertical => world.x,
            Axis::Horizontal => world.y,
        });
        l.len() - 1
    });
    GuideDrag { axis, index }
}

pub fn update(guides: &mut Guides, d: GuideDrag, world: Vec2, ctrl: bool) {
    if let Some(v) = list(guides, d.axis).get_mut(d.index) {
        let raw = match d.axis {
            Axis::Vertical => world.x,
            Axis::Horizontal => world.y,
        };
        *v = if ctrl { raw } else { raw.round() };
    }
}

/// Отпускание над линейкой или за пределами вьюпорта удаляет направляющую.
pub fn finish(guides: &mut Guides, d: GuideDrag, rect: Rect, p: Option<Pos2>) {
    let inner = Rect::from_min_max(rect.min + egui::vec2(RULER, RULER), rect.max);
    if p.is_none_or(|p| !inner.contains(p)) {
        let l = list(guides, d.axis);
        if d.index < l.len() {
            l.remove(d.index);
        }
    }
}

pub fn draw_guides(painter: &egui::Painter, rect: Rect, guides: &Guides, view: Affine2, active: Option<GuideDrag>) {
    for (axis, values) in [(Axis::Vertical, &guides.vertical), (Axis::Horizontal, &guides.horizontal)] {
        for (i, v) in values.iter().enumerate() {
            let hot = active.is_some_and(|a| a.axis == axis && a.index == i);
            let stroke = Stroke::new(if hot { 1.5 } else { 1.0 }, crate::theme::GUIDE);
            match axis {
                Axis::Vertical => {
                    let x = view.transform_point2(Vec2::new(*v, 0.0)).x;
                    painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], stroke);
                    if hot {
                        painter.text(
                            Pos2::new(x + 4.0, rect.top() + RULER + 4.0),
                            egui::Align2::LEFT_TOP,
                            format!("x {v:.0}"),
                            crate::theme::mono(),
                            crate::theme::GUIDE,
                        );
                    }
                }
                Axis::Horizontal => {
                    let y = view.transform_point2(Vec2::new(0.0, *v)).y;
                    painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], stroke);
                    if hot {
                        painter.text(
                            Pos2::new(rect.left() + RULER + 4.0, y + 4.0),
                            egui::Align2::LEFT_TOP,
                            format!("y {v:.0}"),
                            crate::theme::mono(),
                            crate::theme::GUIDE,
                        );
                    }
                }
            }
        }
    }
}

/// Шаг делений: 1/2/5·10ⁿ мировых единиц, не чаще ~60 экранных точек между подписями.
fn tick_step(zoom: f32) -> f32 {
    let target = 60.0 / zoom;
    let mag = 10f32.powf(target.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= target).unwrap_or(10.0 * mag)
}

pub fn draw_rulers(painter: &egui::Painter, rect: Rect, view: Affine2, zoom: f32, pointer: Option<Pos2>) {
    let bg = crate::theme::p().ruler_bg;
    let fg = crate::theme::p().ruler_fg;
    let (top, left) = (top_ruler(rect), left_ruler(rect));
    painter.rect_filled(top, 0.0, bg);
    painter.rect_filled(left, 0.0, bg);
    painter.rect_filled(Rect::from_min_size(rect.min, egui::vec2(RULER, RULER)), 0.0, bg);

    let inv = view.inverse();
    let step = tick_step(zoom);
    let minor = step / 5.0;
    let font = crate::theme::mono();

    // горизонтальная линейка (координата X); целый индекс — без накопления ошибки
    let (x0, x1) = (inv.transform_point2(Vec2::new(top.left(), 0.0)).x, inv.transform_point2(Vec2::new(top.right(), 0.0)).x);
    for i in (x0 / minor).floor() as i64..=(x1 / minor).ceil() as i64 {
        let v = i as f32 * minor;
        let x = view.transform_point2(Vec2::new(v, 0.0)).x;
        let major = i.rem_euclid(5) == 0;
        let h = if major { RULER * 0.6 } else { RULER * 0.25 };
        painter.line_segment([Pos2::new(x, top.bottom() - h), Pos2::new(x, top.bottom())], Stroke::new(1.0, fg));
        if major {
            painter.text(Pos2::new(x + 2.0, top.top() + 1.0), egui::Align2::LEFT_TOP, format!("{v:.0}"), font.clone(), fg);
        }
    }
    // вертикальная линейка (координата Y)
    let (y0, y1) = (inv.transform_point2(Vec2::new(0.0, left.top())).y, inv.transform_point2(Vec2::new(0.0, left.bottom())).y);
    for i in (y0 / minor).floor() as i64..=(y1 / minor).ceil() as i64 {
        let v = i as f32 * minor;
        let y = view.transform_point2(Vec2::new(0.0, v)).y;
        let major = i.rem_euclid(5) == 0;
        let w = if major { RULER * 0.6 } else { RULER * 0.25 };
        painter.line_segment([Pos2::new(left.right() - w, y), Pos2::new(left.right(), y)], Stroke::new(1.0, fg));
        if major {
            // подпись повёрнута вдоль линейки, как в графических редакторах
            let galley = painter.layout_no_wrap(format!("{v:.0}"), font.clone(), fg);
            let pos = Pos2::new(left.left() + 2.0, y - 2.0);
            painter.add(egui::epaint::TextShape::new(pos, galley, fg).with_angle(-std::f32::consts::FRAC_PI_2));
        }
    }

    // положение курсора на линейках
    if let Some(p) = pointer.filter(|p| rect.contains(*p)) {
        let s = Stroke::new(1.0, crate::theme::GUIDE);
        painter.line_segment([Pos2::new(p.x, top.top()), Pos2::new(p.x, top.bottom())], s);
        painter.line_segment([Pos2::new(left.left(), p.y), Pos2::new(left.right(), p.y)], s);
    }
}
