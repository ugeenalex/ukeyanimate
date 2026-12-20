//! Панель эффектов слоя (как стили слоя в Photoshop): в эталоне занимает место сетки кадров.
//! Слева — список эффектов с переключателями, справа — настройки выбранного.

use egui::{Color32, Rect, Sense, Ui};
use glam::Vec2;
use ukey_core::{Effect, OutlinePos, PartId};

use crate::document::{Document, FxTab};
use crate::i18n::{tf, tr};
use crate::icons;
use crate::textures::TextureCache;
use crate::theme;
use crate::widgets::{self, row};

const LIST_W: f32 = 240.0;
const SETTINGS_W: f32 = 400.0;

fn label(tab: FxTab) -> &'static str {
    match tab {
        FxTab::Alpha => tr("Прозрачность"),
        FxTab::Brightness => tr("Яркость"),
        FxTab::Tint => tr("Тон"),
        FxTab::Blur => tr("Размытие"),
        FxTab::Pixelate => tr("Пикселизация"),
        FxTab::Gradient => tr("Градиентная прозрачность"),
        FxTab::Shadow => tr("Тень"),
        FxTab::Outline => tr("Контур"),
    }
}

/// Пояснение к эффекту — в подсказке «?» рядом с названием.
fn hint(tab: FxTab) -> Option<&'static str> {
    match tab {
        FxTab::Blur => Some(tr("Действует и на вложенные слои; анимируется ключами в состояниях")),
        FxTab::Pixelate => Some(tr("Сетка — от угла холста, общая для всех слоёв; анимируется ключами в состояниях")),
        FxTab::Gradient => Some(tr("Непрозрачно у начала, прозрачно у конца. Тяните маркеры во вьюпорте.")),
        FxTab::Shadow => Some(tr("Тень слоя вместе с содержимым")),
        FxTab::Outline => Some(tr("Обводка по силуэту слоя вместе с содержимым")),
        _ => None,
    }
}

fn enabled(e: &Effect, tab: FxTab) -> bool {
    match tab {
        FxTab::Alpha => e.alpha_on,
        FxTab::Brightness => e.brightness_on,
        FxTab::Tint => e.tint_on,
        FxTab::Blur => e.blur_on,
        FxTab::Pixelate => e.pixelate_on,
        FxTab::Gradient => e.gradient.on,
        FxTab::Shadow => e.shadow.on,
        FxTab::Outline => e.outline.on,
    }
}

fn set_enabled(e: &mut Effect, tab: FxTab, on: bool) {
    match tab {
        FxTab::Alpha => e.alpha_on = on,
        FxTab::Brightness => e.brightness_on = on,
        FxTab::Tint => e.tint_on = on,
        FxTab::Blur => e.blur_on = on,
        FxTab::Pixelate => e.pixelate_on = on,
        FxTab::Gradient => e.gradient.on = on,
        FxTab::Shadow => e.shadow.on = on,
        FxTab::Outline => e.outline.on = on,
    }
}

pub fn ui(ui: &mut Ui, rect: Rect, doc: &mut Document, tex: &mut TextureCache) {
    doc.fx_panel_visible = true;
    let id = doc.selected.filter(|id| doc.selection.len() == 1 && doc.project.rig.parts.contains_key(*id));
    let Some(id) = id else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            tr("Выберите слой или папку, чтобы настроить эффекты"),
            theme::body(),
            theme::p().text_weak,
        );
        return;
    };

    let inner = rect.shrink2(egui::vec2(10.0, 8.0));
    let list_rect = Rect::from_min_size(inner.min, egui::vec2(LIST_W, inner.height()));
    let settings_rect = Rect::from_min_size(
        egui::pos2(list_rect.right() + 12.0, inner.top()),
        egui::vec2(SETTINGS_W.min(inner.right() - list_rect.right() - 12.0).max(120.0), inner.height()),
    );

    // список эффектов
    ui.painter().rect_filled(list_rect, 6.0, theme::p().panel);
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(list_rect.shrink(6.0)));
    list.label(egui::RichText::new(tf("Эффекты: {}", &[&(doc.project.rig.parts[id].name)])).font(theme::title()));
    list.add_space(4.0);
    egui::ScrollArea::vertical().id_salt("fx-list").auto_shrink([false, false]).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for tab in [FxTab::Alpha, FxTab::Brightness, FxTab::Tint, FxTab::Blur, FxTab::Pixelate, FxTab::Gradient, FxTab::Shadow, FxTab::Outline] {
            let mut e = doc.project.rig.parts[id].effect;
            let on = enabled(&e, tab);
            let selected = doc.fx_tab == tab;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
            let bg = if selected {
                theme::p().selection
            } else if resp.hovered() {
                theme::p().row_hover
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(r, f32::from(theme::RADIUS), bg);
            // переключатель — отдельный виджет поверх строки
            let mut cb = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(r.min + egui::vec2(6.0, 0.0), egui::vec2(36.0, r.height())))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let mut checked = on;
            if widgets::switch(&mut cb, &mut checked).changed() {
                doc.checkpoint();
                // первое включение градиента — сразу разумные точки по размеру спрайта
                let fresh = ukey_core::GradientMask { on: false, ..e.gradient } == ukey_core::GradientMask::default();
                set_enabled(&mut e, tab, checked);
                if tab == FxTab::Gradient && checked && fresh {
                    e.gradient = preset(doc, tex, ui.ctx(), id, Vec2::Y);
                }
                doc.project.rig.parts[id].effect = e;
                doc.touch();
                doc.fx_tab = tab;
            }
            let color = if on { theme::p().text } else { theme::p().text_weak };
            ui.painter().text(r.left_center() + egui::vec2(46.0, 0.0), egui::Align2::LEFT_CENTER, label(tab), theme::body(), color);
            if resp.clicked() {
                doc.fx_tab = tab;
            }
        }
    });

    // настройки выбранного
    ui.painter().rect_filled(settings_rect, f32::from(theme::CARD_RADIUS), theme::p().card);
    let mut set = ui.new_child(egui::UiBuilder::new().max_rect(settings_rect.shrink(8.0)));
    egui::ScrollArea::vertical().id_salt("fx-settings").auto_shrink([false, false]).show(&mut set, |ui| {
        settings(ui, doc, tex, id);
    });
}

