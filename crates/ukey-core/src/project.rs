use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::rig::Rig;

pub const FORMAT_VERSION: u32 = 1;
pub const EXTENSION: &str = "ukey";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub fps: u32,
    pub rig: Rig,
}

impl Default for Project {
    fn default() -> Self {
        Self { version: FORMAT_VERSION, fps: 12, rig: Rig::default() }
    }
}

impl Project {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("не удалось прочитать {}", path.display()))?;
        let p: Project = serde_json::from_str(&text).context("повреждённый файл проекта")?;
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
