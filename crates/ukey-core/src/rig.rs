use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};
use slotmap::{new_key_type, SecondaryMap, SlotMap};

use crate::anim::PartTracks;
use crate::bend::{BendAngles, Deform};
use crate::effects::{ColorXform, DropShadow, Effect, FxOffset, Mask, Outline};
use crate::transform::{Offset, Transform};

new_key_type! {
    pub struct PartId;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub parent: Option<PartId>,
    /// Порядок обхода детей. Итоговый порядок отрисовки задаёт `z`, при равенстве — порядок обхода.
    pub children: Vec<PartId>,
    /// Путь к изображению (относительно файла проекта, если возможно). `None` — пустой узел-группа.
    pub sprite: Option<String>,
    /// Точка вращения в пикселях изображения.
    pub pivot: Vec2,
    pub base: Transform,
    pub z: i32,
    pub visible: bool,
    /// Цвет слоя (полоска в списке, рамка выделения). `None` — из палитры по порядку.
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    /// Закреплённый слой нельзя выбрать и двигать во вьюпорте.
    #[serde(default)]
    pub locked: bool,
    /// Свёрнута в списке слоёв (дети скрыты в таймлайне).
    #[serde(default)]
    pub collapsed: bool,
    /// Цветовой эффект части; действует и на потомков.
    #[serde(default)]
    pub effect: Effect,
    /// Точки изгиба в пикселях изображения (основание первым). Меньше двух — изгиба нет.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bend: Vec<Vec2>,
    /// Слой-маска: картинка не рисуется, а обрезает всё, что вложено внутрь (как папка).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mask: bool,
}

impl Part {
    /// Можно ли сгибать часть: есть картинка и хотя бы две точки.
    pub fn bendable(&self) -> bool {
        self.sprite.is_some() && self.bend.len() >= 2
    }
}

/// Палитра цветов слоёв по умолчанию.
pub const LAYER_PALETTE: [[u8; 3]; 8] =
    [[77, 208, 225], [186, 104, 200], [255, 213, 79], [102, 187, 106], [255, 112, 67], [66, 165, 245], [255, 138, 101], [240, 98, 146]];

/// Отличия состояния от эталона. `None` = берётся значение эталона.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub sprite: Option<String>,
    pub visible: Option<bool>,
    pub z: Option<i32>,
}

impl Override {
    pub fn is_empty(&self) -> bool {
        self.sprite.is_none() && self.visible.is_none() && self.z.is_none()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub name: String,
    /// Длина в кадрах.
    pub length: u32,
    pub looped: bool,
    pub overrides: SecondaryMap<PartId, Override>,
    pub tracks: SecondaryMap<PartId, PartTracks>,
}

impl State {
    pub fn new(name: impl Into<String>, length: u32) -> Self {
        Self { name: name.into(), length: length.max(1), looped: true, overrides: SecondaryMap::new(), tracks: SecondaryMap::new() }
    }

    pub fn tracks_mut(&mut self, id: PartId) -> &mut PartTracks {
        if !self.tracks.contains_key(id) {
            self.tracks.insert(id, PartTracks::default());
        }
        &mut self.tracks[id]
    }

    pub fn override_mut(&mut self, id: PartId) -> &mut Override {
        if !self.overrides.contains_key(id) {
            self.overrides.insert(id, Override::default());
        }
        &mut self.overrides[id]
    }

    /// Последний кадр, на котором есть хоть один ключ.
    pub fn last_key_frame(&self) -> Option<u32> {
        self.tracks.values().filter_map(|t| t.key_frames().last().copied()).max()
    }

    /// Убирает пустые записи, чтобы файл проекта не разрастался.
    pub fn compact(&mut self) {
        self.overrides.retain(|_, o| !o.is_empty());
        self.tracks.retain(|_, t| !t.is_empty());
    }
}

#[derive(Clone, Debug)]
pub struct DrawItem<'a> {
    pub part: PartId,
    pub sprite: &'a str,
    pub world: Affine2,
    /// Итоговый цветовой эффект с учётом родителей.
    pub color: ColorXform,
    /// Градиентные маски части и её родителей.
    pub masks: Vec<Mask>,
    /// Тени и контуры, в силуэт которых входит элемент: от внешней части к самой части.
    pub layers: Vec<LayerOwner>,
    /// Итоговое размытие с учётом родителей, мировые пиксели (0 — резко).
    pub blur: f32,
    /// Итоговый размер пикселя пикселизации (крупнейший из своего и родителей), 0 — нет.
    pub pixelate: f32,
    /// Изгиб картинки по точкам; `None` — картинка рисуется как есть.
    pub deform: Option<Deform>,
    /// Слои-маски предков: элемент виден только там, где непрозрачны их картинки.
    pub clips: Vec<Clip<'a>>,
}

