use std::io::Write;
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
    /// Фон холста (sRGB, без премультипликации): виден во вьюпорте и заливает кадры экспорта.
    /// `None` — прозрачный (шахматка во вьюпорте).
    #[serde(default)]
    pub background: Option<[u8; 4]>,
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
        Self {
            version: FORMAT_VERSION,
            fps: 12,
            canvas: Canvas::default(),
            export_canvas: true,
            background: None,
            guides: Guides::default(),
            export_dir: None,
            export_layout: Default::default(),
            rig: Rig::default(),
        }
    }
}

impl Project {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("не удалось прочитать {}", path.display()))?;
        let mut p: Project = serde_json::from_str(&text).context("повреждённый файл проекта")?;
        if p.version > FORMAT_VERSION {
            bail!("проект создан более новой версией программы (формат {})", p.version);
        }
        // старые проекты без цвета слоя: закрепляем цвет из палитры, иначе он менялся бы при перестановке
        let order: Vec<_> = p.rig.walk_tree().into_iter().map(|(id, _)| id).collect();
        for (i, id) in order.into_iter().enumerate() {
            let part = &mut p.rig.parts[id];
            if part.color.is_none() {
                part.color = Some(crate::rig::LAYER_PALETTE[i % crate::rig::LAYER_PALETTE.len()]);
            }
        }
        Ok(p)
    }

    /// Все пути проекта: спрайты частей, замены в состояниях, папка экспорта.
    fn paths_mut(&mut self) -> impl Iterator<Item = &mut String> {
        let parts = self.rig.parts.values_mut().filter_map(|p| p.sprite.as_mut());
        let overrides = self.rig.states.iter_mut().flat_map(|s| s.overrides.values_mut().filter_map(|o| o.sprite.as_mut()));
        parts.chain(overrides).chain(self.export_dir.as_mut())
    }

    /// Сохраняет проект в `path`. `from_dir` — папка, относительно которой записаны пути сейчас
    /// (папка прежнего файла); при «Сохранить как» в другую папку пути пересчитываются.
    /// Пути внутри новой папки становятся относительными, остальные — абсолютными.
    /// Если запись не удалась, проект в памяти не меняется.
    pub fn save(&mut self, path: &Path, from_dir: Option<&Path>) -> Result<()> {
        let dir = path.parent().unwrap_or(Path::new("."));
        let mut out = self.clone();
        for s in out.paths_mut() {
            let abs = resolve(from_dir, s);
            *s = match abs.strip_prefix(dir) {
                Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
                Err(_) => abs.to_string_lossy().into_owned(),
            };
        }
        for state in &mut out.rig.states {
            state.compact();
        }
        out.version = FORMAT_VERSION;
        write_atomic(path, serde_json::to_string_pretty(&out)?.as_bytes())?;
        *self = out;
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

/// Временный файл рядом и переименование: файл не повредится при сбое.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let result = std::fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all())).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «Сохранить как» в другую папку не ломает относительные пути.
    #[test]
    fn save_as_rebases_paths() {
        let root = std::env::temp_dir().join("ukey_save_as");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(a.join("img")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let sprite = a.join("img/arm.png");

        let mut p = Project::default();
        p.rig.add_part("arm", Some(sprite.to_string_lossy().into_owned()), Vec2::ZERO, None);
        p.export_dir = Some(a.join("out").to_string_lossy().into_owned());
        p.save(&a.join("p.ukey"), None).unwrap();
        let first = p.rig.parts.values().next().unwrap().sprite.clone().unwrap();
        assert_eq!(first, "img/arm.png");
        assert_eq!(p.export_dir.as_deref(), Some("out"));

        p.save(&b.join("p.ukey"), Some(&a)).unwrap();
        let moved = p.rig.parts.values().next().unwrap().sprite.clone().unwrap();
        assert_eq!(Path::new(&moved), sprite);
        assert_eq!(resolve(Some(&b), &moved), sprite);
        assert_eq!(p.export_dir.map(PathBuf::from), Some(a.join("out")));
    }

    /// Неудачное «Сохранить как» не трогает пути: они по-прежнему от старой папки.
    #[test]
    fn failed_save_keeps_paths() {
        let dir = std::env::temp_dir().join(format!("ukey-core-save-{}", std::process::id()));
        let (old, new) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(new.join("busy.ukey")).unwrap();
        let mut p = Project::default();
        let id = p.rig.add_part("x", Some("img/x.png".into()), Default::default(), None);
        // на месте файла папка — переименование не пройдёт
        assert!(p.save(&new.join("busy.ukey"), Some(&old)).is_err());
        assert_eq!(p.rig.parts[id].sprite.as_deref(), Some("img/x.png"));
        assert_eq!(std::fs::read_dir(&new).unwrap().count(), 1, "no temporary file left");
        p.save(&new.join("ok.ukey"), Some(&old)).unwrap();
        assert_eq!(p.rig.parts[id].sprite.as_deref(), Some(old.join("img/x.png").to_str().unwrap()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
