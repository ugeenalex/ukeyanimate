//! Чтение файлов импорта: распаковка картинок и запись PNG рядом с проектом. Работает в
//! фоновом потоке — большой PSD читается секунды; части по прочитанному создаёт
//! `Document::insert_files`.

use std::path::{Path, PathBuf};

use image::RgbaImage;
use uare_ui::import::{self, Group, ImportError, Imported};

/// Картинка части: файл на диске и её пиксели — для кэша, чтобы не читать файл второй раз.
pub struct Sprite {
    pub file: PathBuf,
    pub image: RgbaImage,
}

/// Слой PSD, записанный в PNG.
pub struct PsdLayer {
    pub name: String,
    pub sprite: Sprite,
    pub left: i32,
    pub top: i32,
    pub visible: bool,
    pub opacity: u8,
    pub group: Option<u32>,
}

pub enum Content {
    Picture(Sprite),
    Layered { groups: Vec<Group>, layers: Vec<PsdLayer> },
}

/// Файл импорта: имя без расширения и содержимое или ошибка.
pub struct ReadFile {
    pub path: PathBuf,
    pub stem: String,
    pub content: Result<Content, ImportError>,
}

/// Читает файлы; новые PNG ложатся в подпапки `base` (`Document::import_base`).
pub fn read_files(paths: Vec<PathBuf>, base: &Path) -> Vec<ReadFile> {
    let read = |path: PathBuf| {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let content = read_file(&path, &stem, base);
        ReadFile { path, stem, content }
    };
    paths.into_iter().map(read).collect()
}

fn read_file(path: &Path, stem: &str, base: &Path) -> Result<Content, ImportError> {
    let save = |image: RgbaImage, dir: &str, name: &str| {
        let file = import::save_png(&image, &base.join(import::file_stem(dir)), name)?;
        Ok(Sprite { file, image })
    };
    match import::load(path)? {
        // PNG подключается как есть
        Imported::Raster(image) if import::extension(path).as_deref() == Some("png") => {
            Ok(Content::Picture(Sprite { file: path.to_path_buf(), image }))
        }
        Imported::Raster(image) => save(image, SPRITES, stem).map(Content::Picture),
        Imported::Svg(data) => save(import::rasterize_svg(&data, 1.0)?, SPRITES, stem).map(Content::Picture),
        Imported::Layered(doc) => {
            let layer = |l: import::Layer| {
                Ok(PsdLayer {
                    sprite: save(l.image, stem, &l.name)?,
                    name: l.name,
                    left: l.left,
                    top: l.top,
                    visible: l.visible,
                    opacity: l.opacity,
                    group: l.group,
                })
            };
            let layers = doc.layers.into_iter().map(layer).collect::<Result<_, ImportError>>()?;
            Ok(Content::Layered { groups: doc.groups, layers })
        }
    }
}

/// Папка одиночных картинок импорта.
pub const SPRITES: &str = "sprites";
