//! Изгиб картинки по точкам (простая деформация сетки, как кости внутри спрайта в Spine).
//!
//! На спрайте задана цепочка точек `P0 … Pn` в пикселях изображения. Отрезок `Pj → Pj+1` — «кость».
//! Ключ хранит углы изгиба в каждой точке, кроме последней: кость `j` поворачивается вокруг
//! своего начала на сумму углов `0..=j` (как пальцы за кистью). Перед `P0` есть неподвижная
//! «корневая» кость — то, что лежит за основанием, остаётся на месте.
//!
//! Картинка рисуется сеткой: каждая вершина сдвигается смесью преобразований костей, вес кости
//! тем больше, чем ближе к ней вершина (у сгибов соседние кости смешиваются плавно).

use glam::{Mat2, Vec2};
use serde::{Deserialize, Serialize};

use crate::anim::Lerp;

/// Сколько точек может быть в цепочке.
pub const MAX_BEND_POINTS: usize = 8;

/// Углы изгиба (радианы) в точках цепочки, кроме последней. Лишние элементы — нули.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BendAngles(pub [f32; MAX_BEND_POINTS - 1]);

impl Lerp for BendAngles {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        BendAngles(std::array::from_fn(|i| a.0[i] + (b.0[i] - a.0[i]) * t))
    }
}

impl BendAngles {
    pub fn is_zero(&self) -> bool {
        self.0.iter().all(|a| a.abs() < 1e-6)
    }
}

/// Изгиб конкретного элемента на кадре: точки (в пикселях изображения) и углы.
#[derive(Clone, Debug, PartialEq)]
pub struct Deform {
    pub points: Vec<Vec2>,
    pub angles: BendAngles,
}

/// Кость: отрезок в покое и её преобразование `x → origin + rot·(x − start)`.
struct Bone {
    start: Vec2,
    end: Vec2,
    origin: Vec2,
    rot: Mat2,
}

impl Bone {
    fn apply(&self, p: Vec2) -> Vec2 {
        self.origin + self.rot * (p - self.start)
    }
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = if d.length_squared() > 1e-9 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

impl Deform {
    fn bones(&self) -> Vec<Bone> {
        let pts = &self.points;
        let mut bones = Vec::with_capacity(pts.len());
        // неподвижная кость «за основанием»: продолжение первой кости назад
        let first = pts[1] - pts[0];
        bones.push(Bone { start: pts[0] - first, end: pts[0], origin: pts[0] - first, rot: Mat2::IDENTITY });
        let (mut angle, mut origin) = (0.0f32, pts[0]);
        for j in 0..pts.len() - 1 {
            angle += self.angles.0.get(j).copied().unwrap_or(0.0);
            let rot = Mat2::from_angle(angle);
            bones.push(Bone { start: pts[j], end: pts[j + 1], origin, rot });
            origin += rot * (pts[j + 1] - pts[j]);
        }
        bones
    }

    /// Точки цепочки после изгиба (в пикселях изображения).
    pub fn joints(&self) -> Vec<Vec2> {
        let mut out = vec![self.points[0]];
        for b in self.bones().iter().skip(1) {
            out.push(b.apply(b.end));
        }
        out
    }

    /// Мягкость смешивания у сгибов, в пикселях изображения.
    fn softness(&self) -> f32 {
        let total: f32 = self.points.windows(2).map(|w| w[0].distance(w[1])).sum();
        (total / (self.points.len() - 1) as f32 * 0.2).max(1.0)
    }

    /// Положение точки изображения после изгиба (в пикселях изображения).
    fn bend_with(bones: &[Bone], soft: f32, p: Vec2) -> Vec2 {
        let mut acc = Vec2::ZERO;
        let mut total = 0.0;
        for b in bones {
            let d = dist_to_segment(p, b.start, b.end);
            let w = 1.0 / (d * d + soft * soft).powi(3);
            acc += b.apply(p) * w;
            total += w;
        }
        acc / total
    }

    pub fn bend(&self, p: Vec2) -> Vec2 {
        Self::bend_with(&self.bones(), self.softness(), p)
    }
}

/// Сетка картинки: вершины в покое и после изгиба (пиксели изображения), `cols × rows` ячеек.
pub struct GridMesh {
    pub cols: usize,
    pub rows: usize,
    pub rest: Vec<Vec2>,
    pub bent: Vec<Vec2>,
}

impl GridMesh {
    /// Сетка на картинку `size`. Без изгиба — равномерная `n × n` (для масок во вьюпорте).
    pub fn new(size: Vec2, deform: Option<&Deform>, plain: usize) -> Self {
        let (cols, rows) = match deform {
            // ячейка около 6 px, но не больше 40 на сторону
            Some(_) => (((size.x / 6.0).ceil() as usize).clamp(4, 40), ((size.y / 6.0).ceil() as usize).clamp(4, 40)),
            None => (plain.max(1), plain.max(1)),
        };
        let rest: Vec<Vec2> = (0..=rows).flat_map(|j| (0..=cols).map(move |i| Vec2::new(i as f32 / cols as f32, j as f32 / rows as f32) * size)).collect();
        let bent = match deform {
            Some(d) => {
                let (bones, soft) = (d.bones(), d.softness());
                rest.iter().map(|p| Deform::bend_with(&bones, soft, *p)).collect()
            }
            None => rest.clone(),
        };
        Self { cols, rows, rest, bent }
    }

    /// Треугольники: индексы вершин.
    pub fn triangles(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        let w = self.cols + 1;
        (0..self.rows).flat_map(move |j| {
            (0..self.cols).flat_map(move |i| {
                let a = j * w + i;
                [[a, a + 1, a + w + 1], [a, a + w + 1, a + w]]
            })
        })
    }

    /// Границы изогнутой картинки.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.bent.iter().fold((Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bend_rotates_tip_and_keeps_root() {
        let mut angles = BendAngles::default();
        angles.0[0] = std::f32::consts::FRAC_PI_2;
        let d = Deform { points: vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0)], angles };
        // кончик поворачивается вокруг основания на 90°: (0,100) → (−100, 0)
        let tip = d.bend(Vec2::new(0.0, 100.0));
        assert!(tip.distance(Vec2::new(-100.0, 0.0)) < 1.0, "{tip}");
        // за основанием — на месте
        let back = d.bend(Vec2::new(0.0, -60.0));
        assert!(back.distance(Vec2::new(0.0, -60.0)) < 1.0, "{back}");
    }

    #[test]
    fn chain_accumulates_angles() {
        let mut angles = BendAngles::default();
        angles.0[1] = std::f32::consts::FRAC_PI_2;
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), Vec2::new(0.0, 200.0)];
        let d = Deform { points: pts, angles };
        // первая кость прямая, вторая повёрнута в локте
        assert!(d.bend(Vec2::new(0.0, 40.0)).distance(Vec2::new(0.0, 40.0)) < 1.0);
        assert!(d.bend(Vec2::new(0.0, 200.0)).distance(Vec2::new(-100.0, 100.0)) < 1.5);
        let m = GridMesh::new(Vec2::new(20.0, 200.0), Some(&d), 1);
        let (lo, _) = m.bounds();
        assert!(lo.x < -80.0);
    }

    #[test]
    fn zero_angles_change_nothing() {
        let d = Deform { points: vec![Vec2::new(5.0, 0.0), Vec2::new(5.0, 30.0), Vec2::new(8.0, 60.0)], angles: BendAngles::default() };
        for p in [Vec2::new(0.0, 0.0), Vec2::new(10.0, 45.0), Vec2::new(3.0, 70.0)] {
            assert!(d.bend(p).distance(p) < 1e-3);
        }
    }
}
