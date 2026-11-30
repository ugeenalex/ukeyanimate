//! Панель эффектов слоя (как стили слоя в Photoshop): в эталоне занимает место сетки кадров.
//! Слева — список эффектов с галочками, справа — настройки выбранного.

use egui::{Color32, Rect, Sense, Ui};
use glam::Vec2;
use ukey_core::{Effect, PartId};

use crate::document::{Document, FxTab};
use crate::icons;
use crate::textures::TextureCache;
use crate::theme;
use crate::widgets::{self, row};

const LIST_W: f32 = 240.0;
const SETTINGS_W: f32 = 400.0;

fn label(tab: FxTab) -> &'static str {
    match tab {
        FxTab::Alpha => "Прозрачность",
        FxTab::Brightness => "Яркость",
        FxTab::Tint => "Тон",
        FxTab::Gradient => "Градиентная прозрачность",
    }
}

fn enabled(e: &Effect, tab: FxTab) -> bool {
    match tab {
        FxTab::Alpha => e.alpha_on,
        FxTab::Brightness => e.brightness_on,
        FxTab::Tint => e.tint_on,
        FxTab::Gradient => e.gradient.on,
    }
}

fn set_enabled(e: &mut Effect, tab: FxTab, on: bool) {
    match tab {
        FxTab::Alpha => e.alpha_on = on,
        FxTab::Brightness => e.brightness_on = on,
        FxTab::Tint => e.tint_on = on,
        FxTab::Gradient => e.gradient.on = on,
    }
}

/// Делает checkpoint один раз на начало правки виджета.
fn track(doc: &mut Document, r: &egui::Response) {
    if r.drag_started() || r.gained_focus() {
        doc.checkpoint();
    }
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &mut Document, tex: &mut TextureCache) {
    doc.fx_panel_visible = true;
    let id = doc.selected.filter(|id| doc.selection.len() == 1 && doc.project.rig.parts.contains_key(*id));
    let Some(id) = id else {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Выберите слой или папку, чтобы настроить эффекты", theme::body(), theme::TEXT_WEAK);
        return;
    };

    let inner = rect.shrink2(egui::vec2(10.0, 8.0));
    let list_rect = Rect::from_min_size(inner.min, egui::vec2(LIST_W, inner.height()));
    let settings_rect = Rect::from_min_size(egui::pos2(list_rect.right() + 12.0, inner.top()), egui::vec2(SETTINGS_W.min(inner.right() - list_rect.right() - 12.0).max(120.0), inner.height()));

    // список эффектов
    ui.painter().rect_filled(list_rect, 6.0, theme::PANEL);
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(list_rect.shrink(6.0)));
    list.label(egui::RichText::new(format!("Эффекты: {}", doc.project.rig.parts[id].name)).font(theme::title()));
    list.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("fx-list").auto_shrink([false, false]).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for tab in [FxTab::Alpha, FxTab::Brightness, FxTab::Tint, FxTab::Gradient] {
            let mut e = doc.project.rig.parts[id].effect;
            let on = enabled(&e, tab);
            let selected = doc.fx_tab == tab;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
            let bg = if selected { theme::SELECTION } else if resp.hovered() { Color32::from_rgb(42, 43, 48) } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(r, 4.0, bg);
            // галочка — отдельный виджет поверх строки
            let mut cb = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + egui::vec2(6.0, 0.0), egui::vec2(24.0, r.height()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let mut checked = on;
            if cb.checkbox(&mut checked, "").changed() {
                doc.checkpoint();
                // первое включение градиента — сразу разумные точки по размеру спрайта
                let fresh = ukey_core::GradientMask { on: false, ..e.gradient } == ukey_core::GradientMask::default();
                set_enabled(&mut e, tab, checked);
                if tab == FxTab::Gradient && checked && fresh {
                    e.gradient = preset(doc, tex, ui.ctx(), id, Vec2::Y);
                }
                doc.project.rig.parts[id].effect = e;
                doc.dirty = true;
                doc.edits += 1;
                doc.fx_tab = tab;
            }
            let color = if on { theme::TEXT } else { theme::TEXT_WEAK };
            ui.painter().text(r.left_center() + egui::vec2(34.0, 0.0), egui::Align2::LEFT_CENTER, label(tab), theme::body(), color);
            if resp.clicked() {
                doc.fx_tab = tab;
            }
        }
    });

    // настройки выбранного
    ui.painter().rect_filled(settings_rect, 6.0, theme::PANEL);
    let mut set = ui.new_child(egui::UiBuilder::new().max_rect(settings_rect.shrink(8.0)));
    egui::ScrollArea::vertical().id_salt("fx-settings").auto_shrink([false, false]).show(&mut set, |ui| {
        settings(ui, doc, tex, id);
    });
}

