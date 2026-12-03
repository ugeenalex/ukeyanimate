use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::bend::BendAngles;
use crate::effects::FxOffset;
use crate::transform::Offset;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    /// Удержание значения до следующего ключа (покадровая замена).
    Step,
}

impl Easing {
    pub const ALL: [Easing; 5] = [Easing::Linear, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut, Easing::Step];

    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::EaseInOut => t * t * (3.0 - 2.0 * t),
            Easing::Step => 0.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Easing::Linear => "Linear",
            Easing::EaseIn => "Ease In",
            Easing::EaseOut => "Ease Out",
            Easing::EaseInOut => "Ease In-Out",
            Easing::Step => "Step",
        }
    }
}

pub trait Lerp: Copy + Default {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(a: Vec2, b: Vec2, t: f32) -> Vec2 {
        a.lerp(b, t)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key<T> {
    pub frame: u32,
    pub value: T,
    /// Easing участка от этого ключа до следующего.
    pub easing: Easing,
}

/// Дорожка ключей, всегда отсортированная по кадру, без дубликатов.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track<T> {
    keys: Vec<Key<T>>,
}

impl<T: Lerp> Track<T> {
    pub fn keys(&self) -> &[Key<T>] {
        &self.keys
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    fn find(&self, frame: u32) -> Result<usize, usize> {
        self.keys.binary_search_by_key(&frame, |k| k.frame)
    }

    pub fn get(&self, frame: u32) -> Option<&Key<T>> {
        self.find(frame).ok().map(|i| &self.keys[i])
    }

    pub fn set(&mut self, frame: u32, value: T, easing: Easing) {
        let key = Key { frame, value, easing };
        match self.find(frame) {
            Ok(i) => self.keys[i] = key,
            Err(i) => self.keys.insert(i, key),
        }
    }

    pub fn remove(&mut self, frame: u32) -> bool {
        self.find(frame).map(|i| self.keys.remove(i)).is_ok()
    }

    /// Переносит ключ; существующий ключ в `to` перезаписывается.
    pub fn move_key(&mut self, from: u32, to: u32) {
        if from == to {
            return;
        }
        if let Ok(i) = self.find(from) {
            let k = self.keys.remove(i);
            self.set(to, k.value, k.easing);
        }
    }

    pub fn set_easing(&mut self, frame: u32, easing: Easing) {
        if let Ok(i) = self.find(frame) {
            self.keys[i].easing = easing;
        }
    }

    pub fn sample(&self, frame: f32) -> T {
        match self.keys.as_slice() {
            [] => T::default(),
            [k] => k.value,
            keys => {
                let i = keys.partition_point(|k| (k.frame as f32) <= frame);
                if i == 0 {
                    return keys[0].value;
                }
                if i == keys.len() {
                    return keys[i - 1].value;
                }
                let (a, b) = (&keys[i - 1], &keys[i]);
                let t = (frame - a.frame as f32) / (b.frame - a.frame) as f32;
                T::lerp(a.value, b.value, a.easing.apply(t))
            }
        }
    }
}

/// Копия ключа одной части на одном кадре (по каналам).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyCopy {
    pub pos: Option<(Vec2, Easing)>,
    pub rot: Option<(f32, Easing)>,
    pub scale: Option<(Vec2, Easing)>,
    #[serde(default)]
    pub fx: Option<(FxOffset, Easing)>,
    #[serde(default)]
    pub bend: Option<(BendAngles, Easing)>,
}

/// Все анимируемые каналы одной части в одном состоянии.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartTracks {
    pub pos: Track<Vec2>,
    pub rot: Track<f32>,
    pub scale: Track<Vec2>,
    /// Цветовые эффекты (смещение от эталона).
    #[serde(default)]
    pub fx: Track<FxOffset>,
    /// Углы изгиба по точкам (если у части заданы точки изгиба). Ставится вместе с ключом позы.
    #[serde(default, skip_serializing_if = "Track::is_empty")]
    pub bend: Track<BendAngles>,
}

impl PartTracks {
    pub fn is_empty(&self) -> bool {
        self.pos.is_empty() && self.rot.is_empty() && self.scale.is_empty() && self.fx.is_empty() && self.bend.is_empty()
    }

    pub fn sample(&self, frame: f32) -> Offset {
        Offset { pos: self.pos.sample(frame), rot: self.rot.sample(frame), scale: self.scale.sample(frame) }
    }

    /// Ключ на все каналы сразу (UI работает с «ключом части», а не канала).
    pub fn set_key(&mut self, frame: u32, off: Offset, easing: Easing) {
        self.pos.set(frame, off.pos, easing);
        self.rot.set(frame, off.rot, easing);
        self.scale.set(frame, off.scale, easing);
    }