/// Маска-картинка: альфа спрайта `sprite` в точке `world_to_local · p` умножает прозрачность.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip<'a> {
    pub sprite: &'a str,
    pub world_to_local: Affine2,
}

impl<'a> DrawItem<'a> {
    /// Все картинки, нужные для отрисовки элемента: своя и масок.
    pub fn sprites(&self) -> impl Iterator<Item = &'a str> + '_ {
        std::iter::once(self.sprite).chain(self.clips.iter().map(|c| c.sprite))
    }
}

/// Эффект по силуэту поддерева.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerFx {
    Shadow(DropShadow),
    Outline(Outline),
}

/// Часть с тенью или контуром, в поддереве которой лежит элемент.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerOwner {
    pub part: PartId,
    pub fx: LayerFx,
}

/// Что наследуется при обходе дерева.
struct Visit<'a> {
    id: PartId,
    world: Affine2,
    color: ColorXform,
    masks: Vec<Mask>,
    clips: Vec<Clip<'a>>,
    layers: Vec<LayerOwner>,
    blur: f32,
    pixelate: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rig {
    pub parts: SlotMap<PartId, Part>,
    pub roots: Vec<PartId>,
    pub states: Vec<State>,
}

impl Rig {
    // ---------- структура ----------

    pub fn add_part(&mut self, name: impl Into<String>, sprite: Option<String>, pivot: Vec2, parent: Option<PartId>) -> PartId {
        let parent = parent.filter(|p| self.parts.contains_key(*p));
        let id = self.parts.insert(Part {
            name: name.into(),
            parent,
            children: Vec::new(),
            sprite,
            pivot,
            base: Transform { pos: pivot, ..Default::default() },
            z: 0,
            visible: true,
            color: Some(LAYER_PALETTE[self.parts.len() % LAYER_PALETTE.len()]),
            locked: false,
            collapsed: false,
            effect: Effect::default(),
            bend: Vec::new(),
            mask: false,
        });
        self.siblings_mut(parent).push(id);
        id
    }

    fn siblings_mut(&mut self, parent: Option<PartId>) -> &mut Vec<PartId> {
        match parent {
            Some(p) => &mut self.parts[p].children,
            None => &mut self.roots,
        }
    }

    pub fn siblings(&self, parent: Option<PartId>) -> &[PartId] {
        match parent {
            Some(p) => &self.parts[p].children,
            None => &self.roots,
        }
    }