fn settings(ui: &mut Ui, doc: &mut Document, tex: &mut TextureCache, id: PartId) {
    widgets::fit_fields(ui);
    let tab = doc.fx_tab;
    let mut e = doc.project.rig.parts[id].effect;
    ui.label(egui::RichText::new(label(tab)).font(theme::title()));
    if !enabled(&e, tab) {
        ui.label(egui::RichText::new("Эффект выключен — включите галочкой слева").color(theme::TEXT_WEAK));
    }
    ui.add_space(4.0);
    let mut changed = false;
    let slider_w = (ui.available_width() - theme::LABEL_W - 100.0).max(60.0);
    let mut pct = |ui: &mut Ui, name: &str, v: &mut f32, lo: f32, hi: f32, doc: &mut Document| {
        row(ui, name, |ui| {
            let mut p = *v * 100.0;
            ui.spacing_mut().slider_width = slider_w;
            let r = ui.add(egui::Slider::new(&mut p, lo..=hi).suffix(" %").fixed_decimals(0));
            track(doc, &r);
            if r.changed() {
                *v = p / 100.0;
                changed = true;
            }
        });
    };
    match tab {
        FxTab::Alpha => pct(ui, "Непрозрачность", &mut e.alpha, 0.0, 100.0, doc),
        FxTab::Brightness => pct(ui, "Яркость", &mut e.brightness, -100.0, 100.0, doc),
        FxTab::Tint => {
            pct(ui, "Сила", &mut e.tint_amount, 0.0, 100.0, doc);
            row(ui, "Цвет", |ui| {
                let r = ui.color_edit_button_srgb(&mut e.tint);
                if r.clicked() {
                    doc.checkpoint();
                }
                changed |= r.changed();
            });
        }
        FxTab::Gradient => {
            ui.label(egui::RichText::new("Непрозрачно у начала, прозрачно у конца. Тяните маркеры во вьюпорте.").color(theme::TEXT_WEAK));
            row(ui, "Направление", |ui| {
                let dirs = [
                    (Vec2::Y, icons::ARROW_DOWN, "Сверху вниз"),
                    (-Vec2::Y, icons::ARROW_UP, "Снизу вверх"),
                    (Vec2::X, icons::ARROW_RIGHT, "Слева направо"),
                    (-Vec2::X, icons::ARROW_LEFT, "Справа налево"),
                ];
                for (dir, src, hint) in dirs {
                    if icons::button(ui, src, hint).clicked() {
                        doc.checkpoint();
                        let (on, ac) = (e.gradient.on, e.gradient.affect_children);
                        e.gradient = preset(doc, tex, ui.ctx(), id, dir);
                        e.gradient.on = on;
                        e.gradient.affect_children = ac;
                        changed = true;
                    }
                }
            });
            let has_sprite = doc.project.rig.parts[id].sprite.is_some();
            row(ui, "Дочерние", |ui| {
                let mut v = e.gradient.affect_children || !has_sprite;
                let r = ui.add_enabled(has_sprite, egui::Checkbox::new(&mut v, "тоже затухают"))
                    .on_hover_text("У папки маска всегда действует на всё содержимое");
                if r.changed() {
                    doc.checkpoint();
                    e.gradient.affect_children = v;
                    changed = true;
                }
            });
            for (name, p) in [("Начало", 0), ("Конец", 1)] {
                let v = if p == 0 { &mut e.gradient.from } else { &mut e.gradient.to };
                row(ui, name, |ui| {
                    for (c, pre) in [(&mut v.x, "X"), (&mut v.y, "Y")] {
                        let r = widgets::num(ui, c, pre, "", 0.5, 1);
                        track(doc, &r);
                        changed |= r.changed();
                    }
                });
            }
        }
    }
    if changed {
        doc.project.rig.parts[id].effect = e;
        doc.dirty = true;
        doc.edits += 1;
    }
}

/// Градиент по направлению: затухание во второй половине спрайта (или 100 px от точки вращения у группы).
fn preset(doc: &Document, tex: &mut TextureCache, ctx: &egui::Context, id: PartId, dir: Vec2) -> ukey_core::GradientMask {
    let rig = &doc.project.rig;
    let size = rig.parts[id].sprite.as_deref().and_then(|k| tex.size(ctx, doc.dir(), k));
    let (center, half) = match size {
        Some(s) => (s * 0.5, s * 0.5),
        None => (rig.parts[id].pivot, Vec2::splat(100.0)),
    };
    let extent = (half * dir.abs()).length();
    ukey_core::GradientMask { on: true, from: center, to: center + dir * extent, affect_children: false }
}
