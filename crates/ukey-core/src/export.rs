//! CPU-рендер кадров и сборка спрайтшитов. Не зависит от GPU/UI — можно гонять в CI и из CLI.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use glam::{Affine2, Vec2};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::effects::DropShadow;
use crate::rig::{DrawItem, PartId, Rig};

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
        let items = rig.evaluate(state, f as f32);
        for item in &items {
            let Some(img) = sprites.get(item.sprite) else { continue };
            let corners = quad_corners(item.world, Vec2::new(img.width() as f32, img.height() as f32));
            // размытие расплывается за края спрайта
            let spread = Vec2::splat(item.blur * 1.5);
            for c in corners {
                min = min.min(c - spread);
                max = max.max(c + spread);
            }
            // тени выходят за силуэт: сдвиг плюс размытие
            for owner in &item.shadows {
                let (off, spread) = (owner.shadow.offset(), Vec2::splat(owner.shadow.spread()));
                for c in corners {
                    min = min.min(c + off - spread);
                    max = max.max(c + off + spread);
                }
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

fn sample_alpha(img: &RgbaImage, u: f32, v: f32) -> f32 {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let a = |xi: i32, yi: i32| -> f32 {
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            0.0
        } else {
            img.get_pixel(xi as u32, yi as u32)[3] as f32 / 255.0
        }
    };
    let top = a(x0, y0) + (a(x0 + 1, y0) - a(x0, y0)) * fx;
    let bot = a(x0, y0 + 1) + (a(x0 + 1, y0 + 1) - a(x0, y0 + 1)) * fx;
    top + (bot - top) * fy
}

/// Тень одной части: какие элементы списка образуют силуэт и перед каким её рисовать.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowLayer {
    pub owner: PartId,
    pub shadow: DropShadow,
    /// Индексы элементов списка отрисовки.
    pub members: Vec<usize>,
    /// Тень рисуется перед элементом с этим индексом (первым из `members`).
    pub before: usize,
}

/// Тени списка отрисовки в порядке рисования (внешние раньше вложенных).
pub fn shadow_layers(items: &[DrawItem<'_>]) -> Vec<ShadowLayer> {
    let mut layers: Vec<ShadowLayer> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        for o in &item.shadows {
            match layers.iter_mut().find(|l| l.owner == o.part) {
                Some(l) => l.members.push(i),
                None => layers.push(ShadowLayer { owner: o.part, shadow: o.shadow, members: vec![i], before: i }),
            }
        }
    }
    layers
}

/// Готовая маска тени (альфа без учёта `opacity`) в пикселях пространства `view`.
#[derive(Clone, Debug)]
pub struct ShadowImage {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub alpha: Vec<f32>,
}

/// Радиус бокс-фильтра для трёх проходов, приближающих гаусс с `sigma`.
fn box_radius(sigma: f32) -> usize {
    if sigma <= 0.0 {
        return 0;
    }
    let w = (4.0 * sigma * sigma + 1.0).sqrt();
    ((w - 1.0) / 2.0).round().max(0.0) as usize
}

fn blur_line(line: &mut [f32], tmp: &mut [f32], r: usize) {
    let n = line.len();
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut sum: f32 = line[..=r.min(n - 1)].iter().sum();
    for i in 0..n {
        tmp[i] = sum * norm;
        if i + r + 1 < n {
            sum += line[i + r + 1];
        }
        if i >= r {
            sum -= line[i - r];
        }
    }
    line.copy_from_slice(&tmp[..n]);
}

/// Три прохода бокс-фильтра по строкам и столбцам; за краем — прозрачно.
fn blur(buf: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0.0f32; w.max(h)];
    let mut col = vec![0.0f32; h];
    for _ in 0..3 {
        for row in buf.chunks_exact_mut(w) {
            blur_line(row, &mut tmp, r);
        }
        for x in 0..w {
            for y in 0..h {
                col[y] = buf[y * w + x];
            }
            blur_line(&mut col, &mut tmp, r);
            for y in 0..h {
                buf[y * w + x] = col[y];
            }
        }
    }
}

