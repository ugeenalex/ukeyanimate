//! CPU-рендер кадров и сборка спрайтшитов. Не зависит от GPU/UI — можно гонять в CI и из CLI.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use glam::{Affine2, Vec2};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::bend::{Deform, GridMesh};
use crate::effects::{DropShadow, Outline, OutlinePos};
use crate::rig::{DrawItem, LayerFx, PartId, Rig};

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
    rect_corners(world, Vec2::ZERO, size)
}

fn rect_corners(world: Affine2, lo: Vec2, hi: Vec2) -> [Vec2; 4] {
    [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)].map(|p| world.transform_point2(p))
}

/// Углы прямоугольника, в который попадает картинка элемента (с учётом изгиба), под матрицей `m`.
fn item_corners(m: Affine2, item: &DrawItem<'_>, img: &RgbaImage) -> [Vec2; 4] {
    match &item.deform {
        Some(d) => {
            let (lo, hi) = GridMesh::new(sprite_size(img), Some(d), 1).bounds();
            rect_corners(m, lo, hi)
        }
        None => quad_corners(m, sprite_size(img)),
    }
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
            let corners = item_corners(item.world, item, img);
            // размытие и пикселизация расплываются за края спрайта
            let spread = Vec2::splat(item.blur * 1.5 + item.pixelate);
            for c in corners {
                min = min.min(c - spread);
                max = max.max(c + spread);
            }
            // тени и контуры выходят за силуэт
            for owner in &item.layers {
                let (off, spread) = match owner.fx {
                    LayerFx::Shadow(sh) => (sh.offset(), sh.spread()),
                    LayerFx::Outline(o) => (Vec2::ZERO, o.spread()),
                };
                for c in corners {
                    min = min.min(c + off - Vec2::splat(spread));
                    max = max.max(c + off + Vec2::splat(spread));
                }
            }
        }
    }
    min.x.is_finite().then_some((min.floor(), max.ceil()))
}

/// Билинейная выборка по центрам пикселей: `(u, v)` — координаты в пикселях изображения.
/// `fetch` достаёт значение пикселя; за краем изображения — `T::default()` (прозрачно).
fn bilinear<T: Copy + Default>(img: &RgbaImage, u: f32, v: f32, fetch: impl Fn(&Rgba<u8>) -> T, lerp: impl Fn(T, T, f32) -> T) -> T {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |xi: i32, yi: i32| if xi < 0 || yi < 0 || xi >= w || yi >= h { T::default() } else { fetch(img.get_pixel(xi as u32, yi as u32)) };
    let top = lerp(px(x0, y0), px(x0 + 1, y0), fx);
    let bot = lerp(px(x0, y0 + 1), px(x0 + 1, y0 + 1), fx);
    lerp(top, bot, fy)
}

/// Премультиплицированный цвет в точке изображения.
fn sample_premul(img: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    bilinear(
        img,
        u,
        v,
        |&Rgba([r, g, b, a])| {
            let a = a as f32 / 255.0;
            [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a]
        },
        |p, q, t| std::array::from_fn(|i| p[i] + (q[i] - p[i]) * t),
    )
}

/// Альфа в точке изображения.
fn sample_alpha(img: &RgbaImage, u: f32, v: f32) -> f32 {
    bilinear(img, u, v, |p| p[3] as f32 / 255.0, |p, q, t| p + (q - p) * t)
}

/// Наложение «over» премультиплицированного пикселя.
fn over(dst: &mut [f32; 4], src: [f32; 4]) {
    let k = 1.0 - src[3];
    for i in 0..4 {
        dst[i] = src[i] + dst[i] * k;
    }
}

/// Пиксели буфера `w×h`, которые может задеть изображение `size` под матрицей `m`.
fn covered_pixels(corners: &[Vec2], w: u32, h: u32) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let lo = corners.iter().fold(Vec2::splat(f32::INFINITY), |a, c| a.min(*c)).floor().max(Vec2::ZERO);
    let hi = corners.iter().fold(Vec2::splat(f32::NEG_INFINITY), |a, c| a.max(*c)).ceil().min(Vec2::new(w as f32, h as f32));
    if !(hi.x > lo.x && hi.y > lo.y) {
        return (0..0, 0..0);
    }
    (lo.x as u32..hi.x as u32, lo.y as u32..hi.y as u32)
}

/// Обходит пиксели буфера, покрытые элементом: `f(индекс, точка в мире, точка в изображении)`.
fn for_each_pixel(item: &DrawItem<'_>, img: &RgbaImage, w: u32, h: u32, to_buf: Affine2, mut f: impl FnMut(usize, Vec2, Vec2)) {
    let m = to_buf * item.world;
    if m.matrix2.determinant().abs() < 1e-8 {
        return;
    }
    if let Some(d) = &item.deform {
        return for_each_bent_pixel(item.world, d, img, w, h, m, f);
    }
    let (inv, buf_to_world) = (m.inverse(), to_buf.inverse());
    let (xs, ys) = covered_pixels(&quad_corners(m, sprite_size(img)), w, h);
    for y in ys {
        for x in xs.clone() {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            f((y * w + x) as usize, buf_to_world.transform_point2(p), inv.transform_point2(p));
        }
    }
}

