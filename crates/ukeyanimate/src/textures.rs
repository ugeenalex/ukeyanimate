use std::collections::{HashMap, HashSet};
use std::path::Path;

use ukey_core::export::SpriteLib;
use ukey_core::project::resolve;
use ukey_core::Rig;

pub struct Tex {
    pub handle: egui::TextureHandle,
    pub size: glam::Vec2,
}

/// Кэш GPU-текстур по ключу спрайта. Каждая текстура грузится один раз;
/// неиспользуемые выгружаются в `prune` (TextureHandle освобождает GPU-память при drop).
#[derive(Default)]
pub struct TextureCache {
    loaded: HashMap<String, Tex>,
    failed: HashSet<String>,
    /// Белые силуэты (rgb = 1, альфа исходника) — для аддитивного прохода эффектов.
    silhouettes: HashMap<String, egui::TextureHandle>,
    /// Картинки в памяти для CPU-расчётов во вьюпорте (тени); грузятся по требованию.
    cpu: SpriteLib,
}

impl TextureCache {
    pub fn get(&mut self, ctx: &egui::Context, dir: Option<&Path>, key: &str) -> Option<&Tex> {
        if self.failed.contains(key) {
            return None;
        }
        if !self.loaded.contains_key(key) {
            match image::open(resolve(dir, key)) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    let handle = ctx.load_texture(key, color, egui::TextureOptions::LINEAR);
                    let size = glam::Vec2::new(size[0] as f32, size[1] as f32);
                    self.loaded.insert(key.to_owned(), Tex { handle, size });
                }
                Err(_) => {
                    self.failed.insert(key.to_owned());
                    return None;
                }
            }
        }
        self.loaded.get(key)
    }

    pub fn size(&mut self, ctx: &egui::Context, dir: Option<&Path>, key: &str) -> Option<glam::Vec2> {
        self.get(ctx, dir, key).map(|t| t.size)
    }

    /// Белый силуэт спрайта; создаётся по требованию, только для частей с тоном/осветлением.
    pub fn silhouette(&mut self, ctx: &egui::Context, dir: Option<&Path>, key: &str) -> Option<egui::TextureId> {
        if let Some(h) = self.silhouettes.get(key) {
            return Some(h.id());
        }
        let img = image::open(resolve(dir, key)).ok()?.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let px: Vec<egui::Color32> = img.pixels().map(|p| egui::Color32::from_rgba_unmultiplied(255, 255, 255, p[3])).collect();
        let color = egui::ColorImage { size, source_size: egui::vec2(size[0] as f32, size[1] as f32), pixels: px };
        let h = ctx.load_texture(format!("sil:{key}"), color, egui::TextureOptions::LINEAR);
        let id = h.id();
        self.silhouettes.insert(key.to_owned(), h);
        Some(id)
    }

    /// Библиотека изображений, в которой гарантированно есть `keys` (если файлы читаются).
    pub fn cpu_lib<'a>(&mut self, dir: Option<&Path>, keys: impl IntoIterator<Item = &'a str>) -> &SpriteLib {
        for key in keys {
            if !self.cpu.contains_key(key) && !self.failed.contains(key) {
                if let Ok(img) = image::open(resolve(dir, key)) {
                    self.cpu.insert(key.to_owned(), img.to_rgba8());
                }
            }
        }
        &self.cpu
    }

    /// Выгружает текстуры, на которые больше никто не ссылается.
    pub fn prune(&mut self, rig: &Rig) {
        let used = used_sprites(rig);
        self.loaded.retain(|k, _| used.contains(k.as_str()));
        self.failed.retain(|k| used.contains(k.as_str()));
        self.silhouettes.retain(|k, _| used.contains(k.as_str()));
        self.cpu.retain(|k, _| used.contains(k.as_str()));
    }

    /// Полная перезагрузка (например, после правки PNG во внешнем редакторе).
    pub fn clear(&mut self) {
        self.loaded.clear();
        self.failed.clear();
        self.silhouettes.clear();
        self.cpu.clear();
    }
}

pub fn used_sprites(rig: &Rig) -> HashSet<&str> {
    let mut used: HashSet<&str> = rig.parts.values().filter_map(|p| p.sprite.as_deref()).collect();
    for s in &rig.states {
        used.extend(s.overrides.values().filter_map(|o| o.sprite.as_deref()));
    }
    used
}