/// Альфа-покрытие элементов в буфере `w×h`; `to_buf` переводит мир в пиксели буфера.
fn accumulate_alpha<'a, 'b: 'a>(buf: &mut [f32], w: u32, h: u32, items: impl Iterator<Item = &'a DrawItem<'b>>, sprites: &SpriteLib, to_buf: Affine2) {
    let buf_to_world = to_buf.inverse();
    for item in items {
        let Some(img) = sprites.get(item.sprite) else { continue };
        let m = to_buf * item.world;
        if m.matrix2.determinant().abs() < 1e-8 {
            continue;
        }
        let inv = m.inverse();
        let corners = quad_corners(m, Vec2::new(img.width() as f32, img.height() as f32));
        let a = corners.iter().fold(Vec2::splat(f32::INFINITY), |a, c| a.min(*c)).floor().max(Vec2::ZERO);
        let b = corners
            .iter()
            .fold(Vec2::splat(f32::NEG_INFINITY), |a, c| a.max(*c))
            .ceil()
            .min(Vec2::new(w as f32, h as f32));
        for y in a.y as u32..b.y as u32 {
            for x in a.x as u32..b.x as u32 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let src = inv.transform_point2(p);
                let mut s = sample_alpha(img, src.x, src.y) * item.color.alpha;
                if s <= 0.0 {
                    continue;
                }
                if !item.masks.is_empty() {
                    s *= crate::effects::mask_factor(&item.masks, buf_to_world.transform_point2(p));
                }
                let d = &mut buf[(y * w + x) as usize];
                *d = s + *d * (1.0 - s);
            }
        }
    }
}