/// Изогнутая картинка: растеризация треугольников сетки. Маски берутся в точке до изгиба,
/// чтобы градиент «ехал» вместе с картинкой.
fn for_each_bent_pixel(world: Affine2, d: &Deform, img: &RgbaImage, w: u32, h: u32, m: Affine2, mut f: impl FnMut(usize, Vec2, Vec2)) {
    let mesh = GridMesh::new(sprite_size(img), Some(d), 1);
    let buf: Vec<Vec2> = mesh.bent.iter().map(|p| m.transform_point2(*p)).collect();
    // правило «верх-лево» по направлению ребра: общее ребро соседних треугольников рисуется один раз
    let owns = |e: f32, d: Vec2| e > 0.0 || (e == 0.0 && (d.y > 0.0 || (d.y == 0.0 && d.x > 0.0)));
    for [i0, i1, i2] in mesh.triangles() {
        let (mut a, mut b, c) = (buf[i0], buf[i1], buf[i2]);
        let (mut ra, mut rb, rc) = (mesh.rest[i0], mesh.rest[i1], mesh.rest[i2]);
        let mut area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-9 {
            continue;
        }
        if area < 0.0 {
            (a, b, ra, rb) = (b, a, rb, ra);
            area = -area;
        }
        let (xs, ys) = covered_pixels(&[a, b, c], w, h);
        for y in ys {
            for x in xs.clone() {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let (e0, e1, e2) = ((c - b).perp_dot(p - b), (a - c).perp_dot(p - c), (b - a).perp_dot(p - a));
                if owns(e0, c - b) && owns(e1, a - c) && owns(e2, b - a) {
                    let src = (ra * e0 + rb * e1 + rc * e2) / area;
                    f((y * w + x) as usize, world.transform_point2(src), src);
                }
            }
        }
    }
}

/// Множитель масок элемента в мировой точке: градиентные маски и слои-маски.
fn masks_at(item: &DrawItem<'_>, world: Vec2, sprites: &SpriteLib) -> f32 {
    let mut k = if item.masks.is_empty() { 1.0 } else { crate::effects::mask_factor(&item.masks, world) };
    for c in &item.clips {
        // картинки маски нет — маска ничего не пропускает
        k *= sprites.get(c.sprite).map_or(0.0, |img| {
            let p = c.world_to_local.transform_point2(world);
            sample_alpha(img, p.x, p.y)
        });
    }
    k
}

/// Рисует элемент в премультиплицированный буфер `w×h`; `to_buf` переводит мир в пиксели буфера.
fn draw_item(acc: &mut [[f32; 4]], w: u32, h: u32, item: &DrawItem<'_>, img: &RgbaImage, sprites: &SpriteLib, to_buf: Affine2) {
    for_each_pixel(item, img, w, h, to_buf, |i, world, src| {
        let k = masks_at(item, world, sprites);
        let s = item.color.apply_premul(sample_premul(img, src.x, src.y)).map(|c| c * k);
        if s[3] > 0.0 {
            over(&mut acc[i], s);
        }
    });
}

/// Альфа-покрытие элементов в буфере `w×h`.
fn accumulate_alpha<'a, 'b: 'a>(buf: &mut [f32], w: u32, h: u32, items: impl Iterator<Item = &'a DrawItem<'b>>, sprites: &SpriteLib, to_buf: Affine2) {
    for item in items {
        let Some(img) = sprites.get(item.sprite) else { continue };
        for_each_pixel(item, img, w, h, to_buf, |i, world, src| {
            let s = sample_alpha(img, src.x, src.y) * item.color.alpha;
            if s > 0.0 {
                let s = s * masks_at(item, world, sprites);
                buf[i] = s + buf[i] * (1.0 - s);
            }
        });
    }
}

/// Эффект части по силуэту поддерева (тень или контур): из каких элементов силуэт и где его рисовать.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectLayer {
    pub owner: PartId,
    pub fx: LayerFx,
    /// Индексы элементов списка отрисовки.
    pub members: Vec<usize>,
    /// Рисуется перед элементом с этим индексом; `items.len()` — после всех.
    /// Тень и внешний контур — под первым элементом поддерева, остальные контуры — над последним.
    pub at: usize,
}

/// Тени и контуры списка отрисовки в порядке рисования.
pub fn effect_layers(items: &[DrawItem<'_>]) -> Vec<EffectLayer> {
    let mut layers: Vec<EffectLayer> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        for o in &item.layers {
            match layers.iter_mut().find(|l| l.owner == o.part && std::mem::discriminant(&l.fx) == std::mem::discriminant(&o.fx)) {
                Some(l) => l.members.push(i),
                None => layers.push(EffectLayer { owner: o.part, fx: o.fx, members: vec![i], at: i }),
            }
        }
    }
    for l in &mut layers {
        if matches!(l.fx, LayerFx::Outline(o) if o.on_top()) {
            l.at = l.members.last().map_or(l.at, |m| m + 1);
        }
    }
    layers.sort_by_key(|l| l.at);
    layers
}

/// Картинка эффекта в пикселях пространства `view`: левый верхний угол `(x, y)`, размер `w×h`.
#[derive(Clone, Debug)]
pub struct Layer<T> {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub px: Vec<T>,
}

