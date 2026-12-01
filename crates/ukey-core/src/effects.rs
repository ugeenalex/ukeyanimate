//! Эффекты части. Цветовые — прозрачность, яркость, тон (как Colour effect в Animate) —
//! сводятся к аффинному преобразованию цвета `rgb' = rgb·mul + add`, `a' = a·alpha`,
//! поэтому эффекты групп просто компонуются вниз по дереву. Остальные (размытие, пикселизация,
//! тень, контур, градиент) считаются CPU-рендером в `export`.

use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

use crate::anim::Lerp;

/// Градиентная прозрачность: непрозрачно у `from`, прозрачно у `to` (координаты части).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GradientMask {
    pub on: bool,
    pub from: Vec2,
    pub to: Vec2,
    /// Маска части со спрайтом действует и на её детей. У группы — всегда.
    pub affect_children: bool,
}

impl Default for GradientMask {
    fn default() -> Self {
        Self { on: false, from: Vec2::ZERO, to: Vec2::new(0.0, 50.0), affect_children: false }
    }
}

/// Тень от слоя: силуэт части вместе с содержимым, сдвинутый, размытый и залитый цветом.
/// Рисуется под первым элементом поддерева в порядке отрисовки.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropShadow {
    pub on: bool,
    pub color: [u8; 3],
    /// 0..1
    pub opacity: f32,
    /// Направление в мировых координатах, радианы: 0 — вправо, π/2 — вниз.
    pub angle: f32,
    /// Сдвиг в мировых пикселях.
    pub distance: f32,
    /// Размытие в пикселях (≈ 2σ гауссова размытия), 0 — резкая тень.
    pub blur: f32,
    /// Дочерние части тоже отбрасывают тень. У группы — всегда.
    pub children: bool,
    /// Тень видна только поверх того, что нарисовано под ней (ниже по z).
    pub clip: bool,
}

impl Default for DropShadow {
    fn default() -> Self {
        Self { on: false, color: [0, 0, 0], opacity: 0.5, angle: std::f32::consts::FRAC_PI_4, distance: 6.0, blur: 6.0, children: true, clip: false }
    }
}

impl DropShadow {
    /// Сдвиг тени в мире.
    pub fn offset(&self) -> Vec2 {
        Vec2::from_angle(self.angle) * self.distance
    }

    /// Насколько размытие расширяет силуэт (≈ 3σ).
    pub fn spread(&self) -> f32 {
        self.blur.max(0.0) * 1.5
    }
}

/// Где лежит контур относительно края силуэта.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutlinePos {
    #[default]
    Outside,
    Center,
    Inside,
}

/// Контур по силуэту части (вместе с содержимым, если `children`).
/// Внешний рисуется под поддеревом, по центру и внутренний — поверх него.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outline {
    pub on: bool,
    pub color: [u8; 3],
    /// Толщина в мировых пикселях.
    pub width: f32,
    pub position: OutlinePos,
    /// Дочерние части входят в силуэт. У группы — всегда.
    pub children: bool,
}

impl Default for Outline {
    fn default() -> Self {
        Self { on: false, color: [20, 20, 24], width: 3.0, position: OutlinePos::Outside, children: true }
    }
}

impl Outline {
    /// Рисуется поверх поддерева (иначе — под ним).
    pub fn on_top(&self) -> bool {
        self.position != OutlinePos::Outside
    }

    /// Насколько контур выходит за силуэт.
    pub fn spread(&self) -> f32 {
        match self.position {
            OutlinePos::Outside => self.width,
            OutlinePos::Center => self.width * 0.5,
            OutlinePos::Inside => 0.0,
        }
        .max(0.0)
            + 1.0
    }
}

/// Маска, готовая к применению: мир → координаты владельца.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    pub world_to_local: Affine2,
    pub from: Vec2,
    pub to: Vec2,
}

