use std::path::{Path, PathBuf};

use anyhow::Result;
use glam::Vec2;
use ukey_core::export::{export_state, ExportArea, ExportOptions, SpriteLib};
use ukey_core::project::resolve;
use ukey_core::{History, PartId, Project, State, Transform};

use crate::textures::used_sprites;

pub const MAX_FRAME: u32 = 100_000;

/// Открытый проект + состояние редактирования. Все изменения модели идут через методы,
/// которые сначала делают `checkpoint()` — так undo работает единообразно.
pub struct Document {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub history: History,
    /// Растёт при любом изменении модели; по нему UI решает, когда чистить кэши.
    pub revision: u64,

    pub selected: Option<PartId>,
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
            selected: None,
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
        self.project.save(path)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.revision += 1; // пути спрайтов могли стать относительными
        Ok(())
    }

    pub fn dir(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }

    pub fn title(&self) -> String {
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Без имени".into());
        format!("{}{} — UKeyAnimate", if self.dirty { "• " } else { "" }, name)
    }

    // ---------- история ----------

    pub fn checkpoint(&mut self) {
        self.history.checkpoint(&self.project.rig);
        self.dirty = true;
        self.revision += 1;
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
        self.dirty = true;
        self.revision += 1;
        let rig = &self.project.rig;
        if self.selected.is_some_and(|id| !rig.parts.contains_key(id)) {
            self.selected = None;
        }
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
            self.selected = Some(id);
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
        let id = self.project.rig.add_part("Группа", None, Vec2::ZERO, self.selected);
        self.selected = Some(id);
    }

    pub fn delete_selected(&mut self) {
        if let Some(id) = self.selected.take() {
            self.checkpoint();
            self.project.rig.remove_part(id);
        }
    }

    pub fn reparent(&mut self, id: PartId, parent: Option<PartId>) {
        if self.project.rig.parts.get(id).is_none_or(|p| p.parent == parent) {
            return;
        }
        // снапшот до попытки: reparent может отказать (цикл), тогда история не засоряется
        let snapshot = self.project.rig.clone();
        if self.project.rig.reparent(id, parent, None) {
            self.history.checkpoint(&snapshot);
            self.dirty = true;
            self.revision += 1;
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
        self.dirty = true;
    }

    /// Видимость: в эталоне — свойство части, в состоянии — переопределение.
    pub fn set_visible(&mut self, id: PartId, visible: bool) {
        self.checkpoint();
        match self.state {
            None => self.project.rig.parts[id].visible = visible,
            Some(si) => {
                let base = self.project.rig.parts[id].visible;
                self.project.rig.states[si].override_mut(id).visible = (visible != base).then_some(visible);
            }
        }
    }

    /// Смена точки вращения без визуального сдвига части.
    pub fn set_pivot(&mut self, id: PartId, pivot: Vec2) {
        let part = &mut self.project.rig.parts[id];
        let b = part.base;
        let rs = glam::Affine2::from_scale_angle_translation(b.scale, b.rot, Vec2::ZERO);
        part.base.pos += rs.transform_vector2(pivot - part.pivot);
        part.pivot = pivot;
        self.dirty = true;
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

    pub fn export_options(&self, write_frames: bool, padding: u32) -> ExportOptions {
        let c = self.project.canvas;
        let area = if self.project.export_canvas {
            ExportArea::Rect { min: c.world_min(), width: c.width, height: c.height }
        } else {
            ExportArea::Trim { padding }
        };
        ExportOptions { area, write_frames }
    }
}

pub fn load_sprite_lib(project: &Project, dir: Option<&Path>) -> SpriteLib {
    used_sprites(&project.rig)
        .into_iter()
        .filter_map(|k| image::open(resolve(dir, k)).ok().map(|img| (k.to_owned(), img.to_rgba8())))
        .collect()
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