    pub fn remove_key(&mut self, frame: u32) {
        self.pos.remove(frame);
        self.rot.remove(frame);
        self.scale.remove(frame);
        self.fx.remove(frame);
        self.bend.remove(frame);
    }

    pub fn move_key(&mut self, from: u32, to: u32) {
        self.pos.move_key(from, to);
        self.rot.move_key(from, to);
        self.scale.move_key(from, to);
        self.fx.move_key(from, to);
        self.bend.move_key(from, to);
    }

    pub fn set_easing(&mut self, frame: u32, easing: Easing) {
        self.pos.set_easing(frame, easing);
        self.rot.set_easing(frame, easing);
        self.scale.set_easing(frame, easing);
        self.fx.set_easing(frame, easing);
        self.bend.set_easing(frame, easing);
    }

    pub fn easing_at(&self, frame: u32) -> Option<Easing> {
        self.pos
            .get(frame)
            .or(self.scale.get(frame))
            .map(|k| k.easing)
            .or(self.rot.get(frame).map(|k| k.easing))
            .or(self.fx.get(frame).map(|k| k.easing))
            .or(self.bend.get(frame).map(|k| k.easing))
    }

    pub fn has_key(&self, frame: u32) -> bool {
        self.pos.get(frame).is_some()
            || self.rot.get(frame).is_some()
            || self.scale.get(frame).is_some()
            || self.fx.get(frame).is_some()
            || self.bend.get(frame).is_some()
    }

    pub fn copy_key(&self, frame: u32) -> Option<KeyCopy> {
        let k = KeyCopy {
            pos: self.pos.get(frame).map(|k| (k.value, k.easing)),
            rot: self.rot.get(frame).map(|k| (k.value, k.easing)),
            scale: self.scale.get(frame).map(|k| (k.value, k.easing)),
            fx: self.fx.get(frame).map(|k| (k.value, k.easing)),
            bend: self.bend.get(frame).map(|k| (k.value, k.easing)),
        };
        (k.pos.is_some() || k.rot.is_some() || k.scale.is_some() || k.fx.is_some() || k.bend.is_some()).then_some(k)
    }

    /// Вставка заменяет ключ на кадре целиком.
    pub fn paste_key(&mut self, frame: u32, k: &KeyCopy) {
        self.remove_key(frame);
        if let Some((v, e)) = k.pos {
            self.pos.set(frame, v, e);
        }
        if let Some((v, e)) = k.rot {
            self.rot.set(frame, v, e);
        }
        if let Some((v, e)) = k.scale {
            self.scale.set(frame, v, e);
        }
        if let Some((v, e)) = k.fx {
            self.fx.set(frame, v, e);
        }
        if let Some((v, e)) = k.bend {
            self.bend.set(frame, v, e);
        }
    }

    /// Отсортированный список кадров, где есть хоть один ключ.
    pub fn key_frames(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .pos
            .keys()
            .iter()
            .map(|k| k.frame)
            .chain(self.rot.keys().iter().map(|k| k.frame))
            .chain(self.scale.keys().iter().map(|k| k.frame))
            .chain(self.fx.keys().iter().map(|k| k.frame))
            .chain(self.bend.keys().iter().map(|k| k.frame))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_interpolates_and_clamps() {
        let mut t = Track::<f32>::default();
        t.set(10, 10.0, Easing::Linear);
        t.set(0, 0.0, Easing::Linear);
        assert_eq!(t.sample(-5.0), 0.0);
        assert_eq!(t.sample(5.0), 5.0);
        assert_eq!(t.sample(20.0), 10.0);
    }

    #[test]
    fn step_holds_value() {
        let mut t = Track::<f32>::default();
        t.set(0, 1.0, Easing::Step);
        t.set(4, 2.0, Easing::Linear);
        assert_eq!(t.sample(3.9), 1.0);
        assert_eq!(t.sample(4.0), 2.0);
    }

    #[test]
    fn copy_paste_key() {
        let mut t = PartTracks::default();
        t.set_key(2, Offset { pos: Vec2::new(1.0, 2.0), rot: 0.5, scale: Vec2::ZERO }, Easing::Step);
        let k = t.copy_key(2).unwrap();
        t.paste_key(10, &k);
        assert_eq!(t.key_frames(), vec![2, 10]);
        assert_eq!(t.easing_at(10), Some(Easing::Step));
        assert!(t.copy_key(5).is_none());
    }

    #[test]
    fn move_key_overwrites() {
        let mut t = Track::<f32>::default();
        t.set(0, 1.0, Easing::Linear);
        t.set(5, 2.0, Easing::Linear);
        t.move_key(0, 5);
        assert_eq!(t.keys().len(), 1);
        assert_eq!(t.sample(0.0), 1.0);
    }
}
