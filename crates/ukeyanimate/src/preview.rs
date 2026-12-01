//! Окно предпросмотра: текущий кадр, отрисованный тем же CPU-рендером, что и экспорт.
//! Здесь видно итоговый результат, включая эффекты, которые во вьюпорте показаны условно.

use glam::{Affine2, Vec2};
use ukey_core::export::{render_items, state_bounds};

use crate::document::Document;
use crate::i18n::{tf, tr};
use crate::textures::{used_sprites, TextureCache};
use crate::theme;

/// По чему понимаем, что кадр надо перерисовать: номер правки, состояние, кадр, режим и размер холста.
type FrameKey = (u64, Option<usize>, u32, bool, [u32; 4]);

#[derive(Default)]
pub struct Preview {
    pub open: bool,
    tex: Option<egui::TextureHandle>,
    key: Option<FrameKey>,
    size: [u32; 2],
    checker: bool,
}

impl Preview {
    pub fn ui(&mut self, ctx: &egui::Context, doc: &Document, tex: &mut TextureCache) {
        if !self.open {
            // окно закрыто — не держим картинки в памяти
            self.tex = None;
            self.key = None;
            return;
        }
        self.refresh(ctx, doc, tex);

        let mut open = self.open;
        let screen = ctx.content_rect();
        egui::Window::new(tr("Предпросмотр"))
            .default_pos(egui::pos2(screen.right() - 720.0, screen.top() + 70.0))
            .open(&mut open)
            .default_size([360.0, 420.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tf("{}×{} · кадр {}", &[&(self.size[0]), &(self.size[1]), &(doc.frame + 1)])).color(theme::p().text_weak));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut self.checker, tr("шахматка"));
                    });
                });
                let avail = ui.available_size();
                let Some(tex) = &self.tex else {
                    ui.label(tr("Нет видимых спрайтов"));
                    return;
                };
                let s = egui::vec2(self.size[0] as f32, self.size[1] as f32);
                let k = (avail.x / s.x).min(avail.y / s.y).max(0.05);
                let (rect, _) = ui.allocate_exact_size(s * k, egui::Sense::hover());
                if self.checker {
                    checkerboard(ui.painter(), rect);
                } else {
                    ui.painter().rect_filled(rect, 0.0, theme::p().field);
                }
                ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            });
        self.open = open;
    }

    /// Перерисовать при следующем показе (например, сменился документ).
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    fn refresh(&mut self, ctx: &egui::Context, doc: &Document, tex: &mut TextureCache) {
        let c = doc.project.canvas;
        // `edits` растёт и при перетаскивании, `revision` — только на шагах истории
        let key = (doc.edits, doc.state, doc.frame, doc.project.export_canvas, [c.width, c.height, c.origin.x.to_bits(), c.origin.y.to_bits()]);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let lib = tex.cpu_lib(doc.dir(), used_sprites(&doc.project.rig));

        let rig = &doc.project.rig;
        let state = doc.current_state();
        let (w, h, view) = if doc.project.export_canvas {
            (c.width, c.height, Affine2::from_translation(-c.world_min()))
        } else {
            let frames = state.map_or(1, |s| s.length);
            if let Some((min, max)) = state_bounds(rig, doc.state, frames, lib) {
                let pad = Vec2::splat(2.0);
                let size = max - min + pad * 2.0;
                (size.x as u32, size.y as u32, Affine2::from_translation(pad - min))
            } else {
                self.tex = None;
                return;
            }
        };
        // огромный холст в окне не нужен: ограничиваем, чтобы не тормозить воспроизведение
        let limit = 1024.0;
        let k = (limit / w.max(h) as f32).min(1.0);
        let (rw, rh) = (((w as f32) * k).max(1.0) as u32, ((h as f32) * k).max(1.0) as u32);
        let view = Affine2::from_scale(Vec2::splat(k)) * view;

        let items = rig.evaluate(state, doc.frame as f32);
        let img = render_items(&items, lib, view, rw, rh, c.world_min());
        let color = egui::ColorImage::from_rgba_unmultiplied([rw as usize, rh as usize], img.as_raw());
        match &mut self.tex {
            Some(t) => t.set(color, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("preview", color, egui::TextureOptions::LINEAR)),
        }
        self.size = [w, h];
    }
}

fn checkerboard(painter: &egui::Painter, rect: egui::Rect) {
    let cell = 10.0;
    painter.rect_filled(rect, 0.0, egui::Color32::from_gray(200));
    let (cols, rows) = ((rect.width() / cell).ceil() as i32, (rect.height() / cell).ceil() as i32);
    for y in 0..rows {
        for x in 0..cols {
            if (x + y) % 2 == 0 {
                let r = egui::Rect::from_min_size(rect.min + egui::vec2(x as f32 * cell, y as f32 * cell), egui::vec2(cell, cell)).intersect(rect);
                painter.rect_filled(r, 0.0, egui::Color32::from_gray(160));
            }
        }
    }
}
