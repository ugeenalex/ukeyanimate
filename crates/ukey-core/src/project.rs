use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use glam::Vec2;

use crate::rig::Rig;

pub const FORMAT_VERSION: u32 = 1;
pub const EXTENSION: &str = "ukey";

/// Рабочая область (холст), которая попадает в экспорт.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    /// Где внутри холста находится мировая точка (0,0). По умолчанию — центр низа (ноги персонажа).
    pub origin: Vec2,
}

impl Default for Canvas {
    fn default() -> Self {
        Self { width: 256, height: 256, origin: Vec2::new(128.0, 224.0) }
    }
}

impl Canvas {
    /// Левый верхний угол холста в мировых координатах.
    pub fn world_min(&self) -> Vec2 {
        -self.origin
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32)
    }
}

/// Направляющие в мировых координатах.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Guides {
    /// Вертикальные линии: координата X.
    pub vertical: Vec<f32>,
    /// Горизонтальные линии: координата Y.
    pub horizontal: Vec<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub fps: u32,
    #[serde(default)]
    pub canvas: Canvas,
    /// `true` — экспорт по холсту, `false` — по границам содержимого.
    #[serde(default = "default_true")]
    pub export_canvas: bool,
    #[serde(default)]
    pub guides: Guides,
    /// Последняя папка экспорта (относительно файла проекта, если внутри него).
    #[serde(default)]
    pub export_dir: Option<String>,
    #[serde(default)]
    pub export_layout: crate::export::ExportLayout,
    pub rig: Rig,
}

fn default_true() -> bool {
    true
}

impl Default for Project {
    fn default() -> Self {
        Self { version: FORMAT_VERSION, fps: 12, canvas: Canvas::default(), export_canvas: true, guides: Guides::default(), export_dir: None, export_layout: Default::default(), rig: Rig::default() }
    }
}

impl Project {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("не удалось прочитать {}", path.display()))?;
        let mut p: Project = serde_json::from_str(&text).context("повреждённый файл проекта")?;
        // старые проекты без цвета слоя: закрепляем цвет из палитры, иначе он менялся бы при перестановке
        let order: Vec<_> = p.rig.walk_tree().into_iter().map(|(id, _)| id).collect();
        for (i, id) in order.into_iter().enumerate() {
            let part = &mut p.rig.parts[id];
            part.effect.migrate_flags();
            if part.color.is_none() {
                part.color = Some(crate::rig::LAYER_PALETTE[i % crate::rig::LAYER_PALETTE.len()]);
            }
        }
        if p.version > FORMAT_VERSION {
            bail!("проект создан более новой версией программы (формат {})", p.version);
        }
        Ok(p)
    }

    /// Сохраняет проект; пути к спрайтам внутри папки проекта становятся относительными.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        let dir = path.parent().unwrap_or(Path::new("."));
        let relativize = |s: &mut String| {
            if let Ok(rel) = Path::new(s.as_str()).strip_prefix(dir) {
                *s = rel.to_string_lossy().replace('\\', "/");
            }
        };
        for part in self.rig.parts.values_mut() {
            if let Some(s) = &mut part.sprite {
                relativize(s);
            }
        }
        for state in &mut self.rig.states {
            state.compact();
            for o in state.overrides.values_mut() {
                if let Some(s) = &mut o.sprite {
                    relativize(s);
                }
            }
        }
        self.version = FORMAT_VERSION;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)?; // атомарная замена: файл не повредится при сбое
        Ok(())
    }
}

/// Абсолютный путь к спрайту с учётом папки проекта.
pub fn resolve(project_dir: Option<&Path>, sprite: &str) -> PathBuf {
    let p = Path::new(sprite);
    match project_dir {
        Some(dir) if p.is_relative() => dir.join(p),
        _ => p.to_path_buf(),
    }
}
