use std::path::{Path, PathBuf};

use anyhow::Result;
use glam::Vec2;
use std::collections::BTreeSet;
use ukey_core::export::{export_state, frame_file, render_state_frames, sanitize, sheet, state_layout, ExportArea, ExportLayout, ExportOptions, SpriteLib};
use ukey_core::project::resolve;

use ukey_core::{History, KeyCopy, PartId, Project, State, Transform};

use crate::i18n::tr;
use crate::textures::used_sprites;

pub const MAX_FRAME: u32 = 100_000;

/// Какой эффект открыт в панели эффектов (для маркеров во вьюпорте).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FxTab {
    #[default]
    Alpha,
    Brightness,
    Tint,
    Blur,
    Pixelate,
    Gradient,
    Shadow,
    Outline,
}

/// Открытый проект + состояние редактирования. Все изменения модели идут через методы,
/// которые сначала делают `checkpoint()` — так undo работает единообразно.
pub struct Document {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub history: History,
    /// Растёт при любом изменении модели; по нему UI решает, когда чистить кэши.
    pub revision: u64,
    /// Растёт при каждой правке, включая промежуточные значения при перетаскивании (для предпросмотра).
    pub edits: u64,

    /// Открытый эффект в панели эффектов; `Gradient` включает маркеры градиента во вьюпорте.
    pub fx_tab: FxTab,
    /// Панель эффектов сейчас на экране (эталон).
    pub fx_panel_visible: bool,
    /// Расстановка точек изгиба во вьюпорте (эталон, одна выбранная часть с картинкой).
    pub bend_edit: bool,
    /// Основная (активная) часть: её показывает инспектор и рамка трансформации.
    pub selected: Option<PartId>,
    /// Все выделенные части, включая основную. Менять через `select_*`.
    pub selection: Vec<PartId>,
    /// Опорная часть для выделения диапазона с Shift.
    anchor: Option<PartId>,
    /// Выделенные ключи (часть, кадр) в текущем состоянии.
    pub key_selection: BTreeSet<(PartId, u32)>,
    /// Буфер ключей: (часть, кадр относительно первого, данные).
    clipboard: Vec<(PartId, u32, KeyCopy)>,
    /// `None` — эталон (базовая поза), `Some(i)` — состояние.
    pub state: Option<usize>,
    pub frame: u32,
    pub playing: bool,
    play_time: f32,
}

impl Default for Document {
    fn default() -> Self {
        let mut project = Project::default();
        project.rig.states.push(State::new("idle", 12));
        Self {
            project,
            path: None,
            dirty: false,
            history: History::default(),
            revision: 0,
            edits: 0,
            fx_tab: FxTab::default(),
            fx_panel_visible: false,
            bend_edit: false,
            selected: None,
            selection: Vec::new(),
            anchor: None,
            key_selection: BTreeSet::new(),
            clipboard: Vec::new(),
            state: None,
            frame: 0,
            playing: false,
            play_time: 0.0,
        }
    }
}

impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        let project = Project::load(path)?;
        let state = (!project.rig.states.is_empty()).then_some(0);
        Ok(Self { project, path: Some(path.to_path_buf()), state, ..Self::empty() })
    }

    fn empty() -> Self {
        Self { project: Project::default(), ..Self::default() }
    }

    pub fn save_to(&mut self, path: &Path) -> Result<()> {
        let from = self.dir().map(Path::to_path_buf);
        self.project.save(path, from.as_deref())?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.revision += 1; // пути спрайтов могли стать относительными
        Ok(())
    }

    pub fn dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }

    /// Имя файла или «Без имени».
    pub fn name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tr("Без имени").into())
    }

    pub fn title(&self) -> String {
        format!("{}{} — UKeyAnimate", if self.dirty { "• " } else { "" }, self.name())
    }

    // ---------- история ----------

    /// Модель изменилась (в том числе промежуточно, при перетаскивании).
    pub fn touch(&mut self) {
        self.dirty = true;
        self.edits += 1;
    }

    /// Изменилась структура или шаг истории: кроме `touch`, UI чистит кэши.
    pub fn changed(&mut self) {
        self.touch();
        self.revision += 1;
    }

    /// Checkpoint один раз на начало правки виджета (перетаскивание или фокус поля).
    pub fn track(&mut self, r: &egui::Response) {
        if r.drag_started() || r.gained_focus() {
            self.checkpoint();
        }
    }

    pub fn checkpoint(&mut self) {
        self.history.checkpoint(&self.project.rig);
        self.changed();
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.project.rig) {
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.project.rig) {
            self.after_history();
        }
    }

    fn after_history(&mut self) {
        self.changed();
        let rig = &self.project.rig;
        self.selection.retain(|id| rig.parts.contains_key(*id));
        if self.selected.is_some_and(|id| !rig.parts.contains_key(id)) {
            self.selected = self.selection.last().copied();
        }
        self.key_selection.clear();
        if self.state.is_some_and(|s| s >= rig.states.len()) {
            self.state = rig.states.len().checked_sub(1);
        }
        self.clamp_frame();
    }

    // ---------- время ----------

    pub fn current_state(&self) -> Option<&State> {
        self.state.and_then(|i| self.project.rig.states.get(i))
    }

    pub fn length(&self) -> u32 {
        self.current_state().map_or(1, |s| s.length)
    }

    /// Кадр не ограничен концом анимации — за маркером можно ставить ключи.
    pub fn clamp_frame(&mut self) {
        if self.state.is_none() {
            self.frame = 0;
        }
    }

    pub fn set_frame(&mut self, f: i64) {
        if self.state.is_some() {
            self.frame = f.clamp(0, MAX_FRAME as i64) as u32;
        }
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing && self.state.is_some();
        self.play_time = 0.0;
    }

    /// Продвигает воспроизведение; `true`, если нужен следующий кадр.
    pub fn tick(&mut self, dt: f32) -> bool {
        if !self.playing || self.state.is_none() {
            return false;
        }
        let step = 1.0 / self.project.fps.max(1) as f32;
        self.play_time += dt;
        while self.play_time >= step {
            self.play_time -= step;
            let next = self.frame + 1;
            if next >= self.length() || self.frame >= self.length() {
                if self.current_state().is_some_and(|s| s.looped) {
                    self.frame = 0;
                } else {
                    self.playing = false;
                    break;
                }
            } else {
                self.frame = next;
            }
        }
        true
    }

    // ---------- части ----------

    pub fn import_sprites(&mut self, paths: &[PathBuf]) -> usize {
        let parent = self.selected;
        let mut added = 0;
        self.checkpoint();
        for path in paths {
            let Ok((w, h)) = image::image_dimensions(path) else { continue };
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let key = self.sprite_key(path);
            let id = self.project.rig.add_part(name, Some(key), Vec2::new(w as f32, h as f32) * 0.5, parent);
            self.select_only(Some(id));
            added += 1;
        }
        added
    }

    /// Путь относительно папки проекта, если файл внутри неё.
    pub fn sprite_key(&self, path: &Path) -> String {
        match self.dir().and_then(|d| path.strip_prefix(d).ok()) {
            Some(rel) => rel.to_string_lossy().replace('\\', "/"),
            None => path.to_string_lossy().into_owned(),
        }
    }

    pub fn add_group(&mut self) {
        self.checkpoint();
        let id = self.project.rig.add_part(tr("Группа"), None, Vec2::ZERO, self.selected);
        self.select_only(Some(id));
    }

    /// Слой-маска из картинки `path`: встаёт на место первого выделенного слоя (центром на нём),
    /// выделенные слои переезжают внутрь без сдвига на экране.
    pub fn add_mask(&mut self, path: &Path) -> bool {
        let Ok((w, h)) = image::image_dimensions(path) else { return false };
        self.checkpoint();
        let roots = self.selected_roots();
        let rig = &mut self.project.rig;
        let first = roots.first().copied();
        let parent = first.and_then(|r| rig.parts[r].parent);
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| tr("Маска").into());
        let size = Vec2::new(w as f32, h as f32);
        let key = self.sprite_key(path);
        let rig = &mut self.project.rig;
        let id = rig.add_part(name, Some(key), size * 0.5, parent);
        rig.parts[id].mask = true;
        if let Some(r) = first {
            // центр маски — на центре вращения первого слоя
            let at = rig.base_world(r).transform_point2(rig.parts[r].pivot);
            let parent_world = parent.map_or(glam::Affine2::IDENTITY, |p| rig.base_world(p));
            rig.parts[id].base.pos = parent_world.inverse().transform_point2(at);
            rig.place_near(id, r, false);
        }
        for r in roots {
            rig.reparent(r, Some(id), None);
        }
        self.select_only(Some(id));
        self.changed();
        true
    }

    pub fn delete_selected(&mut self) {
        let roots = self.selected_roots();
        if roots.is_empty() {
            return;
        }
        self.checkpoint();
        for id in roots {
            self.project.rig.remove_part(id);
        }
        self.select_only(None);
    }

    // ---------- выделение ----------

    pub fn is_selected(&self, id: PartId) -> bool {
        self.selection.contains(&id)
    }

    pub fn select_only(&mut self, id: Option<PartId>) {
        self.selected = id;
        self.anchor = id;
        self.selection = id.into_iter().collect();
    }

    /// Клик по части: без модификаторов — только она; Ctrl — добавить/убрать;
    /// Shift — диапазон от опорной части в порядке дерева слоёв.
    pub fn select_click(&mut self, id: PartId, shift: bool, ctrl: bool) {
        if ctrl {
            if let Some(i) = self.selection.iter().position(|s| *s == id) {
                self.selection.remove(i);
                self.selected = self.selection.last().copied();
            } else {
                self.selection.push(id);
                self.selected = Some(id);
            }
            self.anchor = Some(id);
        } else if let (true, Some(anchor)) = (shift, self.anchor.filter(|a| self.project.rig.parts.contains_key(*a))) {
            let order: Vec<PartId> = self.project.rig.walk_tree().into_iter().map(|(p, _)| p).collect();
            let (a, b) = (order.iter().position(|p| *p == anchor), order.iter().position(|p| *p == id));
            if let (Some(a), Some(b)) = (a, b) {
                let (lo, hi) = (a.min(b), a.max(b));
                self.selection = order[lo..=hi].to_vec();
                self.selected = Some(id);
            }
        } else {
            self.select_only(Some(id));
        }
    }

    /// Выделенные части без тех, чей предок тоже выделен (иначе их сдвинет дважды).
    pub fn selected_roots(&self) -> Vec<PartId> {
        let rig = &self.project.rig;
        self.selection
            .iter()
            .copied()
            .filter(|id| rig.parts.contains_key(*id))
            .filter(|id| {
                let mut cur = rig.parts[*id].parent;
                while let Some(p) = cur {
                    if self.selection.contains(&p) {
                        return false;
                    }
                    cur = rig.parts.get(p).and_then(|x| x.parent);
                }
                true
            })
            .collect()
    }

    // ---------- ключи: выделение и буфер ----------

    /// Ключи для операции: выделенные в таймлайне или (если их нет) ключи выделенных частей на текущем кадре.
    fn target_keys(&self) -> Vec<(PartId, u32)> {
        let Some(st) = self.current_state() else { return Vec::new() };
        if !self.key_selection.is_empty() {
            return self.key_selection.iter().copied().filter(|(p, f)| st.tracks.get(*p).is_some_and(|t| t.has_key(*f))).collect();
        }
        self.selection.iter().filter(|p| st.tracks.get(**p).is_some_and(|t| t.has_key(self.frame))).map(|p| (*p, self.frame)).collect()
    }

    pub fn has_key_clipboard(&self) -> bool {
        !self.clipboard.is_empty()
    }

    pub fn copy_keys(&mut self) -> usize {
        let keys = self.target_keys();
        let Some(st) = self.current_state() else { return 0 };
        let Some(base) = keys.iter().map(|k| k.1).min() else { return 0 };
        self.clipboard = keys.iter().filter_map(|(p, f)| st.tracks.get(*p)?.copy_key(*f).map(|k| (*p, f - base, k))).collect();
        self.clipboard.len()
    }

    pub fn delete_keys(&mut self) -> usize {
        let keys = self.target_keys();
        let Some(si) = self.state.filter(|_| !keys.is_empty()) else { return 0 };
        self.checkpoint();
        for (p, f) in &keys {
            self.project.rig.states[si].tracks_mut(*p).remove_key(*f);
        }
        self.key_selection.clear();
        keys.len()
    }

    /// Вставка на кадр бегунка. Если в буфере одна часть, а выделена другая — ключи идут в неё.
    pub fn paste_keys(&mut self) -> usize {
        let Some(si) = self.state.filter(|_| !self.clipboard.is_empty()) else { return 0 };
        let mut parts: Vec<PartId> = self.clipboard.iter().map(|c| c.0).collect();
        parts.sort_unstable();
        parts.dedup();
        let remap = match (parts.as_slice(), self.selection.as_slice()) {
            ([from], [to]) if from != to => Some(*to),
            _ => None,
        };
        self.checkpoint();
        let frame = self.frame;
        let clip = self.clipboard.clone();
        self.key_selection.clear();
        let mut n = 0;
        for (p, rel, k) in clip {
            let p = remap.unwrap_or(p);
            if !self.project.rig.parts.contains_key(p) {
                continue;
            }
            let st = &mut self.project.rig.states[si];
            st.tracks_mut(p).paste_key(frame + rel, &k);
            st.length = st.length.max(frame + rel + 1);
            self.key_selection.insert((p, frame + rel));
            n += 1;
        }
        n
    }

    /// Сдвиг выделенных ключей на `delta` кадров (вызывать после checkpoint).
    pub fn shift_selected_keys(&mut self, delta: i64) {
        let Some(si) = self.state else { return };
        let keys: Vec<(PartId, u32)> = self.key_selection.iter().copied().collect();
        let min = keys.iter().map(|k| k.1).min().unwrap_or(0) as i64;
        let delta = delta.max(-min);
        if delta == 0 {
            return;
        }
        let st = &mut self.project.rig.states[si];
        // сначала снимаем все, потом ставим — иначе ключи затрут друг друга
        let lifted: Vec<(PartId, u32, KeyCopy)> = keys
            .iter()
            .filter_map(|(p, f)| {
                let k = st.tracks.get(*p)?.copy_key(*f)?;
                Some((*p, *f, k))
            })
            .collect();
        for (p, f, _) in &lifted {
            st.tracks_mut(*p).remove_key(*f);
        }
        self.key_selection.clear();
        for (p, f, k) in lifted {
            let to = (f as i64 + delta) as u32;
            st.tracks_mut(p).paste_key(to, &k);
            st.length = st.length.max(to + 1);
            self.key_selection.insert((p, to));
        }
    }

    /// Перенос нескольких частей к соседям `target` одним шагом истории, порядок сохраняется.
    pub fn place_many(&mut self, ids: &[PartId], target: PartId, after: bool) {
        let snapshot = self.project.rig.clone();
        let mut anchor = target;
        let mut changed = false;
        for &id in ids.iter().filter(|id| **id != target) {
            if self.project.rig.place_near(id, anchor, after) {
                changed = true;
                if after {
                    anchor = id;
                }
            }
        }
        if changed {
            self.history.checkpoint(&snapshot);
            self.changed();
        }
    }

    /// Перепривязка нескольких частей одним шагом истории.
    pub fn reparent_many(&mut self, ids: &[PartId], parent: Option<PartId>) {
        // снапшот до попытки: reparent может отказать (цикл), тогда история не засоряется
        let snapshot = self.project.rig.clone();
        let mut changed = false;
        for &id in ids {
            if Some(id) == parent || self.project.rig.parts.get(id).is_none_or(|p| p.parent == parent) {
                continue;
            }
            changed |= self.project.rig.reparent(id, parent, None);
        }
        if changed {
            self.history.checkpoint(&snapshot);
            self.changed();
        }
    }

    /// Итоговая локальная трансформация выбранной части с учётом состояния и кадра.
    pub fn local_of(&self, id: PartId) -> Transform {
        self.project.rig.local(id, self.current_state(), self.frame as f32)
    }

    /// Запись трансформации: в эталоне — база, в состоянии — автоключ. Без checkpoint.
    pub fn write_local(&mut self, id: PartId, t: Transform) {
        let (state, frame) = (self.state, self.frame);
        self.project.rig.set_local(id, state, frame, t);
        self.touch();
    }

    /// Видимость без checkpoint: в эталоне — свойство части, в состоянии — переопределение.
    pub fn write_visible(&mut self, id: PartId, visible: bool) {
        self.touch();
        match self.state {
            None => self.project.rig.parts[id].visible = visible,
            Some(si) => {
                let base = self.project.rig.parts[id].visible;
                self.project.rig.states[si].override_mut(id).visible = (visible != base).then_some(visible);
            }
        }
    }

    /// Переносит изменение основной части (`before` → `after`) на остальные выделенные корни.
    pub fn apply_delta_to_others(&mut self, primary: PartId, before: &Transform, after: &Transform) {
        let safe = |v: f32| if v.abs() < f32::EPSILON { f32::EPSILON } else { v };
        let dpos = after.pos - before.pos;
        let drot = after.rot - before.rot;
        let kscale = Vec2::new(after.scale.x / safe(before.scale.x), after.scale.y / safe(before.scale.y));
        for id in self.selected_roots() {
            if id == primary {
                continue;
            }
            let mut t = self.local_of(id);
            t.pos += dpos;
            t.rot += drot;
            t.scale *= kscale;
            self.write_local(id, t);
        }
    }

    /// Эффект части: в эталоне — значение, в состоянии — ключ. Без checkpoint.
    pub fn write_effect(&mut self, id: PartId, e: ukey_core::Effect) {
        let (state, frame) = (self.state, self.frame);
        self.project.rig.set_effect(id, state, frame, e);
        self.touch();
    }

    /// Изгиб части на текущем кадре состояния (в эталоне изгиба нет).
    pub fn write_bend(&mut self, id: PartId, angles: ukey_core::BendAngles) {
        if let Some(si) = self.state {
            self.project.rig.set_bend(id, si, self.frame, angles);
            self.touch();
        }
    }

    /// Часть, у которой сейчас расставляются точки изгиба.
    pub fn bend_editing(&self) -> Option<PartId> {
        let id = self.selected.filter(|_| self.bend_edit && self.state.is_none() && self.selection.len() == 1)?;
        self.project.rig.parts.get(id).filter(|p| p.sprite.is_some() && !p.locked).map(|_| id)
    }

    /// Смена точки вращения без визуального сдвига части.
    pub fn set_pivot(&mut self, id: PartId, pivot: Vec2) {
        let part = &mut self.project.rig.parts[id];
        let b = part.base;
        let rs = glam::Affine2::from_scale_angle_translation(b.scale, b.rot, Vec2::ZERO);
        part.base.pos += rs.transform_vector2(pivot - part.pivot);
        part.pivot = pivot;
        self.touch();
    }

    // ---------- состояния ----------

    pub fn add_state(&mut self) {
        self.checkpoint();
        let rig = &mut self.project.rig;
        let n = rig.states.len() + 1;
        rig.states.push(State::new(format!("state_{n}"), 12));
        self.state = Some(rig.states.len() - 1);
        self.frame = 0;
    }

    pub fn duplicate_state(&mut self) {
        if let Some(si) = self.state {
            self.checkpoint();
            self.state = Some(self.project.rig.duplicate_state(si));
        }
    }

    /// Удаляет ключи и переопределения: состояние снова совпадает с эталоном.
    pub fn reset_state(&mut self, si: usize) {
        let Some(st) = self.project.rig.states.get(si) else { return };
        if st.tracks.is_empty() && st.overrides.is_empty() {
            return;
        }
        self.checkpoint();
        let st = &mut self.project.rig.states[si];
        st.tracks.clear();
        st.overrides.clear();
    }

    pub fn delete_state(&mut self) {
        if let Some(si) = self.state {
            self.checkpoint();
            self.project.rig.states.remove(si);
            self.state = None;
            self.playing = false;
            self.frame = 0;
        }
    }

    // ---------- экспорт ----------

    pub fn export_options(&self, padding: u32) -> ExportOptions {
        let c = self.project.canvas;
        let area =
            if self.project.export_canvas { ExportArea::Rect { min: c.world_min(), width: c.width, height: c.height } } else { ExportArea::Trim { padding } };
        ExportOptions { area, layout: self.project.export_layout, grid: c.world_min(), background: self.project.background }
    }

    /// Папка экспорта: сохранённая в проекте или `export` рядом с файлом проекта.
    pub fn export_dir(&self) -> Option<PathBuf> {
        match (&self.project.export_dir, self.dir()) {
            (Some(d), dir) => Some(resolve(dir, d)),
            (None, Some(dir)) => Some(dir.join("export")),
            (None, None) => None,
        }
    }

    pub fn set_export_dir(&mut self, path: &Path) {
        let key = self.sprite_key(path);
        if self.project.export_dir.as_deref() != Some(key.as_str()) {
            self.project.export_dir = Some(key);
            self.touch();
        }
    }
}