fn settings(ui: &mut Ui, doc: &mut Document, tex: &mut TextureCache, id: PartId) {
    widgets::fit_fields(ui);
    let tab = doc.fx_tab;
    let mut e = doc.project.rig.parts[id].effect;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label(tab)).font(theme::title()));
        if let Some(h) = hint(tab) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| widgets::help(ui, h));
        }
    });
    if !enabled(&e, tab) {
        ui.label(egui::RichText::new(tr("Эффект выключен — включите переключателем слева")).color(theme::p().text_weak));
    }
    ui.add_space(4.0);
    let mut changed = false;
    // ползунки и поля — по той же сетке, что в «Свойствах»
    widgets::fit_fields(ui);
    let mut pct = |ui: &mut Ui, name: &str, v: &mut f32, lo: f32, hi: f32, doc: &mut Document| {
        let r = row(ui, name, |ui| widgets::percent_slider(ui, v, lo..=hi));
        doc.track(&r);
        changed |= r.changed();
    };
    match tab {
        FxTab::Alpha => pct(ui, tr("Непрозрачность"), &mut e.alpha, 0.0, 100.0, doc),
        FxTab::Brightness => pct(ui, tr("Яркость"), &mut e.brightness, -100.0, 100.0, doc),
        FxTab::Tint => {
            pct(ui, tr("Сила"), &mut e.tint_amount, 0.0, 100.0, doc);
            row(ui, tr("Цвет"), |ui| {
                let r = ui.color_edit_button_srgb(&mut e.tint);
                if r.clicked() {
                    doc.checkpoint();
                }
                changed |= r.changed();
            });
        }
        FxTab::Blur => {
            let r = row(ui, tr("Радиус"), |ui| widgets::px_slider(ui, &mut e.blur, 50.0, 1));
            doc.track(&r);
            changed |= r.changed();
        }
        FxTab::Pixelate => {
            let r = row(ui, tr("Размер пикселя"), |ui| widgets::px_slider(ui, &mut e.pixelate, 64.0, 0));
            doc.track(&r);
            if r.changed() {
                e.pixelate = e.pixelate.max(1.0);
                changed = true;
            }
        }
        FxTab::Gradient => {
            row(ui, tr("Направление"), |ui| {
                let dirs = [
                    (Vec2::Y, icons::ARROW_DOWN, tr("Сверху вниз")),
                    (-Vec2::Y, icons::ARROW_UP, tr("Снизу вверх")),
                    (Vec2::X, icons::ARROW_RIGHT, tr("Слева направо")),
                    (-Vec2::X, icons::ARROW_LEFT, tr("Справа налево")),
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
            row(ui, tr("Дочерние"), |ui| {
                let mut v = e.gradient.affect_children || !has_sprite;
                let r = ui
                    .add_enabled(has_sprite, widgets::Switch::new(&mut v, tr("тоже затухают")))
                    .on_hover_text(tr("У папки маска всегда действует на всё содержимое"));
                if r.changed() {
                    doc.checkpoint();
                    e.gradient.affect_children = v;
                    changed = true;
                }
            });
            for (name, p) in [(tr("Начало"), 0), (tr("Конец"), 1)] {
                let v = if p == 0 { &mut e.gradient.from } else { &mut e.gradient.to };
                row(ui, name, |ui| {
                    for (c, pre) in [(&mut v.x, "X"), (&mut v.y, "Y")] {
                        let r = widgets::num(ui, c, pre, "", 0.5, 1);
                        doc.track(&r);
                        changed |= r.changed();
                    }
                });
            }
        }
        FxTab::Shadow => {
            pct(ui, tr("Непрозрачность"), &mut e.shadow.opacity, 0.0, 100.0, doc);
            row(ui, tr("Цвет"), |ui| {
                let r = ui.color_edit_button_srgb(&mut e.shadow.color);
                if r.clicked() {
                    doc.checkpoint();
                }
                changed |= r.changed();
            });
            row(ui, tr("Направление"), |ui| {
                let r = angle_dial(ui, &mut e.shadow.angle);
                doc.track(&r);
                changed |= r.changed();
                let mut deg = e.shadow.angle.to_degrees().rem_euclid(360.0);
                // круг и дорожка — в первой колонке, поле — во второй
                let lead = r.rect.width() + ui.spacing().item_spacing.x;
                let slider = uare_ui::number::Slider::new(&mut deg, 0.0..=360.0).unit("°").fixed_decimals(0).lead(lead);
                let r = ui.add(slider);
                doc.track(&r);
                if r.changed() {
                    e.shadow.angle = deg.to_radians();
                    changed = true;
                }
            });
            let has_sprite = doc.project.rig.parts[id].sprite.is_some();
            row(ui, tr("Дочерние"), |ui| {
                let mut v = e.shadow.children || !has_sprite;
                let r = ui
                    .add_enabled(has_sprite, widgets::Switch::new(&mut v, tr("тоже отбрасывают")))
                    .on_hover_text(tr("Выключите, чтобы тень была только от самого слоя. У папки тень всегда от содержимого"));
                if r.changed() {
                    doc.checkpoint();
                    e.shadow.children = v;
                    changed = true;
                }
            });
            row(ui, tr("Обрезка"), |ui| {
                let r = ui
                    .add(widgets::Switch::new(&mut e.shadow.clip, tr("по слоям ниже")))
                    .on_hover_text(tr("Тень видна только поверх того, что нарисовано под ней (ниже по Z), за краем — пропадает"));
                if r.changed() {
                    doc.checkpoint();
                    changed = true;
                }
            });
            for (name, v, hi) in [(tr("Расстояние"), &mut e.shadow.distance, 100.0), (tr("Размытие"), &mut e.shadow.blur, 50.0)] {
                let r = row(ui, name, |ui| widgets::px_slider(ui, v, hi, 0));
                doc.track(&r);
                changed |= r.changed();
            }
        }
        FxTab::Outline => {
            row(ui, tr("Цвет"), |ui| {
                let r = ui.color_edit_button_srgb(&mut e.outline.color);
                if r.clicked() {
                    doc.checkpoint();
                }
                changed |= r.changed();
            });
            let r = row(ui, tr("Толщина"), |ui| widgets::px_slider(ui, &mut e.outline.width, 30.0, 1));
            doc.track(&r);
            changed |= r.changed();
            row(ui, tr("Положение"), |ui| {
                let opts = [(OutlinePos::Outside, tr("Снаружи")), (OutlinePos::Center, tr("Посередине")), (OutlinePos::Inside, tr("Внутри"))];
                if uare_ui::controls::segmented_grid(ui, &mut e.outline.position, &opts).changed() {
                    doc.checkpoint();
                    changed = true;
                }
            });
            let has_sprite = doc.project.rig.parts[id].sprite.is_some();
            row(ui, tr("Дочерние"), |ui| {
                let mut v = e.outline.children || !has_sprite;
                let r = ui
                    .add_enabled(has_sprite, widgets::Switch::new(&mut v, tr("входят в силуэт")))
                    .on_hover_text(tr("Выключите, чтобы обвести только сам слой. У папки контур всегда по содержимому"));
                if r.changed() {
                    doc.checkpoint();
                    e.outline.children = v;
                    changed = true;
                }
            });
        }
    }
    if changed {
        doc.project.rig.parts[id].effect = e;
        doc.touch();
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

/// Круглый регулятор направления: тянуть или щёлкнуть в сторону, куда падает тень.
fn angle_dial(ui: &mut Ui, angle: &mut f32) -> egui::Response {
    let size = 26.0;
    let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click_and_drag());
    let c = rect.center();
    if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let d = p - c;
        if d.length() > 2.0 {
            let a = d.y.atan2(d.x);
            // с Shift — шагом 15°
            let a = if ui.input(|i| i.modifiers.shift) {
                let step = 15f32.to_radians();
                (a / step).round() * step
            } else {
                a
            };
            if (a - *angle).abs() > 1e-5 {
                *angle = a;
                resp.mark_changed();
            }
        }
    }
    let r = size * 0.5 - 1.0;
    let p = ui.painter();
    p.circle(c, r, theme::p().field, egui::Stroke::new(1.0, theme::p().button_stroke));
    let tip = c + egui::vec2(angle.cos(), angle.sin()) * (r - 3.0);
    p.line_segment([c, tip], egui::Stroke::new(2.0, theme::p().text));
    p.circle_filled(tip, 2.5, theme::p().text);
    resp.on_hover_text(tr("Куда падает тень (Shift — шаг 15°)"))
}