/// Готовая картинка эффекта: премультиплицированные пиксели.
pub type EffectImage = Layer<[f32; 4]>;

/// Самый большой буфер эффекта (в пикселях), который ещё считаем.
const MAX_LAYER_PIXELS: u64 = 64_000_000;

/// Область для эффекта: границы содержимого `corners` с полями `margin`, обрезанные
/// до кадра `clip` (с теми же полями — размытие затекает из-за края). Возвращает угол и размер.
fn layer_region(corners: impl IntoIterator<Item = Vec2>, margin: f32, clip: Option<(u32, u32)>) -> Option<(Vec2, u32, u32)> {
    let (mut lo, mut hi) = corners.into_iter().fold((Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)), |(lo, hi), c| (lo.min(c), hi.max(c)));
    if !lo.x.is_finite() {
        return None;
    }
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
    (w as u64 * h as u64 <= MAX_LAYER_PIXELS).then_some((lo, w, h))
}

/// Радиус бокс-фильтра для трёх проходов, приближающих гаусс с `sigma`.
fn box_radius(sigma: f32) -> usize {
    if sigma <= 0.0 {
        return 0;
    }
    let w = (4.0 * sigma * sigma + 1.0).sqrt();
    ((w - 1.0) / 2.0).round().max(0.0) as usize
}