/// Рисует силуэт тени. `clip` — размер кадра: всё, что дальше от него, чем размытие, не считается.
pub fn render_shadow(items: &[DrawItem<'_>], layer: &ShadowLayer, sprites: &SpriteLib, view: Affine2, clip: Option<(u32, u32)>) -> Option<ShadowImage> {
    let scale = view.matrix2.determinant().abs().sqrt();
    let sh = &layer.shadow;
    let view_s = Affine2::from_translation(view.matrix2 * sh.offset()) * view;
    let r = box_radius(sh.blur.max(0.0) * scale * 0.5);
    let margin = (3 * r + 1) as f32;

    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = Vec2::splat(f32::NEG_INFINITY);
    for &i in &layer.members {
        let Some(img) = sprites.get(items[i].sprite) else { continue };
        for c in quad_corners(view_s * items[i].world, Vec2::new(img.width() as f32, img.height() as f32)) {
            lo = lo.min(c);
            hi = hi.max(c);
        }
    }
    if !lo.x.is_finite() {
        return None;
    }
    lo = (lo - Vec2::splat(margin)).floor();
    hi = (hi + Vec2::splat(margin)).ceil();
    if let Some((w, h)) = clip {
        lo = lo.max(Vec2::splat(-margin));
        hi = hi.min(Vec2::new(w as f32, h as f32) + Vec2::splat(margin));
    }
    if hi.x <= lo.x || hi.y <= lo.y {
        return None;
    }
    let (w, h) = ((hi.x - lo.x) as u32, (hi.y - lo.y) as u32);
    if (w as u64) * (h as u64) > 64_000_000 {
        return None;
    }

    let mut alpha = vec![0.0f32; (w * h) as usize];
    let to_buf = Affine2::from_translation(-lo) * view_s;
    accumulate_alpha(&mut alpha, w, h, layer.members.iter().map(|&i| &items[i]), sprites, to_buf);
    blur(&mut alpha, w as usize, h as usize, r);
    if sh.clip {
        // только поверх нарисованного ниже: умножаем на покрытие предыдущих элементов (без сдвига)
        let mut below = vec![0.0f32; (w * h) as usize];
        accumulate_alpha(&mut below, w, h, items[..layer.before].iter(), sprites, Affine2::from_translation(-lo) * view);
        for (a, b) in alpha.iter_mut().zip(&below) {
            *a *= b;
        }
    }
    Some(ShadowImage { x: lo.x as i32, y: lo.y as i32, w, h, alpha })
}

/// Накладывает тень на премультиплицированный буфер `w×h`.
fn composite_shadow(acc: &mut [[f32; 4]], w: u32, h: u32, img: &ShadowImage, sh: &DropShadow) {
    let c = sh.color.map(|v| v as f32 / 255.0);
    let op = sh.opacity.clamp(0.0, 1.0);
    for sy in 0..img.h as i32 {
        let y = img.y + sy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        for sx in 0..img.w as i32 {
            let x = img.x + sx;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let a = img.alpha[(sy as u32 * img.w + sx as u32) as usize] * op;
            if a <= 0.0 {
                continue;
            }
            let d = &mut acc[(y as u32 * w + x as u32) as usize];
            let s = [c[0] * a, c[1] * a, c[2] * a, a];
            for i in 0..4 {
                d[i] = s[i] + d[i] * (1.0 - a);
            }
        }
    }
}

/// Рендер одного списка отрисовки в буфер `w×h`; `view` переводит мир в пиксели кадра.
/// Рисует элемент в премультиплицированный буфер `w×h`; `to_buf` переводит мир в пиксели буфера.
fn draw_item(acc: &mut [[f32; 4]], w: u32, h: u32, item: &DrawItem<'_>, img: &RgbaImage, to_buf: Affine2) {
    let m = to_buf * item.world;
    if m.matrix2.determinant().abs() < 1e-8 {
        return;
    }
    let inv = m.inverse();
    let buf_to_world = to_buf.inverse();
    let corners = quad_corners(m, Vec2::new(img.width() as f32, img.height() as f32));
    let lo = corners.iter().fold(Vec2::splat(f32::INFINITY), |a, c| a.min(*c)).floor().max(Vec2::ZERO);
    let hi = corners
        .iter()
        .fold(Vec2::splat(f32::NEG_INFINITY), |a, c| a.max(*c))
        .ceil()
        .min(Vec2::new(w as f32, h as f32));
    for y in lo.y as u32..hi.y as u32 {
        for x in lo.x as u32..hi.x as u32 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let src = inv.transform_point2(p);
            let mut s = item.color.apply_premul(sample_premul(img, src.x, src.y));
            if !item.masks.is_empty() {
                let k = crate::effects::mask_factor(&item.masks, buf_to_world.transform_point2(p));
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

/// Размытый элемент: премультиплицированные пиксели в пространстве `view`.
#[derive(Clone, Debug)]
pub struct BlurredItem {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub px: Vec<[f32; 4]>,
}

/// Рисует элемент отдельно и размывает. `clip` — размер кадра (дальше размытия от него не считаем).
pub fn render_blurred(item: &DrawItem<'_>, sprites: &SpriteLib, view: Affine2, clip: Option<(u32, u32)>) -> Option<BlurredItem> {
    let img = sprites.get(item.sprite)?;
    let scale = view.matrix2.determinant().abs().sqrt();
    let r = box_radius(item.blur * scale * 0.5);
    let margin = (3 * r + 1) as f32;
    let corners = quad_corners(view * item.world, Vec2::new(img.width() as f32, img.height() as f32));
    let mut lo = corners.iter().fold(Vec2::splat(f32::INFINITY), |a, c| a.min(*c));
    let mut hi = corners.iter().fold(Vec2::splat(f32::NEG_INFINITY), |a, c| a.max(*c));
    lo = (lo - Vec2::splat(margin)).floor();
    hi = (hi + Vec2::splat(margin)).ceil();
    if let Some((w, h)) = clip {
        lo = lo.max(Vec2::splat(-margin));
        hi = hi.min(Vec2::new(w as f32, h as f32) + Vec2::splat(margin));
    }
    if !(hi.x > lo.x && hi.y > lo.y) {
        return None;
    }
    let (w, h) = ((hi.x - lo.x) as u32, (hi.y - lo.y) as u32);
    if (w as u64) * (h as u64) > 64_000_000 {
        return None;
    }
    let mut px = vec![[0.0f32; 4]; (w * h) as usize];
    draw_item(&mut px, w, h, item, img, Affine2::from_translation(-lo) * view);
    if r > 0 {
        let mut ch = vec![0.0f32; px.len()];
        for c in 0..4 {
            for (dst, p) in ch.iter_mut().zip(&px) {
                *dst = p[c];
            }
            blur(&mut ch, w as usize, h as usize, r);
            for (p, v) in px.iter_mut().zip(&ch) {
                p[c] = *v;
            }
        }
    }
    Some(BlurredItem { x: lo.x as i32, y: lo.y as i32, w, h, px })
}

/// Накладывает размытый элемент поверх буфера.
fn composite_blurred(acc: &mut [[f32; 4]], w: u32, h: u32, b: &BlurredItem) {
    for sy in 0..b.h as i32 {
        let y = b.y + sy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        for sx in 0..b.w as i32 {
            let x = b.x + sx;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let s = b.px[(sy as u32 * b.w + sx as u32) as usize];
            if s[3] <= 0.0 {
                continue;
            }
            let d = &mut acc[(y as u32 * w + x as u32) as usize];
            for i in 0..4 {
                d[i] = s[i] + d[i] * (1.0 - s[3]);
            }
        }
    }
}

/// Порог, ниже которого размытие не делаем.
pub const MIN_BLUR: f32 = 0.05;

/// Рендер одного списка отрисовки в буфер `w×h`; `view` переводит мир в пиксели кадра.
pub fn render_items(items: &[DrawItem<'_>], sprites: &SpriteLib, view: Affine2, w: u32, h: u32) -> RgbaImage {
    let mut acc = vec![[0.0f32; 4]; (w * h) as usize];
    let layers = shadow_layers(items);
    for (index, item) in items.iter().enumerate() {
        for layer in layers.iter().filter(|l| l.before == index) {
            if let Some(img) = render_shadow(items, layer, sprites, view, Some((w, h))) {
                composite_shadow(&mut acc, w, h, &img, &layer.shadow);
            }
        }
        if item.blur > MIN_BLUR {
            if let Some(b) = render_blurred(item, sprites, view, Some((w, h))) {
                composite_blurred(&mut acc, w, h, &b);
            }
            continue;
        }
        let Some(img) = sprites.get(item.sprite) else { continue };
        draw_item(&mut acc, w, h, item, img, view);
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

    #[test]
    fn drop_shadow() {
        let mut rig = Rig::default();
        let group = rig.add_part("group", None, Vec2::ZERO, None);
        let id = rig.add_part("box", Some("box".into()), Vec2::ZERO, Some(group));
        rig.parts[id].base.pos = Vec2::ZERO;
        rig.parts[group].effect.shadow =
            DropShadow { on: true, color: [0, 0, 255], opacity: 1.0, angle: 0.0, distance: 4.0, blur: 0.0, ..Default::default() };
        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));

        let items = rig.evaluate(None, 0.0);
        assert_eq!(shadow_layers(&items).len(), 1);
        let img = render_items(&items, &lib, Affine2::IDENTITY, 12, 4);
        // сам спрайт поверх тени, справа — синяя тень, ещё дальше пусто
        assert_eq!(img.get_pixel(2, 1).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(6, 1).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(10, 1)[3], 0);

        // размытие расплывается за край, а площадь сохраняется
        rig.parts[group].effect.shadow.blur = 4.0;
        let items = rig.evaluate(None, 0.0);
        let layer = &shadow_layers(&items)[0];
        let sh = render_shadow(&items, layer, &lib, Affine2::IDENTITY, None).unwrap();
        let total: f32 = sh.alpha.iter().sum();
        assert!((total - 16.0).abs() < 0.1, "{total}");
        assert!(sh.x < 4 - 2);

        // при обрезке по содержимому экспорт захватывает тень
        rig.states.push(State::new("s", 1));
        let (min, max) = state_bounds(&rig, Some(0), 1, &lib).unwrap();
        assert!(max.x >= 4.0 + 4.0 + 6.0 - 0.5 && min.x <= -6.0 + 4.0 + 0.5, "{min} {max}");
    }

    #[test]
    fn shadow_children_and_clip() {
        let mut rig = Rig::default();
        let body = rig.add_part("body", Some("body".into()), Vec2::ZERO, None);
        let arm = rig.add_part("arm", Some("arm".into()), Vec2::ZERO, Some(body));
        rig.parts[body].base.pos = Vec2::ZERO;
        rig.parts[arm].base.pos = Vec2::ZERO;
        rig.parts[arm].z = 1;
        let mut lib = SpriteLib::new();
        lib.insert("body".into(), RgbaImage::from_pixel(8, 4, Rgba([255, 255, 255, 255])));
        lib.insert("arm".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));
        let shadow = DropShadow { on: true, color: [0, 0, 0], opacity: 1.0, angle: 0.0, distance: 4.0, blur: 0.0, ..Default::default() };

        // без дочерних: силуэт только из самого тела
        rig.parts[body].effect.shadow = DropShadow { children: false, ..shadow };
        let items = rig.evaluate(None, 0.0);
        assert_eq!(shadow_layers(&items)[0].members.len(), 1);
        rig.parts[body].effect.shadow.on = false;

        // тень руки поверх тела видна, за его краем — нет
        rig.parts[arm].effect.shadow = DropShadow { clip: true, ..shadow };
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4);
        assert_eq!(img.get_pixel(5, 1).0, [0, 0, 0, 255]);
        rig.parts[arm].base.pos.x = 4.0;
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4);
        assert_eq!(img.get_pixel(9, 1)[3], 0);
        rig.parts[arm].effect.shadow.clip = false;
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4);
        assert_eq!(img.get_pixel(9, 1)[3], 255);
    }

    #[test]
    fn layer_blur() {
        let mut rig = Rig::default();
        let group = rig.add_part("group", None, Vec2::ZERO, None);
        let id = rig.add_part("box", Some("box".into()), Vec2::ZERO, Some(group));
        rig.parts[id].base.pos = Vec2::new(8.0, 8.0);
        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));

        // размытие группы действует на детей; площадь сохраняется, края расплываются
        rig.parts[group].effect.blur = 4.0;
        rig.parts[group].effect.blur_on = true;
        let items = rig.evaluate(None, 0.0);
        assert!((items[0].blur - 4.0).abs() < 1e-6);
        let img = render_items(&items, &lib, Affine2::IDENTITY, 20, 20);
        let total: f32 = img.pixels().map(|p| p[3] as f32 / 255.0).sum();
        assert!((total - 16.0).abs() < 0.3, "{total}");
        assert!(img.get_pixel(6, 9)[3] > 0 && img.get_pixel(9, 9)[3] < 255);
        // цвет не темнеет на краях (премультипликация)
        assert_eq!(img.get_pixel(6, 9)[0], 255);

        // размытия складываются, ключи состояния анимируют размытие
        rig.parts[id].effect.blur = 3.0;
        rig.parts[id].effect.blur_on = true;
        assert!((rig.evaluate(None, 0.0)[0].blur - 5.0).abs() < 1e-5);
        rig.states.push(State::new("s", 10));
        let mut e = rig.parts[id].effect;
        e.blur = 0.0;
        rig.set_effect(id, Some(0), 0, e);
        e.blur = 6.0;
        rig.set_effect(id, Some(0), 8, e);
        let st = &rig.states[0];
        assert!((rig.effect_of(id, Some(st), 4.0).blur - 3.0).abs() < 1e-5);
        let old: crate::effects::FxOffset = serde_json::from_str(r#"{"alpha":0.5,"brightness":0.0,"tint_amount":0.0}"#).unwrap();
        assert_eq!(old.blur, 0.0);
    }
}
