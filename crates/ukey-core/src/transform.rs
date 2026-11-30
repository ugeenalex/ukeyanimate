use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

/// Локальная трансформация части относительно пространства родителя.
/// Пространство родителя — пиксели его изображения (0,0 — левый верхний угол), ось Y вниз.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub pos: Vec2,
    /// Радианы, по часовой стрелке (т.к. Y вниз).
    pub rot: f32,
    pub scale: Vec2,
}

impl Default for Transform {
    fn default() -> Self {
        Self { pos: Vec2::ZERO, rot: 0.0, scale: Vec2::ONE }
    }
}

impl Transform {
    /// M = T(pos) · R(rot) · S(scale) · T(-pivot)
    pub fn to_affine(&self, pivot: Vec2) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rot, self.pos)
            * Affine2::from_translation(-pivot)
    }

    /// Обратная операция к `to_affine` (сдвиг/скос игнорируются).
    pub fn from_affine(m: Affine2, pivot: Vec2) -> Self {
        let x = m.matrix2.x_axis;
        let sx = x.length().max(f32::EPSILON);
        let det = m.matrix2.determinant();
        let sy = det / sx;
        let rot = x.y.atan2(x.x);
        // translation = pos - R·S·pivot  =>  pos = translation + R·S·pivot
        let pos = m.translation + m.matrix2 * pivot;
        Self { pos, rot, scale: Vec2::new(sx, sy) }
    }
}

/// Смещение анимации относительно базовой позы эталона.
/// Масштаб хранится как множитель-смещение: 0 = без изменений.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offset {
    pub pos: Vec2,
    pub rot: f32,
    pub scale: Vec2,
}

impl Offset {
    pub fn apply(&self, base: &Transform) -> Transform {
        Transform {
            pos: base.pos + self.pos,
            rot: base.rot + self.rot,
            scale: base.scale * (Vec2::ONE + self.scale),
        }
    }

    /// Смещение, которое превращает `base` в `target`.
    pub fn between(base: &Transform, target: &Transform) -> Self {
        let safe = |v: f32| if v.abs() < f32::EPSILON { f32::EPSILON } else { v };
        Self {
            pos: target.pos - base.pos,
            rot: target.rot - base.rot,
            scale: Vec2::new(
                target.scale.x / safe(base.scale.x) - 1.0,
                target.scale.y / safe(base.scale.y) - 1.0,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_roundtrip() {
        let t = Transform { pos: Vec2::new(10.0, -4.0), rot: 0.7, scale: Vec2::new(1.5, 0.5) };
        let pivot = Vec2::new(8.0, 12.0);
        let back = Transform::from_affine(t.to_affine(pivot), pivot);
        assert!((back.pos - t.pos).length() < 1e-4);
        assert!((back.rot - t.rot).abs() < 1e-5);
        assert!((back.scale - t.scale).length() < 1e-5);
    }

    #[test]
    fn offset_roundtrip() {
        let base = Transform { pos: Vec2::new(1.0, 2.0), rot: 0.2, scale: Vec2::new(2.0, 1.0) };
        let target = Transform { pos: Vec2::new(5.0, -1.0), rot: 1.0, scale: Vec2::new(1.0, 3.0) };
        let got = Offset::between(&base, &target).apply(&base);
        assert!((got.pos - target.pos).length() < 1e-5);
        assert!((got.scale - target.scale).length() < 1e-5);
    }
}
