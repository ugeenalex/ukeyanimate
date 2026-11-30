//! CPU-рендер кадров и сборка спрайтшитов. Не зависит от GPU/UI — можно гонять в CI и из CLI.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use glam::{Affine2, Vec2};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::rig::{DrawItem, Rig};

/// Загруженные изображения по ключу `Part::sprite`.
pub type SpriteLib = HashMap<String, RgbaImage>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SheetMeta {
    pub state: String,
    pub fps: u32,
    pub looped: bool,
    pub frame_count: u32,
    pub frame_width: u32,
    pub frame_height: u32,
    pub columns: u32,
    pub rows: u32,
    /// Положение мирового (0,0) внутри кадра — используйте как offset/pivot в движке.
    pub origin: [f32; 2],
    /// Лист спрайтов: имя файла сетки; для отдельных кадров — пусто.
    pub image: String,
    /// Отдельные кадры: пути к файлам относительно JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
}

fn quad_corners(world: Affine2, size: Vec2) -> [Vec2; 4] {
    [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|p| world.transform_point2(p))
}

/// Общие границы всех кадров состояния в мировых координатах.
pub fn state_bounds(rig: &Rig, si: Option<usize>, frames: u32, sprites: &SpriteLib) -> Option<(Vec2, Vec2)> {
    let state = si.map(|i| &rig.states[i]);
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for f in 0..frames.max(1) {
        for item in rig.evaluate(state, f as f32) {
            let Some(img) = sprites.get(item.sprite) else { continue };
            for c in quad_corners(item.world, Vec2::new(img.width() as f32, img.height() as f32)) {
                min = min.min(c);
                max = max.max(c);
            }
        }
    }
    min.x.is_finite().then_some((min.floor(), max.ceil()))
}

fn sample_premul(img: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let x = u - 0.5;
    let y = v - 0.5;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let px = |xi: i32, yi: i32| -> [f32; 4] {
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            return [0.0; 4];
        }
        let Rgba([r, g, b, a]) = *img.get_pixel(xi as u32, yi as u32);
        let a = a as f32 / 255.0;
        [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a]
    };
    let (p00, p10, p01, p11) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = p00[i] + (p10[i] - p00[i]) * fx;
        let bot = p01[i] + (p11[i] - p01[i]) * fx;
        out[i] = top + (bot - top) * fy;
    }
    out
}