impl Mask {
    /// Множитель прозрачности в мировой точке.
    pub fn factor(&self, world: Vec2) -> f32 {
        let p = self.world_to_local.transform_point2(world);
        let d = self.to - self.from;
        let len2 = d.length_squared();
        if len2 < 1e-6 {
            return 1.0;
        }
        let t = ((p - self.from).dot(d) / len2).clamp(0.0, 1.0);
        // плавный переход (smoothstep), чтобы стык не был заметен
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

/// Произведение множителей нескольких масок.
pub fn mask_factor(masks: &[Mask], world: Vec2) -> f32 {
    masks.iter().fold(1.0, |a, m| a * m.factor(world))
}

/// Эффект в файле. Флаги `*_on` появились не сразу: если флага в файле нет,
/// эффект считается включённым, когда его значение отличается от нейтрального.
/// Если флаг записан — он главнее значения (выключенный эффект хранит своё значение).
#[derive(Deserialize)]
#[serde(default)]
struct EffectFile {
    alpha_on: Option<bool>,
    brightness_on: Option<bool>,
    tint_on: Option<bool>,
    blur_on: Option<bool>,
    pixelate_on: bool,
    alpha: f32,
    brightness: f32,
    tint: [u8; 3],
    tint_amount: f32,
    blur: f32,
    pixelate: f32,
    gradient: GradientMask,
    shadow: DropShadow,
    outline: Outline,
}

impl Default for EffectFile {
    fn default() -> Self {
        let d = Effect::default();
        Self {
            alpha_on: None,
            brightness_on: None,
            tint_on: None,
            blur_on: None,
            pixelate_on: false,
            alpha: d.alpha,
            brightness: d.brightness,
            tint: d.tint,
            tint_amount: d.tint_amount,
            blur: d.blur,
            pixelate: d.pixelate,
            gradient: d.gradient,
            shadow: d.shadow,
            outline: d.outline,
        }
    }
}

impl From<EffectFile> for Effect {
    fn from(f: EffectFile) -> Self {
        Effect {
            alpha_on: f.alpha_on.unwrap_or((f.alpha - 1.0).abs() > 1e-4),
            brightness_on: f.brightness_on.unwrap_or(f.brightness.abs() > 1e-4),
            tint_on: f.tint_on.unwrap_or(f.tint_amount.abs() > 1e-4),
            blur_on: f.blur_on.unwrap_or(f.blur > 1e-3),
            pixelate_on: f.pixelate_on,
            alpha: f.alpha,
            brightness: f.brightness,
            tint: f.tint,
            tint_amount: f.tint_amount,
            blur: f.blur,
            pixelate: f.pixelate,
            gradient: f.gradient,
            shadow: f.shadow,
            outline: f.outline,
        }
    }
}

/// Эффект, заданный на части (в эталоне).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, from = "EffectFile")]
pub struct Effect {
    /// Включённость эффектов (как галочки стилей слоя в Photoshop). Значения сохраняются и при выключении.
    pub alpha_on: bool,
    pub brightness_on: bool,
    pub tint_on: bool,
    pub blur_on: bool,
    pub pixelate_on: bool,
    /// 0..1
    pub alpha: f32,
    /// -1..1: минус — к чёрному, плюс — к белому.
    pub brightness: f32,
    pub tint: [u8; 3],
    /// 0..1 — доля тона.
    pub tint_amount: f32,
    /// Размытие слоя в мировых пикселях (≈ 2σ), действует и на потомков.
    pub blur: f32,
    /// Размер «пикселя» в мировых пикселях; сетка — от левого верхнего угла холста.
    /// Действует и на потомков. Выключенный эффект — 0.
    pub pixelate: f32,
    pub gradient: GradientMask,
    pub shadow: DropShadow,
    pub outline: Outline,
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            alpha_on: false,
            brightness_on: false,
            tint_on: false,
            blur_on: false,
            pixelate_on: false,
            alpha: 1.0,
            brightness: 0.0,
            tint: [255, 80, 80],
            tint_amount: 0.0,
            blur: 0.0,
            pixelate: 8.0,
            gradient: GradientMask::default(),
            shadow: DropShadow::default(),
            outline: Outline::default(),
        }
    }
}

impl Effect {
    /// Значения с учётом галочек: выключенный эффект не действует.
    pub fn active(&self) -> Effect {
        let d = Effect::default();
        Effect {
            alpha: if self.alpha_on { self.alpha } else { d.alpha },
            brightness: if self.brightness_on { self.brightness } else { d.brightness },
            tint_amount: if self.tint_on { self.tint_amount } else { d.tint_amount },
            blur: if self.blur_on { self.blur } else { d.blur },
            // у пикселизации нейтральное значение не совпадает со стартовым (8 px)
            pixelate: if self.pixelate_on { self.pixelate } else { 0.0 },
            ..*self
        }
    }

    pub fn is_identity(&self) -> bool {
        let a = self.active();
        (a.alpha - 1.0).abs() < 1e-4
            && a.brightness.abs() < 1e-4
            && a.tint_amount.abs() < 1e-4
            && a.blur < 1e-3
            && a.pixelate <= 1.0
            && !self.gradient.on
            && !self.shadow.on
            && !self.outline.on
    }

