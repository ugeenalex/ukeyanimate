//! Выравнивание и распределение выделенных частей (как панель Align в Animate).

use glam::Vec2;
use ukey_core::PartId;

use crate::document::Document;
use crate::i18n::tr;
use crate::textures::TextureCache;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    HCenter,
    Right,
    Top,
    VCenter,
    Bottom,
    DistributeH,
    DistributeV,
}

/// Относительно чего выравнивать.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AlignTo {
    /// Холст проекта.
    #[default]
    Canvas,
    /// Основная (последняя выбранная) часть — остальные подстраиваются под неё.
    Primary,
    /// Общие границы выделения.
    Selection,
}

impl AlignTo {
    pub const ALL: [AlignTo; 3] = [AlignTo::Canvas, AlignTo::Selection, AlignTo::Primary];

    pub fn label(self) -> &'static str {
        match self {
            AlignTo::Canvas => tr("Холст"),
            AlignTo::Primary => tr("Последняя выбранная"),
            AlignTo::Selection => tr("Выделение"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: Vec2,
    max: Vec2,
}

impl Bounds {
    fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    fn union(self, o: Bounds) -> Bounds {
        Bounds { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
}

/// Мировые границы части вместе с потомками на текущем кадре.
fn bounds(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, id: PartId) -> Option<Bounds> {
    let rig = &doc.project.rig;
    let items = rig.evaluate(doc.current_state(), doc.frame as f32);
    let mut out: Option<Bounds> = None;
    for it in items.iter().filter(|it| rig.is_ancestor(id, it.part)) {
        let Some(size) = tex.size(ctx, doc.dir(), it.sprite) else { continue };
        for c in [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)] {
            let p = it.world.transform_point2(c);
            let b = Bounds { min: p, max: p };
            out = Some(out.map_or(b, |o| o.union(b)));
        }
    }
    // группа без спрайтов — точка вращения
    out.or_else(|| {
        let p = rig.world(id, doc.current_state(), doc.frame as f32).transform_point2(rig.parts[id].pivot);
        Some(Bounds { min: p, max: p })
    })
}

/// Можно ли выполнить выравнивание при текущем выделении.
pub fn available(doc: &Document, to: AlignTo, op: Align) -> bool {
    let n = doc.selected_roots().len();
    match op {
        Align::DistributeH | Align::DistributeV => n >= 3 || (n >= 2 && to == AlignTo::Canvas),
        _ => match to {
            AlignTo::Canvas => n >= 1,
            AlignTo::Primary | AlignTo::Selection => n >= 2,
        },
    }
}

pub fn apply(doc: &mut Document, tex: &mut TextureCache, ctx: &egui::Context, op: Align, to: AlignTo) {
    let roots = doc.selected_roots();
    let primary = doc.selected;
    let mut items: Vec<(PartId, Bounds)> = roots.iter().filter_map(|id| bounds(doc, tex, ctx, *id).map(|b| (*id, b))).collect();
    if items.is_empty() {
        return;
    }

    let c = doc.project.canvas;
    let canvas = Bounds { min: c.world_min(), max: c.world_min() + c.size() };
    let target = match to {
        AlignTo::Canvas => canvas,
        AlignTo::Primary => match primary.and_then(|p| items.iter().find(|(id, _)| *id == p)) {
            Some((_, b)) => *b,
            None => return,
        },
        AlignTo::Selection => items.iter().skip(1).fold(items[0].1, |a, (_, b)| a.union(*b)),
    };

    let mut deltas: Vec<(PartId, Vec2)> = Vec::new();
    match op {
        Align::DistributeH | Align::DistributeV => {
            let horiz = op == Align::DistributeH;
            let key = |b: &Bounds| if horiz { b.center().x } else { b.center().y };
            items.sort_by(|a, b| key(&a.1).total_cmp(&key(&b.1)));
            // равные промежутки между центрами: от крайних частей или по ширине холста
            let (start, end) = if to == AlignTo::Canvas {
                if horiz {
                    (canvas.min.x, canvas.max.x)
                } else {
                    (canvas.min.y, canvas.max.y)
                }
            } else {
                (key(&items[0].1), key(&items[items.len() - 1].1))
            };
            let n = items.len();
            let (start, step) = if to == AlignTo::Canvas {
                let step = (end - start) / n as f32;
                (start + step * 0.5, step)
            } else {
                (start, (end - start) / (n - 1).max(1) as f32)
            };
            for (i, (id, b)) in items.iter().enumerate() {
                let d = start + step * i as f32 - key(b);
                deltas.push((*id, if horiz { Vec2::new(d, 0.0) } else { Vec2::new(0.0, d) }));
            }
        }
        _ => {
            for (id, b) in &items {
                if to == AlignTo::Primary && Some(*id) == primary {
                    continue;
                }
                let d = match op {
                    Align::Left => Vec2::new(target.min.x - b.min.x, 0.0),
                    Align::HCenter => Vec2::new(target.center().x - b.center().x, 0.0),
                    Align::Right => Vec2::new(target.max.x - b.max.x, 0.0),
                    Align::Top => Vec2::new(0.0, target.min.y - b.min.y),
                    Align::VCenter => Vec2::new(0.0, target.center().y - b.center().y),
                    Align::Bottom => Vec2::new(0.0, target.max.y - b.max.y),
                    _ => Vec2::ZERO,
                };
                deltas.push((*id, d));
            }
        }
    }

    if deltas.iter().all(|(_, d)| d.length_squared() < 1e-6) {
        return;
    }
    doc.checkpoint();
    for (id, d) in deltas {
        let rig = &doc.project.rig;
        let parent_inv = rig.parent_world(id, doc.current_state(), doc.frame as f32).inverse();
        let mut t = doc.local_of(id);
        t.pos += parent_inv.transform_vector2(d);
        doc.write_local(id, t);
    }
}