/// Рендер одного списка отрисовки в буфер `w×h`; `view` переводит мир в пиксели кадра.
pub fn render_items(items: &[DrawItem<'_>], sprites: &SpriteLib, view: Affine2, w: u32, h: u32) -> RgbaImage {
    let mut acc = vec![[0.0f32; 4]; (w * h) as usize];
    let view_inv = view.inverse();
    for item in items {
        let Some(img) = sprites.get(item.sprite) else { continue };
        let m = view * item.world;
        if m.matrix2.determinant().abs() < 1e-8 {
            continue;
        }
        let inv = m.inverse();
        let corners = quad_corners(m, Vec2::new(img.width() as f32, img.height() as f32));
        let lo = corners.iter().fold(Vec2::splat(f32::INFINITY), |a, c| a.min(*c)).floor().max(Vec2::ZERO);
        let hi = corners
            .iter()
            .fold(Vec2::splat(f32::NEG_INFINITY), |a, c| a.max(*c))
            .ceil()
            .min(Vec2::new(w as f32, h as f32));
        for y in lo.y as u32..hi.y as u32 {
            for x in lo.x as u32..hi.x as u32 {
                let src = inv.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                let mut s = item.color.apply_premul(sample_premul(img, src.x, src.y));
                if !item.masks.is_empty() {
                    let k = crate::effects::mask_factor(&item.masks, view_inv.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5)));
                    s = s.map(|c| c * k);
                }
                if s[3] <= 0.0 {
                    continue;
                }
                let d = &mut acc[(y * w + x) as usize];
                for i in 0..4 {
                    d[i] = s[i] + d[i] * (1.0 - s[3]);
                }
            }
        }
    }
    RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b, a] = acc[(y * w + x) as usize];
        if a <= 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        let to8 = |c: f32| ((c / a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        Rgba([to8(r), to8(g), to8(b), (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8])
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExportArea {
    /// Общие границы содержимого всех кадров + отступ.
    Trim { padding: u32 },
    /// Фиксированный прямоугольник в мировых координатах (холст проекта).
    Rect { min: Vec2, width: u32, height: u32 },
}

/// Раскладка результата.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportLayout {
    /// Все кадры одной сеткой в один PNG.
    #[default]
    SpriteSheet,
    /// Каждый кадр — отдельный PNG в папке состояния.
    Frames,
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub area: ExportArea,
    pub layout: ExportLayout,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { area: ExportArea::Trim { padding: 2 }, layout: ExportLayout::SpriteSheet }
    }
}

/// Экспорт состояния: `<name>.png` (сетка кадров) + `<name>.json`, опционально `<name>/<n>.png`.
pub fn export_state(rig: &Rig, si: usize, fps: u32, sprites: &SpriteLib, out_dir: &Path, opts: &ExportOptions) -> Result<SheetMeta> {
    let state = &rig.states[si];
    let frames = state.length.max(1);
    let (fw, fh, view) = match opts.area {
        ExportArea::Trim { padding } => {
            let (min, max) = state_bounds(rig, Some(si), frames, sprites).context("в состоянии нет видимых спрайтов")?;
            let pad = padding as f32;
            let size = max - min + Vec2::splat(pad * 2.0);
            (size.x as u32, size.y as u32, Affine2::from_translation(Vec2::splat(pad) - min))
        }
        ExportArea::Rect { min, width, height } => {
            anyhow::ensure!(width > 0 && height > 0, "размер холста должен быть больше нуля");
            (width, height, Affine2::from_translation(-min))
        }
    };

    let sheet_mode = opts.layout == ExportLayout::SpriteSheet;
    let (columns, rows) = if sheet_mode {
        let c = (frames as f32).sqrt().ceil() as u32;
        (c, frames.div_ceil(c))
    } else {
        (1, 1)
    };
    let mut sheet = if sheet_mode { RgbaImage::new(fw * columns, fh * rows) } else { RgbaImage::new(1, 1) };

    let name = sanitize(&state.name);
    std::fs::create_dir_all(out_dir)?;
    let frames_dir = out_dir.join(&name);
    if !sheet_mode {
        std::fs::create_dir_all(&frames_dir)?;
    }

    let mut frame_files = Vec::new();
    for f in 0..frames {
        let items = rig.evaluate(Some(state), f as f32);
        let img = render_items(&items, sprites, view, fw, fh);
        if sheet_mode {
            image::imageops::overlay(&mut sheet, &img, ((f % columns) * fw) as i64, ((f / columns) * fh) as i64);
        } else {
            // нумерация с 1, как в таймлайне
            let file = format!("{name}_{:04}.png", f + 1);
            img.save(frames_dir.join(&file))?;
            frame_files.push(format!("{name}/{file}"));
        }
    }

    let image_name = if sheet_mode { format!("{name}.png") } else { String::new() };
    if sheet_mode {
        sheet.save(out_dir.join(&image_name)).context("не удалось сохранить лист спрайтов")?;
    }
    let origin = view.transform_point2(Vec2::ZERO);
    let meta = SheetMeta {
        state: state.name.clone(),
        fps,
        looped: state.looped,
        frame_count: frames,
        frame_width: fw,
        frame_height: fh,
        columns,
        rows,
        origin: [origin.x, origin.y],
        image: image_name,
        frames: frame_files,
    };
    std::fs::write(out_dir.join(format!("{name}.json")), serde_json::to_string_pretty(&meta)?)?;
    Ok(meta)
}

pub fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() { "state".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::State;

    #[test]
    fn exports_sheet() {
        let mut rig = Rig::default();
        let id = rig.add_part("box", Some("box".into()), Vec2::new(2.0, 2.0), None);
        rig.states.push(State::new("move", 4));
        let mut t = rig.parts[id].base;
        rig.set_local(id, Some(0), 0, t);
        t.pos.x += 10.0;
        rig.set_local(id, Some(0), 3, t);

        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));
        let dir = std::env::temp_dir().join("ukey_export_test");
        let meta = export_state(&rig, 0, 12, &lib, &dir, &ExportOptions::default()).unwrap();
        let canvas = ExportOptions { area: ExportArea::Rect { min: Vec2::new(-8.0, -8.0), width: 32, height: 16 }, layout: ExportLayout::SpriteSheet };
        let frames_opts = ExportOptions { layout: ExportLayout::Frames, ..ExportOptions::default() };
        let m3 = export_state(&rig, 0, 12, &lib, &dir.join("frames"), &frames_opts).unwrap();
        assert_eq!(m3.frames.len(), 4);
        assert!(dir.join("frames/move/move_0001.png").exists());
        let m2 = export_state(&rig, 0, 12, &lib, &dir.join("canvas"), &canvas).unwrap();
        assert_eq!((m2.frame_width, m2.frame_height), (32, 16));
        assert_eq!(m2.origin, [8.0, 8.0]);
        assert_eq!(meta.frame_count, 4);
        assert_eq!((meta.columns, meta.rows), (2, 2));
        assert_eq!(meta.frame_width, 4 + 10 + 4);
        let sheet = image::open(dir.join("move.png")).unwrap().to_rgba8();
        assert_eq!(sheet.width(), meta.frame_width * 2);
        // первый кадр: квадрат в левом верхнем углу (с отступом)
        assert_eq!(sheet.get_pixel(3, 3)[3], 255);
    }
}
