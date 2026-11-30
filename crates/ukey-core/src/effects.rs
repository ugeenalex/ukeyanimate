//! Цветовые эффекты части: прозрачность, яркость, тон (как Colour effect в Animate).
//! Все сводятся к аффинному преобразованию цвета `rgb' = rgb·mul + add`, `a' = a·alpha`,
//! поэтому эффекты групп просто компонуются вниз по дереву.

use serde::{Deserialize, Serialize};

use crate::anim::Lerp;

/// Эффект, заданный на части (в эталоне).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effect {
    /// 0..1
    pub alpha: f32,
    /// -1..1: минус — к чёрному, плюс — к белому.
    pub brightness: f32,
    pub tint: [u8; 3],
    /// 0..1 — доля тона.
    pub tint_amount: f32,
}

impl Default for Effect {
    fn default() -> Self {
        Self { alpha: 1.0, brightness: 0.0, tint: [255, 80, 80], tint_amount: 0.0 }
    }
}

impl Effect {
    pub fn is_identity(&self) -> bool {
        (self.alpha - 1.0).abs() < 1e-4 && self.brightness.abs() < 1e-4 && self.tint_amount.abs() < 1e-4
    }

    pub fn with(&self, off: &FxOffset) -> Effect {
        Effect {
            alpha: (self.alpha + off.alpha).clamp(0.0, 1.0),
            brightness: (self.brightness + off.brightness).clamp(-1.0, 1.0),
            tint: self.tint,
            tint_amount: (self.tint_amount + off.tint_amount).clamp(0.0, 1.0),
        }
    }

    pub fn xform(&self) -> ColorXform {
        // тон: смешать с цветом; яркость: смешать с белым или чёрным
        let t = self.tint_amount;
        let c = self.tint.map(|v| v as f32 / 255.0);
        let mut mul = [1.0 - t; 3];
        let mut add = [c[0] * t, c[1] * t, c[2] * t];
        let b = self.brightness;
        if b >= 0.0 {
            for i in 0..3 {
                mul[i] *= 1.0 - b;
                add[i] = add[i] * (1.0 - b) + b;
            }
        } else {
            for i in 0..3 {
                mul[i] *= 1.0 + b;
                add[i] *= 1.0 + b;
            }
        }
        ColorXform { mul, add, alpha: self.alpha }
    }
}

/// Анимируемое смещение эффекта от эталона (ключи состояний).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FxOffset {
    pub alpha: f32,
    pub brightness: f32,
    pub tint_amount: f32,
}

impl FxOffset {
    pub fn between(base: &Effect, target: &Effect) -> Self {
        Self {
            alpha: target.alpha - base.alpha,
            brightness: target.brightness - base.brightness,
            tint_amount: target.tint_amount - base.tint_amount,
        }
    }
}

impl Lerp for FxOffset {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            alpha: a.alpha + (b.alpha - a.alpha) * t,
            brightness: a.brightness + (b.brightness - a.brightness) * t,
            tint_amount: a.tint_amount + (b.tint_amount - a.tint_amount) * t,
        }
    }
}

/// Итоговое преобразование цвета пикселя (в непремультиплицированном виде).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorXform {
    pub mul: [f32; 3],
    pub add: [f32; 3],
    pub alpha: f32,
}

impl Default for ColorXform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl ColorXform {
    pub const IDENTITY: ColorXform = ColorXform { mul: [1.0; 3], add: [0.0; 3], alpha: 1.0 };

    /// `self` (родитель) применяется после `child`.
    pub fn then_parent(child: &ColorXform, parent: &ColorXform) -> ColorXform {
        let mut mul = [0.0; 3];
        let mut add = [0.0; 3];
        for i in 0..3 {
            mul[i] = child.mul[i] * parent.mul[i];
            add[i] = child.add[i] * parent.mul[i] + parent.add[i];
        }
        ColorXform { mul, add, alpha: child.alpha * parent.alpha }
    }

    pub fn has_add(&self) -> bool {
        self.add.iter().any(|a| *a > 1e-4)
    }

    /// Применение к премультиплицированному пикселю.
    pub fn apply_premul(&self, p: [f32; 4]) -> [f32; 4] {
        let a = p[3];
        [
            (p[0] * self.mul[0] + self.add[0] * a) * self.alpha,
            (p[1] * self.mul[1] + self.add[1] * a) * self.alpha,
            (p[2] * self.mul[2] + self.add[2] * a) * self.alpha,
            a * self.alpha,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_compose() {
        let e = Effect::default();
        assert!(e.is_identity());
        assert_eq!(e.xform(), ColorXform::IDENTITY);
        let half = Effect { alpha: 0.5, ..Default::default() }.xform();
        let c = ColorXform::then_parent(&half, &half);
        assert!((c.alpha - 0.25).abs() < 1e-6);
    }

    #[test]
    fn brightness_and_tint() {
        let white = Effect { brightness: 1.0, ..Default::default() }.xform();
        let p = white.apply_premul([0.2, 0.3, 0.4, 1.0]);
        assert!((p[0] - 1.0).abs() < 1e-5 && (p[2] - 1.0).abs() < 1e-5);
        let red = Effect { tint: [255, 0, 0], tint_amount: 1.0, ..Default::default() }.xform();
        let p = red.apply_premul([0.2, 0.3, 0.4, 0.5]);
        assert!((p[0] - 0.5).abs() < 1e-5 && p[1].abs() < 1e-5);
    }
}