    /// Удаляет часть вместе с потомками и чистит все ссылки из состояний.
    pub fn remove_part(&mut self, id: PartId) {
        let Some(part) = self.parts.get(id) else { return };
        let parent = part.parent;
        self.siblings_mut(parent).retain(|c| *c != id);
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(p) = self.parts.remove(cur) {
                stack.extend(p.children);
            }
            for s in &mut self.states {
                s.overrides.remove(cur);
                s.tracks.remove(cur);
            }
        }
    }

    /// `true`, если `ancestor` — предок `id` (или совпадает с ним).
    pub fn is_ancestor(&self, ancestor: PartId, id: PartId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            cur = self.parts.get(c).and_then(|p| p.parent);
        }
        false
    }

    /// Перепривязка с сохранением мировой позиции в базовой позе.
    pub fn reparent(&mut self, id: PartId, new_parent: Option<PartId>, index: Option<usize>) -> bool {
        if !self.parts.contains_key(id) {
            return false;
        }
        if let Some(np) = new_parent {
            if !self.parts.contains_key(np) || self.is_ancestor(id, np) {
                return false;
            }
        }
        let world = self.base_world(id);
        let old_parent = self.parts[id].parent;
        self.siblings_mut(old_parent).retain(|c| *c != id);

        let siblings = self.siblings_mut(new_parent);
        let idx = index.unwrap_or(siblings.len()).min(siblings.len());
        siblings.insert(idx, id);

        let parent_world = new_parent.map_or(Affine2::IDENTITY, |p| self.base_world(p));
        let part = &mut self.parts[id];
        part.parent = new_parent;
        part.base = Transform::from_affine(parent_world.inverse() * world, part.pivot);
        true
    }

    /// Сдвиг среди соседей (порядок обхода).
    pub fn move_sibling(&mut self, id: PartId, delta: i32) {
        let parent = self.parts[id].parent;
        let sib = self.siblings_mut(parent);
        if let Some(i) = sib.iter().position(|c| *c == id) {
            let j = (i as i32 + delta).clamp(0, sib.len() as i32 - 1) as usize;
            sib.swap(i, j);
        }
    }

    /// Переносит `id` к соседям `target` — перед ним или после — с сохранением мировой позиции.
    pub fn place_near(&mut self, id: PartId, target: PartId, after: bool) -> bool {
        if id == target || !self.parts.contains_key(target) {
            return false;
        }
        let parent = self.parts[target].parent;
        if self.parts[id].parent != parent && !self.reparent(id, parent, None) {
            return false;
        }
        let sib = self.siblings_mut(parent);
        sib.retain(|c| *c != id);
        let i = sib.iter().position(|c| *c == target).map_or(sib.len(), |i| if after { i + 1 } else { i });
        sib.insert(i, id);
        true
    }

    /// Обход дерева без потомков свёрнутых частей: (id, глубина).
    pub fn walk_visible(&self) -> Vec<(PartId, usize)> {
        self.walk(true)
    }

    /// Обход в глубину: (id, глубина).
    pub fn walk_tree(&self) -> Vec<(PartId, usize)> {
        self.walk(false)
    }

    fn walk(&self, skip_collapsed: bool) -> Vec<(PartId, usize)> {
        let mut out = Vec::with_capacity(self.parts.len());
        let mut stack: Vec<(PartId, usize)> = self.roots.iter().rev().map(|r| (*r, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            out.push((id, depth));
            if let Some(p) = self.parts.get(id).filter(|p| !(skip_collapsed && p.collapsed)) {
                stack.extend(p.children.iter().rev().map(|c| (*c, depth + 1)));
            }
        }
        out
    }

    /// Цвет слоя с учётом палитры по умолчанию.
    pub fn color_of(&self, id: PartId) -> [u8; 3] {
        self.parts[id].color.unwrap_or_else(|| {
            let i = self.walk_tree().iter().position(|(p, _)| *p == id).unwrap_or(0);
            LAYER_PALETTE[i % LAYER_PALETTE.len()]
        })
    }

    /// Закреплён ли слой (сам или любой предок).
    pub fn locked_of(&self, id: PartId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let Some(p) = self.parts.get(c) else { return false };
            if p.locked {
                return true;
            }
            cur = p.parent;
        }
        false
    }

    /// Открепляет слой вместе с закреплёнными предками: иначе он остался бы недоступен.
    pub fn unlock(&mut self, id: PartId) {
        let mut cur = Some(id);
        while let Some(p) = cur.and_then(|c| self.parts.get_mut(c)) {
            p.locked = false;
            cur = p.parent;
        }
    }

    // ---------- вычисление позы ----------

    /// Локальная трансформация части. `state = None` — эталон.
    pub fn local(&self, id: PartId, state: Option<&State>, frame: f32) -> Transform {
        let part = &self.parts[id];
        match state.and_then(|s| s.tracks.get(id)) {
            Some(tr) => tr.sample(frame).apply(&part.base),
            None => part.base,
        }
    }

    /// Углы изгиба части на кадре (в эталоне изгиба нет).
    pub fn bend_of(&self, id: PartId, state: Option<&State>, frame: f32) -> BendAngles {
        state.and_then(|s| s.tracks.get(id)).map(|t| t.bend.sample(frame)).unwrap_or_default()
    }

    pub fn world(&self, id: PartId, state: Option<&State>, frame: f32) -> Affine2 {
        let part = &self.parts[id];
        let local = self.local(id, state, frame).to_affine(part.pivot);
        match part.parent {
            Some(p) => self.world(p, state, frame) * local,
            None => local,
        }
    }

    pub fn parent_world(&self, id: PartId, state: Option<&State>, frame: f32) -> Affine2 {
        self.parts[id].parent.map_or(Affine2::IDENTITY, |p| self.world(p, state, frame))
    }

    pub fn base_world(&self, id: PartId) -> Affine2 {
        self.world(id, None, 0.0)
    }

    pub fn sprite_of<'a>(&'a self, id: PartId, state: Option<&'a State>) -> Option<&'a str> {
        let o = state.and_then(|s| s.overrides.get(id));
        o.and_then(|o| o.sprite.as_deref()).or(self.parts[id].sprite.as_deref())
    }

    pub fn visible_of(&self, id: PartId, state: Option<&State>) -> bool {
        let o = state.and_then(|s| s.overrides.get(id));
        o.and_then(|o| o.visible).unwrap_or(self.parts[id].visible)
    }

    /// Видна ли часть вместе со всеми предками.
    pub fn shown(&self, id: PartId, state: Option<&State>) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let Some(p) = self.parts.get(c) else { return false };
            if !self.visible_of(c, state) {
                return false;
            }
            cur = p.parent;
        }
        true
    }

    pub fn z_of(&self, id: PartId, state: Option<&State>) -> i32 {
        let o = state.and_then(|s| s.overrides.get(id));
        o.and_then(|o| o.z).unwrap_or(self.parts[id].z)
    }

    /// Итоговый список отрисовки (от дальнего к ближнему). Общий для вьюпорта, onion skin и экспорта.
    pub fn evaluate<'a>(&'a self, state: Option<&'a State>, frame: f32) -> Vec<DrawItem<'a>> {
        let mut out: Vec<(i32, usize, DrawItem<'a>)> = Vec::with_capacity(self.parts.len());
        let mut stack: Vec<Visit> = self
            .roots
            .iter()
            .rev()
            .map(|r| Visit {
                id: *r,
                world: Affine2::IDENTITY,
                color: ColorXform::IDENTITY,
                masks: Vec::new(),
                clips: Vec::new(),
                layers: Vec::new(),
                blur: 0.0,
                pixelate: 0.0,
            })
            .collect();
        while let Some(Visit { id, world: parent, color: parent_color, mut masks, mut clips, mut layers, blur: parent_blur, pixelate: parent_pixelate }) =
            stack.pop()
        {
            // Невидимая часть скрывает и потомков — как у слоёв в редакторах.
            if !self.visible_of(id, state) {
                continue;
            }
            let part = &self.parts[id];
            let world = parent * self.local(id, state, frame).to_affine(part.pivot);
            let effect = self.effect_of(id, state, frame);
            let color = ColorXform::then_parent(&effect.xform(), &parent_color);
            // размытия складываются как гауссы: σ² суммируются
            let active = effect.active();
            let blur = (parent_blur * parent_blur + active.blur * active.blur).sqrt();
            // вложенная пикселизация не дробит крупную: берётся крупнейший пиксель
            let pixelate = parent_pixelate.max(active.pixelate);
            let g = part.effect.gradient;
            let own = g.on.then(|| Mask { world_to_local: world.inverse(), from: g.from, to: g.to });
            let sprite = self.sprite_of(id, state);
            // тень и контур: по силуэту части, а если так задано (или это группа) — и детей
            let fx = part.effect;
            let own_layers: Vec<(LayerOwner, bool)> = [
                fx.shadow.on.then_some((LayerOwner { part: id, fx: LayerFx::Shadow(fx.shadow) }, fx.shadow.children)),
                fx.outline.on.then_some((LayerOwner { part: id, fx: LayerFx::Outline(fx.outline) }, fx.outline.children)),
            ]
            .into_iter()
            .flatten()
            .collect();
            // маска сама не рисуется: её картинка обрезает потомков
            let clip = sprite.filter(|_| part.mask).map(|sprite| Clip { sprite, world_to_local: world.inverse() });
            if let Some(sprite) = sprite.filter(|_| color.alpha > 0.0 && clip.is_none()) {
                let mut item_masks = masks.clone();
                item_masks.extend(own);
                let order = out.len();
                let mut item_layers = layers.clone();
                item_layers.extend(own_layers.iter().map(|(o, _)| *o));
                let angles = self.bend_of(id, state, frame);
                let deform = (part.bendable() && !angles.is_zero()).then(|| Deform { points: part.bend.clone(), angles });
                let item = DrawItem { part: id, sprite, world, color, masks: item_masks, clips: clips.clone(), layers: item_layers, blur, pixelate, deform };
                out.push((self.z_of(id, state), order, item));
            }
            // детям маска передаётся, если это группа или так задано
            // маска ведёт себя как группа
            let group = sprite.is_none() || clip.is_some();
            if g.affect_children || group {
                masks.extend(own);
            }
            clips.extend(clip);
            layers.extend(own_layers.iter().filter(|(_, children)| *children || group).map(|(o, _)| *o));
            stack.extend(part.children.iter().rev().map(|c| Visit {
                id: *c,
                world,
                color,
                masks: masks.clone(),
                clips: clips.clone(),
                layers: layers.clone(),
                blur,
                pixelate,
            }));
        }
        out.sort_by_key(|(z, order, _)| (*z, *order));
        out.into_iter().map(|(_, _, d)| d).collect()
    }

    /// Собственный эффект части с учётом ключей состояния (без родителей).
    pub fn effect_of(&self, id: PartId, state: Option<&State>, frame: f32) -> Effect {
        let base = self.parts[id].effect;
        match state.and_then(|s| s.tracks.get(id)).filter(|t| !t.fx.is_empty()) {
            Some(t) => base.with(&t.fx.sample(frame)),
            None => base,
        }
    }

    /// В эталоне меняет эффект части, в состоянии — ставит ключ эффекта на `frame`.
    pub fn set_effect(&mut self, id: PartId, state: Option<usize>, frame: u32, e: Effect) {
        match state {
            None => self.parts[id].effect = e,
            Some(si) => {
                // цвет тона не анимируется — он общий для всех состояний
                self.parts[id].effect.tint = e.tint;
                let off = FxOffset::between(&self.parts[id].effect, &e);
                let st = &mut self.states[si];
                st.length = st.length.max(frame + 1);
                let tracks = st.tracks_mut(id);
                let easing = tracks.easing_at(frame).unwrap_or_default();
                tracks.fx.set(frame, off, easing);
            }
        }
    }

    // ---------- редактирование позы ----------

    /// Устанавливает итоговую локальную трансформацию части.
    /// В эталоне меняет базу, в состоянии — ставит ключ на `frame`.
    pub fn set_local(&mut self, id: PartId, state: Option<usize>, frame: u32, t: Transform) {
        match state {
            None => self.parts[id].base = t,
            Some(si) => {
                let base = self.parts[id].base;
                let off = Offset::between(&base, &t);
                let state = &mut self.states[si];
                // ключ за маркером конца сдвигает конец анимации
                state.length = state.length.max(frame + 1);
                let tracks = state.tracks_mut(id);
                let easing = tracks.easing_at(frame).unwrap_or_default();
                tracks.set_key(frame, off, easing);
                // ключ части один на все каналы: изгиб фиксируется вместе с позой
                if self.parts[id].bendable() && tracks.bend.get(frame).is_none() {
                    let bend = tracks.bend.sample(frame as f32);
                    tracks.bend.set(frame, bend, easing);
                }
            }
        }
    }

    /// Изгиб части в состоянии: ключ на кадре (вместе с текущей позой, если её ключа там нет).
    pub fn set_bend(&mut self, id: PartId, si: usize, frame: u32, angles: BendAngles) {
        let off = self.states[si].tracks.get(id).map(|t| t.sample(frame as f32)).unwrap_or_default();
        let state = &mut self.states[si];
        state.length = state.length.max(frame + 1);
        let tracks = state.tracks_mut(id);
        let easing = tracks.easing_at(frame).unwrap_or_default();
        if !tracks.has_key(frame) {
            tracks.set_key(frame, off, easing);
        }
        tracks.bend.set(frame, angles, easing);
    }

    pub fn add_key(&mut self, id: PartId, si: usize, frame: u32) {
        let t = self.local(id, Some(&self.states[si]), frame as f32);
        self.set_local(id, Some(si), frame, t);
    }

    /// Копия состояния: те же overrides и ключи, ссылки на эталон сохраняются.
    pub fn duplicate_state(&mut self, si: usize) -> usize {
        let mut s = self.states[si].clone();
        s.name = format!("{} copy", s.name);
        self.states.insert(si + 1, s);
        si + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> (Rig, PartId, PartId) {
        let mut r = Rig::default();
        let body = r.add_part("body", Some("body.png".into()), Vec2::new(10.0, 10.0), None);
        let head = r.add_part("head", Some("head.png".into()), Vec2::new(5.0, 5.0), Some(body));
        r.parts[head].base.pos = Vec2::new(10.0, 0.0);
        (r, body, head)
    }

    #[test]
    fn child_follows_parent() {
        let (mut r, body, head) = rig();
        let before = r.base_world(head).transform_point2(Vec2::ZERO);
        r.parts[body].base.pos += Vec2::new(100.0, 0.0);
        let after = r.base_world(head).transform_point2(Vec2::ZERO);
        assert!((after - before - Vec2::new(100.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn reparent_keeps_world() {
        let (mut r, body, head) = rig();
        r.parts[body].base.rot = 0.5;
        let before = r.base_world(head);
        assert!(r.reparent(head, None, None));
        let after = r.base_world(head);
        assert!((before.translation - after.translation).length() < 1e-3);
    }

    #[test]
    fn place_near_reorders_and_reparents() {
        let (mut r, body, head) = rig();
        let arm = r.add_part("arm", None, Vec2::ZERO, Some(body));
        assert!(r.place_near(arm, head, false));
        assert_eq!(r.parts[body].children, vec![arm, head]);
        // перенос к корню рядом с телом
        assert!(r.place_near(head, body, true));
        assert_eq!(r.roots, vec![body, head]);
        r.parts[body].collapsed = true;
        assert_eq!(r.walk_visible().len(), 2);
        // нельзя положить предка рядом с его потомком внутри самого себя
        assert!(!r.place_near(body, arm, true));
    }

    #[test]
    fn effects_compose_and_animate() {
        let (mut r, body, head) = rig();
        r.parts[body].effect.alpha = 0.5;
        r.parts[body].effect.alpha_on = true;
        r.parts[head].effect.alpha = 0.5;
        r.parts[head].effect.alpha_on = true;
        let items = r.evaluate(None, 0.0);
        let h = items.iter().find(|i| i.part == head).unwrap();
        assert!((h.color.alpha - 0.25).abs() < 1e-5);

        r.states.push(State::new("hit", 4));
        let mut e = r.parts[head].effect;
        e.tint_amount = 1.0;
        r.set_effect(head, Some(0), 2, e);
        assert!((r.effect_of(head, Some(&r.states[0]), 2.0).tint_amount - 1.0).abs() < 1e-5);
        assert!(r.effect_of(head, None, 0.0).tint_amount.abs() < 1e-5);
    }

    #[test]
    fn no_cycles() {
        let (mut r, body, head) = rig();
        assert!(!r.reparent(body, Some(head), None));
    }

    #[test]
    fn base_sprite_change_propagates_to_states() {
        let (mut r, _body, head) = rig();
        r.states.push(State::new("idle", 10));
        r.states.push(State::new("attack", 10));
        r.states[1].override_mut(head).sprite = Some("angry.png".into());
        r.parts[head].sprite = Some("head_v2.png".into());
        assert_eq!(r.sprite_of(head, Some(&r.states[0])), Some("head_v2.png"));
        assert_eq!(r.sprite_of(head, Some(&r.states[1])), Some("angry.png"));
    }

    #[test]
    fn keys_are_offsets_from_base() {
        let (mut r, body, _head) = rig();
        r.states.push(State::new("run", 10));
        let mut t = r.parts[body].base;
        t.pos.x += 5.0;
        r.set_local(body, Some(0), 0, t);
        // правка эталона сдвигает и анимацию
        r.parts[body].base.pos.x += 100.0;
        let got = r.local(body, Some(&r.states[0]), 0.0);
        assert!((got.pos.x - (10.0 + 100.0 + 5.0)).abs() < 1e-4);
    }

    #[test]
    fn remove_cleans_states() {
        let (mut r, body, head) = rig();
        r.states.push(State::new("s", 5));
        r.add_key(head, 0, 0);
        r.remove_part(body);
        assert!(r.parts.is_empty());
        assert!(r.states[0].tracks.get(head).is_none());
    }

    #[test]
    fn hidden_parent_hides_children() {
        let mut rig = Rig::default();
        let parent = rig.add_part("группа", None, Vec2::ZERO, None);
        let child = rig.add_part("слой", None, Vec2::ZERO, Some(parent));
        assert!(rig.shown(child, None));
        rig.parts[parent].visible = false;
        assert!(rig.visible_of(child, None) && !rig.shown(child, None));
    }

    #[test]
    fn unlock_frees_child_of_locked_parent() {
        let mut rig = Rig::default();
        let parent = rig.add_part("группа", None, Vec2::ZERO, None);
        let child = rig.add_part("слой", None, Vec2::ZERO, Some(parent));
        rig.parts[parent].locked = true;
        assert!(rig.locked_of(child) && !rig.parts[child].locked);
        rig.unlock(child);
        assert!(!rig.locked_of(child) && !rig.parts[parent].locked);
    }
}