pub fn load_sprite_lib(project: &Project, dir: Option<&Path>) -> SpriteLib {
    used_sprites(&project.rig).into_iter().filter_map(|k| image::open(resolve(dir, k)).ok().map(|img| (k.to_owned(), img.to_rgba8()))).collect()
}

/// Экспорт выбранного или всех состояний. Работает со снимком проекта — можно звать из потока.
pub fn export_project(project: &Project, dir: Option<&Path>, out: &Path, only: Option<usize>, opts: &ExportOptions) -> Result<usize> {
    let lib = load_sprite_lib(project, dir);
    let rig = &project.rig;
    let targets: Vec<usize> = match only {
        Some(i) => vec![i],
        None => (0..rig.states.len()).collect(),
    };
    for &si in &targets {
        export_state(rig, si, project.fps, &lib, out, opts)?;
    }
    Ok(targets.len())
}

/// Предпросмотр экспорта: то же, что запишет [`export_project`], в уменьшенном размере.
/// Работает со снимком проекта и библиотеки — зовётся из фонового потока.
pub fn export_preview(project: &Project, lib: &SpriteLib, only: Option<usize>, opts: &ExportOptions) -> uare_ui::export::Output {
    use uare_ui::export::{preview_scale, Rendered};
    let rig = &project.rig;
    let targets: Vec<usize> = only.map_or_else(|| (0..rig.states.len()).collect(), |i| vec![i]);
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for si in targets {
        let state = &rig.states[si];
        let layout = match state_layout(rig, si, lib, opts) {
            Ok(l) => l,
            Err(e) => {
                errors.push(format!("{}: {e}", state.name));
                continue;
            }
        };
        let [w, h] = layout.image_size();
        let frames = render_state_frames(rig, si, lib, &layout, opts, preview_scale(w.max(h)));
        let name = sanitize(&state.name);
        let (file, images) = if opts.layout == ExportLayout::SpriteSheet {
            (format!("{name}.png"), vec![sheet(&frames, layout.columns)])
        } else {
            let last = frame_file(&name, layout.frames - 1);
            (format!("{name}/{} … {last}", frame_file(&name, 0)), frames)
        };
        let frames = images.iter().map(|img| egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())).collect();
        out.push(Rendered { name: file, size: [w, h], approx: false, frames, fps: project.fps as f32 });
    }
    if out.is_empty() && !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(out)
}
