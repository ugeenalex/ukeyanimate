//! Окно предпросмотра: текущий кадр, отрисованный тем же CPU-рендером, что и экспорт.
//! Здесь видно итоговый результат, включая эффекты, которые во вьюпорте показаны условно.
//! Показ — 1:1 (пиксель холста = пиксель экрана), весь холст, под ним — фон проекта
//! (выключен — шахматка, та же, что у холста). Больше экрана — с прокруткой.

use glam::Affine2;
use ukey_core::export::render_items;

use crate::document::Document;
use crate::i18n::tr;
use crate::textures::{used_sprites, TextureCache};

/// По чему понимаем, что кадр надо перерисовать: номер правки, состояние, кадр и холст.
type FrameKey = (u64, Option<usize>, u32, [u32; 4]);

#[derive(Default)]
pub struct Preview {
    pub open: bool,
    tex: Option<egui::TextureHandle>,
    key: Option<FrameKey>,
    size: [u32; 2],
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
        // 1:1 — пиксель холста равен пикселю экрана
        let ppp = ctx.pixels_per_point();
        let s = egui::vec2(self.size[0] as f32, self.size[1] as f32) / ppp;
        let max = (screen.size() - egui::vec2(80.0, 160.0)).max(egui::vec2(120.0, 120.0));
        egui::Window::new(tr("Предпросмотр"))
            .default_pos(egui::pos2(screen.right() - 720.0, screen.top() + 70.0))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let Some(tex) = &self.tex else {
                    ui.label(tr("Нет видимых спрайтов"));
                    return;
                };
                // окно не уже своего заголовка: картинка поуже — по центру, без зазора справа
                let shown_w = s.x.min(max.x);
                let pad = ((ui.available_width() - shown_w) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    let shown = egui::ScrollArea::both()
                        .max_width(max.x)
                        .max_height(max.y)
                        .min_scrolled_width(s.x.min(max.x))
                        .min_scrolled_height(s.y.min(max.y))
                        .show(ui, |ui| {
                            let (rect, _) = ui.allocate_exact_size(s, egui::Sense::hover());
                            crate::panels::viewport::paint_canvas_fill(ui.painter(), doc, rect);
                            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                            ui.painter().image(tex.id(), rect, uv, egui::Color32::WHITE);
                            rect
                        });
                    // рамка холста: подложка почти сливается с фоном окна
                    let p = crate::theme::p();
                    let frame = if doc.project.export_canvas { p.canvas_stroke } else { p.canvas_stroke_off };
                    ui.painter().rect_stroke(shown.inner.intersect(shown.inner_rect), 0.0, egui::Stroke::new(1.0, frame), egui::StrokeKind::Outside);
                });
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
        let key = (doc.edits, doc.state, doc.frame, [c.width, c.height, c.origin.x.to_bits(), c.origin.y.to_bits()]);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let lib = tex.cpu_lib(doc.dir(), used_sprites(&doc.project.rig));

        let rig = &doc.project.rig;
        let state = doc.current_state();
        // весь холст в настоящем размере: предпросмотр 1:1, без обрезки по рисунку
        let (rw, rh) = (c.width.max(1), c.height.max(1));
        let view = Affine2::from_translation(-c.world_min());
        let items = rig.evaluate(state, doc.frame as f32);
        let img = render_items(&items, lib, view, rw, rh, c.world_min());
        let color = egui::ColorImage::from_rgba_unmultiplied([rw as usize, rh as usize], img.as_raw());
        match &mut self.tex {
            Some(t) => t.set(color, egui::TextureOptions::NEAREST),
            None => self.tex = Some(ctx.load_texture("preview", color, egui::TextureOptions::NEAREST)),
        }
        self.size = [rw, rh];
    }
}
