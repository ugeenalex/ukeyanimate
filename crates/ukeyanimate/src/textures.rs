use std::collections::{HashMap, HashSet};
use std::path::Path;

use ukey_core::export::SpriteLib;
use ukey_core::project::resolve;
use ukey_core::Rig;

pub struct Tex {
    pub handle: egui::TextureHandle,
    pub size: glam::Vec2,
}

/// Кэш изображений по ключу спрайта. Каждый файл читается с диска один раз:
/// из декодированной картинки делаются GPU-текстура, белый силуэт и CPU-копия для эффектов
/// и предпросмотра. Неиспользуемые выгружаются в `prune` (TextureHandle освобождает GPU-память при drop).
#[derive(Default)]
pub struct TextureCache {
    /// Декодированные изображения (CPU).
    images: SpriteLib,
    loaded: HashMap<String, Tex>,
    failed: HashSet<String>,
    /// Белые силуэты (rgb = 1, альфа исходника) — для аддитивного прохода эффектов.
    silhouettes: HashMap<String, egui::TextureHandle>,
}

impl TextureCache {
    /// Читает изображение в кэш; `false`, если файл не читается.
    fn load(&mut self, dir: Option<&Path>, key: &str) -> bool {
        if self.images.contains_key(key) {
            return true;
        }
        if self.failed.contains(key) {
            return false;
        }
        if let Ok(img) = image::open(resolve(dir, key)) {
            self.images.insert(key.to_owned(), img.to_rgba8());
            true
        } else {
            self.failed.insert(key.to_owned());
            false
        }
    }

    /// Картинка, уже распакованная при импорте: с диска её читать не нужно.
    pub fn preload(&mut self, key: String, image: image::RgbaImage) {
        self.loaded.remove(&key);
        self.silhouettes.remove(&key);
        self.failed.remove(&key);
        self.images.insert(key, image);
    }

    pub fn get(&mut self, ctx: &egui::Context, dir: Option<&Path>, key: &str) -> Option<&Tex> {
        if !self.loaded.contains_key(key) {
            if !self.load(dir, key) {
                return None;
            }
            let img = &self.images[key];
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            let handle = ctx.load_texture(key, color, egui::TextureOptions::LINEAR);
            self.loaded.insert(key.to_owned(), Tex { handle, size: glam::Vec2::new(size[0] as f32, size[1] as f32) });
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
        if !self.load(dir, key) {
            return None;
        }
        let img = &self.images[key];
        let size = [img.width() as usize, img.height() as usize];
        let pixels = img.pixels().map(|p| egui::Color32::from_rgba_unmultiplied(255, 255, 255, p[3])).collect();
        let color = egui::ColorImage { size, source_size: egui::vec2(size[0] as f32, size[1] as f32), pixels };
        let h = ctx.load_texture(format!("sil:{key}"), color, egui::TextureOptions::LINEAR);
        let id = h.id();
        self.silhouettes.insert(key.to_owned(), h);
        Some(id)
    }

    /// Библиотека изображений, в которой есть все читаемые `keys` (для CPU-рендера).
    pub fn cpu_lib<'a>(&mut self, dir: Option<&Path>, keys: impl IntoIterator<Item = &'a str>) -> &SpriteLib {
        for key in keys {
            self.load(dir, key);
        }
        &self.images
    }

    /// Выгружает всё, на что больше никто не ссылается.
    pub fn prune(&mut self, rig: &Rig) {
        let used = used_sprites(rig);
        self.images.retain(|k, _| used.contains(k.as_str()));
        self.loaded.retain(|k, _| used.contains(k.as_str()));
        self.failed.retain(|k| used.contains(k.as_str()));
        self.silhouettes.retain(|k, _| used.contains(k.as_str()));
    }

    /// Полная перезагрузка (например, после правки PNG во внешнем редакторе).
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

pub fn used_sprites(rig: &Rig) -> HashSet<&str> {
    let mut used: HashSet<&str> = rig.parts.values().filter_map(|p| p.sprite.as_deref()).collect();
    for s in &rig.states {
        used.extend(s.overrides.values().filter_map(|o| o.sprite.as_deref()));
    }
    used
}