/// Радиус фильтра и поле вокруг содержимого для размытия `blur` (мировые px) при масштабе вида `scale`.
fn blur_params(blur: f32, scale: f32) -> (usize, f32) {
    let r = box_radius(blur.max(0.0) * scale * 0.5);
    (r, (3 * r + 1) as f32)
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

fn view_scale(view: Affine2) -> f32 {
    view.matrix2.determinant().abs().sqrt()
}

fn sprite_size(img: &RgbaImage) -> Vec2 {
    Vec2::new(img.width() as f32, img.height() as f32)
}

/// Заливка маски цветом: премультиплицированные пиксели.
fn colorize(alpha: Vec<f32>, color: [u8; 3], opacity: f32) -> Vec<[f32; 4]> {
    let c = color.map(|v| v as f32 / 255.0);
    alpha
        .into_iter()
        .map(|a| {
            let a = (a * opacity).clamp(0.0, 1.0);
            [c[0] * a, c[1] * a, c[2] * a, a]
        })
        .collect()
}

/// Картинка тени или контура. `clip` — размер кадра: всё, что дальше от него, чем эффект, не считается.
pub fn render_layer(items: &[DrawItem<'_>], layer: &EffectLayer, sprites: &SpriteLib, view: Affine2, clip: Option<(u32, u32)>) -> Option<EffectImage> {
    match layer.fx {
        LayerFx::Shadow(sh) => render_shadow(items, layer, &sh, sprites, view, clip),
        LayerFx::Outline(o) => render_outline(items, layer, &o, sprites, view, clip),
    }
}

fn member_corners<'a>(items: &'a [DrawItem<'_>], layer: &'a EffectLayer, sprites: &'a SpriteLib, m: Affine2) -> impl Iterator<Item = Vec2> + 'a {
    layer.members.iter().filter_map(move |&i| Some(item_corners(m * items[i].world, &items[i], sprites.get(items[i].sprite)?))).flatten()
}

fn render_shadow(
    items: &[DrawItem<'_>],
    layer: &EffectLayer,
    sh: &DropShadow,
    sprites: &SpriteLib,
    view: Affine2,
    clip: Option<(u32, u32)>,
) -> Option<EffectImage> {
    let view_s = Affine2::from_translation(view.matrix2 * sh.offset()) * view;
    let (r, margin) = blur_params(sh.blur, view_scale(view));
    let (lo, w, h) = layer_region(member_corners(items, layer, sprites, view_s), margin, clip)?;

    let len = w as usize * h as usize;
    let mut alpha = vec![0.0f32; len];
    accumulate_alpha(&mut alpha, w, h, layer.members.iter().map(|&i| &items[i]), sprites, Affine2::from_translation(-lo) * view_s);
    blur(&mut alpha, w as usize, h as usize, r);
    if sh.clip {
        // только поверх нарисованного ниже: умножаем на покрытие предыдущих элементов (без сдвига)
        let mut below = vec![0.0f32; len];
        accumulate_alpha(&mut below, w, h, items[..layer.at].iter(), sprites, Affine2::from_translation(-lo) * view);
        for (a, b) in alpha.iter_mut().zip(&below) {
            *a *= b;
        }
    }
    Some(Layer { x: lo.x as i32, y: lo.y as i32, w, h, px: colorize(alpha, sh.color, sh.opacity.clamp(0.0, 1.0)) })
}

/// Точное евклидово расстояние до ближайшей отмеченной точки (Felzenszwalb–Huttenlocher), в пикселях.
fn distance_to(mask: impl Fn(usize) -> bool, w: usize, h: usize) -> Vec<f32> {
    const INF: f32 = 1e20;
    let mut d: Vec<f32> = (0..w * h).map(|i| if mask(i) { 0.0 } else { INF }).collect();
    let n = w.max(h);
    let (mut f, mut out, mut v, mut z) = (vec![0.0f32; n], vec![0.0f32; n], vec![0usize; n], vec![0.0f32; n + 1]);
    // одномерное преобразование квадратов расстояний: нижняя огибающая парабол
    let mut pass = |f: &[f32], out: &mut [f32], len: usize| {
        let mut k = 0;
        v[0] = 0;
        z[0] = -INF;
        z[1] = INF;
        for q in 1..len {
            loop {
                let p = v[k];
                let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
                if s <= z[k] && k > 0 {
                    k -= 1;
                } else {
                    k += 1;
                    v[k] = q;
                    z[k] = s;
                    z[k + 1] = INF;
                    break;
                }
            }
        }
        k = 0;
        for (q, o) in out[..len].iter_mut().enumerate() {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            *o = (q as f32 - p as f32).powi(2) + f[p];
        }
    };
    for y in 0..h {
        f[..w].copy_from_slice(&d[y * w..(y + 1) * w]);
        pass(&f, &mut out, w);
        d[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    for x in 0..w {
        for y in 0..h {
            f[y] = d[y * w + x];
        }
        pass(&f, &mut out, h);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    d.into_iter().map(f32::sqrt).collect()
}

fn render_outline(
    items: &[DrawItem<'_>],
    layer: &EffectLayer,
    o: &Outline,
    sprites: &SpriteLib,
    view: Affine2,
    clip: Option<(u32, u32)>,
) -> Option<EffectImage> {
    let width = o.width.max(0.0) * view_scale(view);
    if width <= 0.0 {
        return None;
    }
    let margin = width + 3.0;
    let (lo, w, h) = layer_region(member_corners(items, layer, sprites, view), margin, clip)?;
    let (wu, hu) = (w as usize, h as usize);
    let mut cover = vec![0.0f32; wu * hu];
    accumulate_alpha(&mut cover, w, h, layer.members.iter().map(|&i| &items[i]), sprites, Affine2::from_translation(-lo) * view);

    // знаковое расстояние до края силуэта: снаружи плюс, внутри минус, край — 0
    let to_inside = distance_to(|i| cover[i] >= 0.5, wu, hu);
    let to_outside = distance_to(|i| cover[i] < 0.5, wu, hu);
    let alpha = (0..wu * hu)
        .map(|i| {
            let s = if cover[i] >= 0.5 { 0.5 - to_outside[i] } else { to_inside[i] - 0.5 };
            // полоса [lo, hi] со сглаживанием в полпикселя
            let band = |lo: f32, hi: f32| ((s - lo).min(hi - s) + 0.5).clamp(0.0, 1.0);
            match o.position {
                // внутренний край уходит под силуэт, чтобы не было щели
                OutlinePos::Outside => band(-1.0, width),
                OutlinePos::Center => band(-width * 0.5, width * 0.5),
                // наружный край — по покрытию силуэта, он же сглаживает
                OutlinePos::Inside => band(-width, 1.0) * cover[i],
            }
        })
        .collect();
    Some(Layer { x: lo.x as i32, y: lo.y as i32, w, h, px: colorize(alpha, o.color, 1.0) })
}

/// Нужно ли рисовать элемент через отдельный буфер (размытие, пикселизация).
pub fn needs_filter(item: &DrawItem<'_>) -> bool {
    item.blur > MIN_BLUR || item.pixelate > 1.0
}

/// Рисует элемент отдельно, размывает и пикселизует. `grid` — мировая точка, от которой идёт сетка
/// пикселизации (левый верхний угол холста). `clip` — размер кадра (дальше эффекта не считаем).
pub fn render_filtered(item: &DrawItem<'_>, sprites: &SpriteLib, view: Affine2, clip: Option<(u32, u32)>, grid: Vec2) -> Option<EffectImage> {
    let img = sprites.get(item.sprite)?;
    let scale = view_scale(view);
    let (r, margin) = blur_params(item.blur, scale);
    let block = if item.pixelate > 1.0 { item.pixelate * scale } else { 0.0 };
    let (mut lo, mut w, mut h) = layer_region(item_corners(view * item.world, item, img), margin + block, clip)?;
    let anchor = view.transform_point2(grid);
    if block > 0.0 {
        // область по границам блоков, чтобы крайние блоки были целыми
        let a = ((lo - anchor) / block).floor() * block + anchor;
        let b = ((lo + Vec2::new(w as f32, h as f32) - anchor) / block).ceil() * block + anchor;
        lo = a.floor();
        let size = (b.ceil() - lo).max(Vec2::ONE);
        (w, h) = (size.x as u32, size.y as u32);
        if w as u64 * h as u64 > MAX_LAYER_PIXELS {
            return None;
        }
    }
    let (wu, hu) = (w as usize, h as usize);
    let mut px = vec![[0.0f32; 4]; wu * hu];
    draw_item(&mut px, w, h, item, img, sprites, Affine2::from_translation(-lo) * view);
    if r > 0 {
        let mut ch = vec![0.0f32; px.len()];
        for c in 0..4 {
            for (dst, p) in ch.iter_mut().zip(&px) {
                *dst = p[c];
            }
            blur(&mut ch, wu, hu, r);
            for (p, v) in px.iter_mut().zip(&ch) {
                p[c] = *v;
            }
        }
    }
    if block > 0.0 {
        pixelate(&mut px, wu, hu, lo - anchor, block);
    }
    Some(Layer { x: lo.x as i32, y: lo.y as i32, w, h, px })
}

/// Каждый блок сетки заливается средним цветом своих пикселей. `offset` — положение пикселя (0,0)
/// буфера относительно начала сетки.
fn pixelate(px: &mut [[f32; 4]], w: usize, h: usize, offset: Vec2, block: f32) {
    let cell = |i: usize, o: f32| ((i as f32 + 0.5 + o) / block).floor() as i64;
    let (cx0, cy0) = (cell(0, offset.x), cell(0, offset.y));
    let (nx, ny) = ((cell(w - 1, offset.x) - cx0 + 1) as usize, (cell(h - 1, offset.y) - cy0 + 1) as usize);
    let col: Vec<usize> = (0..w).map(|x| (cell(x, offset.x) - cx0) as usize).collect();
    let row: Vec<usize> = (0..h).map(|y| (cell(y, offset.y) - cy0) as usize).collect();
    let mut sum = vec![[0.0f32; 4]; nx * ny];
    let mut count = vec![0u32; nx * ny];
    for y in 0..h {
        for x in 0..w {
            let k = row[y] * nx + col[x];
            let p = px[y * w + x];
            for c in 0..4 {
                sum[k][c] += p[c];
            }
            count[k] += 1;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let k = row[y] * nx + col[x];
            px[y * w + x] = sum[k].map(|v| v / count[k] as f32);
        }
    }
}

/// Накладывает картинку эффекта поверх буфера `w×h`.
fn composite(acc: &mut [[f32; 4]], w: u32, h: u32, layer: &EffectImage) {
    let xs = layer.x.max(0)..(layer.x + layer.w as i32).min(w as i32);
    let ys = layer.y.max(0)..(layer.y + layer.h as i32).min(h as i32);
    for y in ys {
        for x in xs.clone() {
            let s = layer.px[((y - layer.y) as u32 * layer.w + (x - layer.x) as u32) as usize];
            if s[3] > 0.0 {
                over(&mut acc[(y as u32 * w + x as u32) as usize], s);
            }
        }
    }
}

/// Порог, ниже которого размытие не делаем.
pub const MIN_BLUR: f32 = 0.05;

/// Рендер одного списка отрисовки в буфер `w×h`; `view` переводит мир в пиксели кадра,
/// `grid` — начало сетки пикселизации в мире (левый верхний угол холста).
pub fn render_items(items: &[DrawItem<'_>], sprites: &SpriteLib, view: Affine2, w: u32, h: u32, grid: Vec2) -> RgbaImage {
    let mut acc = vec![[0.0f32; 4]; w as usize * h as usize];
    let layers = effect_layers(items);
    let draw_layers = |acc: &mut Vec<[f32; 4]>, at: usize| {
        for layer in layers.iter().filter(|l| l.at == at) {
            if let Some(img) = render_layer(items, layer, sprites, view, Some((w, h))) {
                composite(acc, w, h, &img);
            }
        }
    };
    for (index, item) in items.iter().enumerate() {
        draw_layers(&mut acc, index);
        if needs_filter(item) {
            if let Some(b) = render_filtered(item, sprites, view, Some((w, h)), grid) {
                composite(&mut acc, w, h, &b);
            }
            continue;
        }
        let Some(img) = sprites.get(item.sprite) else { continue };
        draw_item(&mut acc, w, h, item, img, sprites, view);
    }
    draw_layers(&mut acc, items.len());
    RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b, a] = acc[y as usize * w as usize + x as usize];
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// Начало сетки пикселизации в мире (левый верхний угол холста).
    pub grid: Vec2,
    /// Фон кадров (фон холста проекта); `None` — прозрачные.
    pub background: Option<[u8; 4]>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { area: ExportArea::Trim { padding: 2 }, layout: ExportLayout::SpriteSheet, grid: Vec2::ZERO, background: None }
    }
}

/// Размер кадра, сетка листа и перевод мира в пиксели кадра для состояния.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateLayout {
    pub frames: u32,
    pub frame_width: u32,
    pub frame_height: u32,
    /// Сетка листа спрайтов; у отдельных кадров — 1×1.
    pub columns: u32,
    pub rows: u32,
    pub view: Affine2,
}

impl StateLayout {
    /// Размер итогового PNG: лист целиком или один кадр.
    #[must_use]
    pub const fn image_size(&self) -> [u32; 2] {
        [self.frame_width * self.columns, self.frame_height * self.rows]
    }
}

/// Раскладка состояния `si` по настройкам экспорта.
pub fn state_layout(rig: &Rig, si: usize, sprites: &SpriteLib, opts: &ExportOptions) -> Result<StateLayout> {
    let frames = rig.states[si].length.max(1);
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
    let (columns, rows) = if opts.layout == ExportLayout::SpriteSheet {
        let c = (frames as f32).sqrt().ceil() as u32;
        (c, frames.div_ceil(c))
    } else {
        (1, 1)
    };
    Ok(StateLayout { frames, frame_width: fw, frame_height: fh, columns, rows, view })
}

/// Кадры состояния в масштабе `scale` (1 — как в экспорте, меньше — для предпросмотра).
pub fn render_state_frames(rig: &Rig, si: usize, sprites: &SpriteLib, layout: &StateLayout, opts: &ExportOptions, scale: f32) -> Vec<RgbaImage> {
    let state = &rig.states[si];
    let px = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let (w, h) = (px(layout.frame_width), px(layout.frame_height));
    let view = Affine2::from_scale(Vec2::splat(scale)) * layout.view;
    (0..layout.frames)
        .map(|f| {
            let img = render_items(&rig.evaluate(Some(state), f as f32), sprites, view, w, h, opts.grid);
            match opts.background {
                // кадр поверх фона холста
                Some(bg) => {
                    let mut out = RgbaImage::from_pixel(w, h, image::Rgba(bg));
                    image::imageops::overlay(&mut out, &img, 0, 0);
                    out
                }
                None => img,
            }
        })
        .collect()
}

/// Лист спрайтов из кадров: сетка `columns`, по строкам.
#[must_use]
pub fn sheet(frames: &[RgbaImage], columns: u32) -> RgbaImage {
    let (fw, fh) = frames.first().map_or((1, 1), |f| (f.width(), f.height()));
    let columns = columns.max(1);
    let rows = (frames.len() as u32).div_ceil(columns).max(1);
    let mut out = RgbaImage::new(fw * columns, fh * rows);
    for (f, img) in frames.iter().enumerate() {
        let f = f as u32;
        image::imageops::overlay(&mut out, img, ((f % columns) * fw) as i64, ((f / columns) * fh) as i64);
    }
    out
}

/// Экспорт состояния: `<name>.png` (сетка кадров) + `<name>.json`, опционально `<name>/<n>.png`.
pub fn export_state(rig: &Rig, si: usize, fps: u32, sprites: &SpriteLib, out_dir: &Path, opts: &ExportOptions) -> Result<SheetMeta> {
    let state = &rig.states[si];
    let layout = state_layout(rig, si, sprites, opts)?;
    let sheet_mode = opts.layout == ExportLayout::SpriteSheet;
    let name = sanitize(&state.name);
    std::fs::create_dir_all(out_dir)?;
    let frames = render_state_frames(rig, si, sprites, &layout, opts, 1.0);

    let mut frame_files = Vec::new();
    let image_name = if sheet_mode {
        let file = format!("{name}.png");
        sheet(&frames, layout.columns).save(out_dir.join(&file)).context("не удалось сохранить лист спрайтов")?;
        file
    } else {
        let frames_dir = out_dir.join(&name);
        std::fs::create_dir_all(&frames_dir)?;
        for (f, img) in frames.iter().enumerate() {
            let file = frame_file(&name, f as u32);
            img.save(frames_dir.join(&file))?;
            frame_files.push(format!("{name}/{file}"));
        }
        String::new()
    };
    let origin = layout.view.transform_point2(Vec2::ZERO);
    let meta = SheetMeta {
        state: state.name.clone(),
        fps,
        looped: state.looped,
        frame_count: layout.frames,
        frame_width: layout.frame_width,
        frame_height: layout.frame_height,
        columns: layout.columns,
        rows: layout.rows,
        origin: [origin.x, origin.y],
        image: image_name,
        frames: frame_files,
    };
    std::fs::write(out_dir.join(format!("{name}.json")), serde_json::to_string_pretty(&meta)?)?;
    Ok(meta)
}

/// Имя файла кадра `f` (с нуля); в имени нумерация с 1, как в таймлайне.
#[must_use]
pub fn frame_file(name: &str, f: u32) -> String {
    format!("{name}_{:04}.png", f + 1)
}

pub fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() {
        "state".into()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{Outline, OutlinePos};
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
        let canvas = ExportOptions { area: ExportArea::Rect { min: Vec2::new(-8.0, -8.0), width: 32, height: 16 }, ..ExportOptions::default() };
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
    fn background_fills_frames() {
        let mut rig = Rig::default();
        rig.add_part("box", Some("box".into()), Vec2::ZERO, None);
        rig.states.push(State::new("idle", 1));
        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));
        let opts = ExportOptions {
            area: ExportArea::Rect { min: Vec2::new(-8.0, -8.0), width: 16, height: 16 },
            background: Some([0, 0, 255, 255]),
            ..ExportOptions::default()
        };
        let layout = state_layout(&rig, 0, &lib, &opts).unwrap();
        let frames = render_state_frames(&rig, 0, &lib, &layout, &opts, 1.0);
        // угол — фон, середина — спрайт поверх фона
        assert_eq!(frames[0].get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(frames[0].get_pixel(8, 8).0, [255, 0, 0, 255]);
    }

    #[test]
    fn drop_shadow() {
        let mut rig = Rig::default();
        let group = rig.add_part("group", None, Vec2::ZERO, None);
        let id = rig.add_part("box", Some("box".into()), Vec2::ZERO, Some(group));
        rig.parts[id].base.pos = Vec2::ZERO;
        rig.parts[group].effect.shadow = DropShadow { on: true, color: [0, 0, 255], opacity: 1.0, angle: 0.0, distance: 4.0, blur: 0.0, ..Default::default() };
        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255])));

        let items = rig.evaluate(None, 0.0);
        assert_eq!(effect_layers(&items).len(), 1);
        let img = render_items(&items, &lib, Affine2::IDENTITY, 12, 4, Vec2::ZERO);
        // сам спрайт поверх тени, справа — синяя тень, ещё дальше пусто
        assert_eq!(img.get_pixel(2, 1).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(6, 1).0, [0, 0, 255, 255]);
        assert_eq!(img.get_pixel(10, 1)[3], 0);

        // размытие расплывается за край, а площадь сохраняется
        rig.parts[group].effect.shadow.blur = 4.0;
        let items = rig.evaluate(None, 0.0);
        let layer = &effect_layers(&items)[0];
        let sh = render_layer(&items, layer, &lib, Affine2::IDENTITY, None).unwrap();
        let total: f32 = sh.px.iter().map(|p| p[3]).sum();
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
        assert_eq!(effect_layers(&items)[0].members.len(), 1);
        rig.parts[body].effect.shadow.on = false;

        // тень руки поверх тела видна, за его краем — нет
        rig.parts[arm].effect.shadow = DropShadow { clip: true, ..shadow };
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4, Vec2::ZERO);
        assert_eq!(img.get_pixel(5, 1).0, [0, 0, 0, 255]);
        rig.parts[arm].base.pos.x = 4.0;
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4, Vec2::ZERO);
        assert_eq!(img.get_pixel(9, 1)[3], 0);
        rig.parts[arm].effect.shadow.clip = false;
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 16, 4, Vec2::ZERO);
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
        let img = render_items(&items, &lib, Affine2::IDENTITY, 20, 20, Vec2::ZERO);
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

    #[test]
    fn mask_layer_clips_children() {
        let mut rig = Rig::default();
        // маска 20×20 в (10,10), внутри — красный квадрат 60×60 в (0,0)
        let mask = rig.add_part("mask", Some("m".into()), Vec2::ZERO, None);
        rig.parts[mask].mask = true;
        rig.parts[mask].base.pos = Vec2::new(10.0, 10.0);
        let child = rig.add_part("fill", Some("f".into()), Vec2::ZERO, Some(mask));
        rig.parts[child].base.pos = Vec2::new(-10.0, -10.0);
        let mut lib = SpriteLib::new();
        lib.insert("m".into(), RgbaImage::from_pixel(20, 20, Rgba([0, 0, 255, 255])));
        lib.insert("f".into(), RgbaImage::from_pixel(60, 60, Rgba([255, 0, 0, 255])));
        let items = rig.evaluate(None, 0.0);
        assert_eq!(items.len(), 1, "маска сама не рисуется");
        assert_eq!(items[0].clips.len(), 1);
        let img = render_items(&items, &lib, Affine2::IDENTITY, 60, 60, Vec2::ZERO);
        assert_eq!(*img.get_pixel(20, 20), Rgba([255, 0, 0, 255]));
        assert_eq!(img.get_pixel(5, 5)[3], 0);
        assert_eq!(img.get_pixel(40, 40)[3], 0);
        // в файл флаг пишется только у масок
        let json = serde_json::to_string(&rig).unwrap();
        assert_eq!(json.matches("\"mask\":true").count(), 1);
        assert!(!json.contains("\"mask\":false"));
    }

    #[test]
    fn bend_points() {
        let mut rig = Rig::default();
        let id = rig.add_part("ear", Some("ear".into()), Vec2::new(5.0, 0.0), None);
        rig.parts[id].base.pos = Vec2::new(60.0, 10.0);
        rig.parts[id].bend = vec![Vec2::new(5.0, 0.0), Vec2::new(5.0, 50.0), Vec2::new(5.0, 100.0)];
        let mut lib = SpriteLib::new();
        lib.insert("ear".into(), RgbaImage::from_pixel(10, 100, Rgba([0, 255, 0, 255])));
        rig.states.push(State::new("s", 10));
        // без изгиба сетка рисует картинку как есть: целиком, без щелей и двойных рёбер
        let mut a = crate::bend::BendAngles::default();
        a.0[0] = 1e-4;
        rig.set_bend(id, 0, 0, a);
        let items = rig.evaluate(Some(&rig.states[0]), 0.0);
        assert!(items[0].deform.is_some());
        let img = render_items(&items, &lib, Affine2::IDENTITY, 120, 120, Vec2::ZERO);
        let total: f32 = img.pixels().map(|p| p[3] as f32 / 255.0).sum();
        assert!((total - 1000.0).abs() < 2.0, "{total}");
        // внутри — сплошная заливка: ни щелей, ни двойных рёбер
        assert!((56..64).all(|x| (11..109).all(|y| img.get_pixel(x, y)[3] == 255)));

        // локоть на 90°: нижняя половина уходит влево по горизонтали
        a.0 = [0.0; 7];
        a.0[1] = std::f32::consts::FRAC_PI_2;
        rig.set_bend(id, 0, 0, a);
        let img = render_items(&rig.evaluate(Some(&rig.states[0]), 0.0), &lib, Affine2::IDENTITY, 120, 120, Vec2::ZERO);
        assert_eq!(img.get_pixel(60, 20)[3], 255); // верх на месте
        assert_eq!(img.get_pixel(60, 80)[3], 0); // низа там больше нет
        assert_eq!(img.get_pixel(25, 60)[3], 255); // он слева
                                                   // ключ один: поза и изгиб на одном кадре, двигаются вместе
        let tr = &rig.states[0].tracks[id];
        assert_eq!(tr.key_frames(), vec![0]);
        assert!(tr.pos.get(0).is_some() && tr.bend.get(0).is_some());
        let json = serde_json::to_string(&rig).unwrap();
        let back: Rig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.parts[id].bend.len(), 3);
    }

    #[test]
    fn pixelate_blocks_follow_canvas_grid() {
        let mut rig = Rig::default();
        let id = rig.add_part("ramp", Some("ramp".into()), Vec2::ZERO, None);
        rig.parts[id].base.pos = Vec2::ZERO;
        // горизонтальный градиент 8×4: каждый столбец своей яркости
        let ramp = RgbaImage::from_fn(8, 4, |x, _| Rgba([(x * 32) as u8, 0, 0, 255]));
        let mut lib = SpriteLib::new();
        lib.insert("ramp".into(), ramp);
        rig.parts[id].effect.pixelate_on = true;
        rig.parts[id].effect.pixelate = 4.0;
        let items = rig.evaluate(None, 0.0);
        assert!((items[0].pixelate - 4.0).abs() < 1e-6);

        let img = render_items(&items, &lib, Affine2::IDENTITY, 8, 4, Vec2::ZERO);
        // внутри блока цвет одинаковый — среднее четырёх столбцов
        assert_eq!(img.get_pixel(0, 0), img.get_pixel(3, 3));
        assert_eq!(img.get_pixel(0, 0)[0], 48);
        assert_eq!(img.get_pixel(4, 0)[0], 176);
        // сетка сдвигается вместе с холстом, а не со спрайтом
        let img = render_items(&items, &lib, Affine2::IDENTITY, 8, 4, Vec2::new(2.0, 0.0));
        assert_eq!(img.get_pixel(1, 0)[0], img.get_pixel(0, 0)[0]);
        assert_ne!(img.get_pixel(1, 0)[0], img.get_pixel(2, 0)[0]);
        assert_eq!(img.get_pixel(2, 0), img.get_pixel(5, 0));

        // выключенная пикселизация не действует, а ключ состояния её включает
        rig.parts[id].effect.pixelate_on = false;
        assert_eq!(rig.evaluate(None, 0.0)[0].pixelate, 0.0);
        rig.states.push(State::new("s", 4));
        let mut e = rig.parts[id].effect;
        e.pixelate = 6.0;
        rig.set_effect(id, Some(0), 0, e);
        assert!((rig.evaluate(rig.states.first(), 0.0)[0].pixelate - 6.0).abs() < 1e-5);
    }

    #[test]
    fn outline_positions() {
        let mut rig = Rig::default();
        let group = rig.add_part("group", None, Vec2::ZERO, None);
        let id = rig.add_part("box", Some("box".into()), Vec2::ZERO, Some(group));
        rig.parts[id].base.pos = Vec2::new(10.0, 10.0);
        let mut lib = SpriteLib::new();
        lib.insert("box".into(), RgbaImage::from_pixel(10, 10, Rgba([255, 255, 255, 255])));
        let line = |pos| Outline { on: true, color: [0, 0, 255], width: 3.0, position: pos, children: true };
        let px = |img: &RgbaImage, x| img.get_pixel(x, 15).0;

        // снаружи: кольцо 3 px вокруг, сам квадрат не тронут
        rig.parts[group].effect.outline = line(OutlinePos::Outside);
        let items = rig.evaluate(None, 0.0);
        assert_eq!(effect_layers(&items)[0].at, 0);
        let img = render_items(&items, &lib, Affine2::IDENTITY, 30, 30, Vec2::ZERO);
        assert_eq!(px(&img, 8), [0, 0, 255, 255]);
        assert_eq!(px(&img, 12), [255, 255, 255, 255]);
        assert_eq!(px(&img, 5)[3], 0);

        // внутри: поверх квадрата у края, снаружи пусто
        rig.parts[group].effect.outline = line(OutlinePos::Inside);
        let items = rig.evaluate(None, 0.0);
        assert_eq!(effect_layers(&items)[0].at, items.len());
        let img = render_items(&items, &lib, Affine2::IDENTITY, 30, 30, Vec2::ZERO);
        assert_eq!(px(&img, 11), [0, 0, 255, 255]);
        assert_eq!(px(&img, 15), [255, 255, 255, 255]);
        assert_eq!(px(&img, 8)[3], 0);

        // по центру: и снаружи, и внутри
        rig.parts[group].effect.outline = line(OutlinePos::Center);
        let img = render_items(&rig.evaluate(None, 0.0), &lib, Affine2::IDENTITY, 30, 30, Vec2::ZERO);
        assert_eq!(px(&img, 9), [0, 0, 255, 255]);
        assert_eq!(px(&img, 10), [0, 0, 255, 255]);
        assert_eq!(px(&img, 15), [255, 255, 255, 255]);

        // экспорт по содержимому захватывает внешний контур
        rig.parts[group].effect.outline = line(OutlinePos::Outside);
        rig.states.push(State::new("s", 1));
        let (min, max) = state_bounds(&rig, Some(0), 1, &lib).unwrap();
        assert!(min.x <= 7.0 && max.x >= 23.0, "{min} {max}");
    }
}