    /// Активные значения плюс смещение ключей состояния.
    pub fn with(&self, off: &FxOffset) -> Effect {
        let a = self.active();
        Effect {
            alpha: (a.alpha + off.alpha).clamp(0.0, 1.0),
            brightness: (a.brightness + off.brightness).clamp(-1.0, 1.0),
            tint_amount: (a.tint_amount + off.tint_amount).clamp(0.0, 1.0),
            blur: (a.blur + off.blur).max(0.0),
            pixelate: (a.pixelate + off.pixelate).max(0.0),
            alpha_on: true,
            brightness_on: true,
            tint_on: true,
            blur_on: true,
            pixelate_on: true,
            ..*self
        }
    }

    pub fn xform(&self) -> ColorXform {
        let e = self.active();
        let (t_amount, bright, alpha) = (e.tint_amount, e.brightness, e.alpha);
        // тон: смешать с цветом; яркость: смешать с белым или чёрным
        let t = t_amount;
        let c = self.tint.map(|v| v as f32 / 255.0);
        let mut mul = [1.0 - t; 3];
        let mut add = [c[0] * t, c[1] * t, c[2] * t];
        let b = bright;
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
        ColorXform { mul, add, alpha }
    }
}

/// Анимируемое смещение эффекта от эталона (ключи состояний).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FxOffset {
    pub alpha: f32,
    pub brightness: f32,
    pub tint_amount: f32,
    pub blur: f32,
    pub pixelate: f32,
}

impl FxOffset {
    /// Смещение от активных значений эталона до `target` (его значения считаются действующими).
    pub fn between(base: &Effect, target: &Effect) -> Self {
        let b = base.active();
        Self {
            alpha: target.alpha - b.alpha,
            brightness: target.brightness - b.brightness,
            tint_amount: target.tint_amount - b.tint_amount,
            blur: target.blur - b.blur,
            pixelate: target.pixelate - b.pixelate,
        }
    }
}

impl Lerp for FxOffset {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            alpha: a.alpha + (b.alpha - a.alpha) * t,
            brightness: a.brightness + (b.brightness - a.brightness) * t,
            tint_amount: a.tint_amount + (b.tint_amount - a.tint_amount) * t,
            blur: a.blur + (b.blur - a.blur) * t,
            pixelate: a.pixelate + (b.pixelate - a.pixelate) * t,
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
    fn gradient_mask() {
        let m = Mask { world_to_local: Affine2::IDENTITY, from: Vec2::new(0.0, 0.0), to: Vec2::new(0.0, 10.0) };
        assert!((m.factor(Vec2::new(3.0, -5.0)) - 1.0).abs() < 1e-6);
        assert!((m.factor(Vec2::new(0.0, 5.0)) - 0.5).abs() < 1e-6);
        assert!(m.factor(Vec2::new(0.0, 20.0)).abs() < 1e-6);
    }

    #[test]
    fn identity_and_compose() {
        let e = Effect::default();
        assert!(e.is_identity());
        assert_eq!(e.xform(), ColorXform::IDENTITY);
        let half = Effect { alpha: 0.5, alpha_on: true, ..Default::default() }.xform();
        // выключенный эффект не действует
        assert_eq!(Effect { alpha: 0.5, ..Default::default() }.xform(), ColorXform::IDENTITY);
        let c = ColorXform::then_parent(&half, &half);
        assert!((c.alpha - 0.25).abs() < 1e-6);
    }

    #[test]
    fn brightness_and_tint() {
        let white = Effect { brightness: 1.0, brightness_on: true, ..Default::default() }.xform();
        let p = white.apply_premul([0.2, 0.3, 0.4, 1.0]);
        assert!((p[0] - 1.0).abs() < 1e-5 && (p[2] - 1.0).abs() < 1e-5);
        let red = Effect { tint: [255, 0, 0], tint_amount: 1.0, tint_on: true, ..Default::default() }.xform();
        let p = red.apply_premul([0.2, 0.3, 0.4, 0.5]);
        assert!((p[0] - 0.5).abs() < 1e-5 && p[1].abs() < 1e-5);
    }

    #[test]
    fn disabled_effect_stays_disabled() {
        // выключенное размытие со значением 9 — так сохраняет программа
        let e: Effect = serde_json::from_str(r#"{"blur_on": false, "blur": 9.0, "tint_on": false, "tint_amount": 0.5}"#).unwrap();
        assert!(!e.blur_on && !e.tint_on);
        assert_eq!(e.blur, 9.0);
        // старый файл без флагов: эффект с ненейтральным значением включается
        let old: Effect = serde_json::from_str(r#"{"alpha": 0.5, "tint_amount": 0.0}"#).unwrap();
        assert!(old.alpha_on && !old.tint_on && !old.blur_on);
        // сохранение и чтение не меняют эффект
        let back: Effect = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }
}
