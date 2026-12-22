use glam::Vec2;
use ukey_core::{Easing, PartId};

use super::guides::ViewSettings;
use crate::align::{self, Align, AlignTo};
use crate::document::Document;
use crate::i18n::{tf, tr};
use crate::icons;
use crate::textures::TextureCache;
use crate::theme;
use crate::widgets::{self, num, row};

pub enum InspectorAction {
    ReplaceSprite(PartId),
}

/// UI-состояние инспектора, живущее между кадрами.
pub struct InspectorState {
    /// Пропорциональный масштаб (замок у полей Scale).
    pub scale_lock: bool,
    /// Относительно чего выравнивать.
    pub align_to: AlignTo,
}

impl Default for InspectorState {
    fn default() -> Self {
        Self { scale_lock: true, align_to: AlignTo::Canvas }
    }
}

pub fn ui(ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, st: &mut InspectorState) -> Option<InspectorAction> {
    let mut action = None;
    let ctx = ui.ctx().clone();
    widgets::fit_fields(ui);

    // показываем свойства одного объекта: части, если выбрана одна; иначе — состояния
    let n = doc.selection.len();
    let part = doc.selected.filter(|id| n == 1 && doc.project.rig.parts.contains_key(*id));
    if n > 1 {
        widgets::card(
            ui,
            "sec-multi",
            &tf("Выделено частей: {}", &[&n]),
            |ui| {
                widgets::help(ui, tr("Общих свойств пока нет. Двигайте, вращайте и масштабируйте выделение во вьюпорте."));
            },
            |_| {},
        );
    } else if let Some(id) = part {
        // «Трансформация» — только положение, размер, масштаб, поворот и центр вращения (как в
        // UDrawThis); имя, спрайт, видимость, порядок и easing — в карточке части
        widgets::card(ui, "sec-transform", tr("Трансформация"), |_| {}, |ui| transform_rows(ui, doc, tex, &ctx, id, st));
        // пояснения — только в «?», не строками в карточке
        let mut part_help = String::new();
        if doc.state.is_none() && doc.project.rig.parts[id].sprite.is_some() {
            part_help.push_str(tr("Маска обрезает вложенные слои по своей форме."));
        }
        if doc.state.is_none() {
            part_help.push_str(if part_help.is_empty() { "" } else { "\n" });
            part_help.push_str(tr("Эффекты слоя — в панели под вьюпортом, на месте кадров"));
        }
        let title = doc.project.rig.parts[id].name.clone();
        widgets::card(
            ui,
            "sec-part",
            &title,
            |ui| {
                if !part_help.is_empty() {
                    widgets::help(ui, &part_help);
                }
            },
            |ui| {
                let mut name = doc.project.rig.parts[id].name.clone();
                let r = row(ui, tr("Имя"), |ui| widgets::text(ui, &mut name, tr("имя части")));
                doc.track(&r);
                if r.changed() {
                    doc.project.rig.parts[id].name = name;
                }
                sprite_rows(ui, doc, tex, &ctx, id, &mut action);
                misc_rows(ui, doc, id);
                easing_row(ui, doc, id);
            },
        );
        if doc.state.is_some() {
            effects_section(ui, doc, id);
        }
    }
    if n >= 1 {
        return action;
    }
    // части не выбраны — свойства состояния или эталона
    if let Some(si) = doc.state {
        let title = tf("Состояние: {}", &[&(doc.project.rig.states[si].name)]);
        widgets::card(
            ui,
            "sec-state",
            &title,
            |ui| {
                widgets::help(ui, tr("Правки позы ставят ключ на текущий кадр (автоключ)"));
            },
            |ui| {
                let mut name = doc.project.rig.states[si].name.clone();
                let r = row(ui, tr("Имя"), |ui| widgets::text(ui, &mut name, tr("имя состояния")));
                doc.track(&r);
                if r.changed() {
                    doc.project.rig.states[si].name = name;
                }
                let mut looped = doc.project.rig.states[si].looped;
                if row(ui, tr("Повтор"), |ui| ui.add(widgets::Switch::new(&mut looped, ""))).changed() {
                    doc.checkpoint();
                    doc.project.rig.states[si].looped = looped;
                }
                let mut len = doc.project.rig.states[si].length;
                let r = row(ui, tr("Длина"), |ui| widgets::int(ui, &mut len, "", tr(" кадр."), 1..=crate::document::MAX_FRAME, widgets::field_w(ui)));
                doc.track(&r);
                if r.changed() {
                    doc.project.rig.states[si].length = len;
                }
            },
        );
    } else {
        widgets::card(
            ui,
            "sec-base",
            tr("Эталон"),
            |ui| {
                widgets::help(ui, tr("Базовая поза и спрайты для всех состояний. Выберите часть, чтобы увидеть её свойства."));
            },
            |_| {},
        );
    }
    action
}

/// «Привязка»: в заголовке — общий тумблер (Ctrl+Shift+;), ниже — к чему привязывать.
pub fn snap_section(ui: &mut egui::Ui, view: &mut ViewSettings) {
    let on = view.snap;
    widgets::card(
        ui,
        "sec-snap",
        tr("Привязка"),
        |ui| {
            widgets::switch(ui, &mut view.snap).on_hover_text(tr("Привязка (Ctrl+Shift+;)"));
            widgets::help(ui, tr("Холст — края, центр и точка 0,0; объекты — углы, центры и точки вращения других частей; пиксели — позиция и точка вращения встают на целые пиксели. Alt при перетаскивании — временно без привязки."));
        },
        |ui| {
            ui.add_enabled_ui(on, |ui| {
                let to = &mut view.snap_to;
                widgets::switch_row(ui, tr("Направляющие"), &mut to.guides);
                widgets::switch_row(ui, tr("Холст"), &mut to.canvas);
                widgets::switch_row(ui, tr("Объекты"), &mut to.parts);
                widgets::switch_row(ui, tr("Пиксели"), &mut to.pixels);
            });
        },
    );
}

/// Настройки проекта — внизу правой колонки, видны всегда.
pub fn project_panel(ui: &mut egui::Ui, doc: &mut Document) {
    widgets::fit_fields(ui);
    widgets::card(
        ui,
        "sec-project",
        tr("Настройки проекта"),
        |ui| {
            widgets::help(ui, tr("«Экспорт по холсту» выкл. — кадр обрезается по содержимому всех кадров"));
        },
        |ui| project_rows(ui, doc),
    );
}

fn sprite_rows(ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, ctx: &egui::Context, id: PartId, action: &mut Option<InspectorAction>) {
    let state = doc.current_state();
    let overridden = state.and_then(|s| s.overrides.get(id)).and_then(|o| o.sprite.clone());
    let sprite = doc.project.rig.sprite_of(id, state).map(str::to_owned);
    let missing = sprite.as_deref().is_some_and(|s| tex.size(ctx, doc.dir(), s).is_none());

    row(ui, tr("Спрайт"), |ui| {
        match &sprite {
            Some(s) => {
                let short = std::path::Path::new(s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let color = if missing { ui.visuals().error_fg_color } else { theme::p().text };
                ui.add(egui::Label::new(egui::RichText::new(short).color(color)).truncate()).on_hover_text(s);
            }
            None => {
                ui.label(egui::RichText::new(tr("группа")).color(theme::p().text_weak));
            }
        }
        let hint = if doc.state.is_some() {
            tr("Заменить только в этом состоянии")
        } else {
            tr("Заменить в эталоне — изменится во всех состояниях")
        };
        if icons::button(ui, uare_ui::icons::REPLACE, &format!("{} — {hint}", tr("Заменить спрайт…"))).clicked() {
            *action = Some(InspectorAction::ReplaceSprite(id));
        }
    });
    if let (Some(si), Some(_)) = (doc.state, &overridden) {
        row(ui, "", |ui| {
            ui.label(egui::RichText::new(tr("своя в состоянии")).small().color(ui.visuals().warn_fg_color));
            if ui.button(tr("К эталону")).clicked() {
                doc.checkpoint();
                doc.project.rig.states[si].override_mut(id).sprite = None;
            }
        });
    }
}

fn transform_rows(ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, ctx: &egui::Context, id: PartId, st: &mut InspectorState) {
    let before = doc.local_of(id);
    let mut t = before;
    let size = doc.project.rig.sprite_of(id, doc.current_state()).and_then(|k| tex.size(ctx, doc.dir(), k));
    let mut changed = false;

    row(ui, tr("Позиция"), |ui| {
        for (v, p) in [(&mut t.pos.x, "X"), (&mut t.pos.y, "Y")] {
            let r = num(ui, v, p, "", 0.5, 1);
            doc.track(&r);
            changed |= r.changed();
        }
    });

    // размер = изображение × масштаб; правка размера меняет масштаб
    if let Some(sz) = size.filter(|s| s.x > 0.0 && s.y > 0.0) {
        let mut w = sz.x * t.scale.x.abs();
        let mut h = sz.y * t.scale.y.abs();
        row(ui, tr("Размер"), |ui| {
            let rw = num(ui, &mut w, "W", "", 0.5, 1);
            doc.track(&rw);
            let rh = num(ui, &mut h, "H", "", 0.5, 1);
            doc.track(&rh);
            if rw.changed() {
                let k = w.max(0.1) / sz.x / t.scale.x.abs().max(1e-4);
                t.scale.x *= k;
                if st.scale_lock {
                    t.scale.y *= k;
                }
                changed = true;
            }
            if rh.changed() {
                let k = h.max(0.1) / sz.y / t.scale.y.abs().max(1e-4);
                t.scale.y *= k;
                if st.scale_lock {
                    t.scale.x *= k;
                }
                changed = true;
            }
        });
    }

    let mut toggled = false;
    // замок — в конце колонки подписи
    let lock = st.scale_lock;
    widgets::row_tool(
        ui,
        tr("Масштаб"),
        |ui| {
            let src = if lock { icons::LOCK } else { icons::LOCK_OPEN };
            toggled = widgets::icon_toggle(ui, src, lock, tr("Пропорционально")).clicked();
        },
        |ui| {
            let mut sx = t.scale.x * 100.0;
            let mut sy = t.scale.y * 100.0;
            let rx = num(ui, &mut sx, "", " %", 0.5, 1);
            doc.track(&rx);
            let ry = num(ui, &mut sy, "", " %", 0.5, 1);
            doc.track(&ry);
            if rx.changed() {
                let k = sx / 100.0 / if t.scale.x.abs() < 1e-4 { 1e-4 } else { t.scale.x };
                t.scale.x = sx / 100.0;
                if st.scale_lock {
                    t.scale.y *= k;
                }
                changed = true;
            }
            if ry.changed() {
                let k = sy / 100.0 / if t.scale.y.abs() < 1e-4 { 1e-4 } else { t.scale.y };
                t.scale.y = sy / 100.0;
                if st.scale_lock {
                    t.scale.x *= k;
                }
                changed = true;
            }
        },
    );
    if toggled {
        st.scale_lock = !st.scale_lock;
    }

    // поворот: поле, ±90° и отражения — как в UDrawThis
    let mut flip_axis = None;
    row(ui, tr("Поворот"), |ui| {
        let mut deg = t.rot.to_degrees();
        let r = num(ui, &mut deg, "", "°", 0.5, 1);
        doc.track(&r);
        if r.changed() {
            t.rot = deg.to_radians();
            changed = true;
        }
        // поворот на 90° и отражения — ряд значков ровно во вторую колонку сетки
        let hit = widgets::icon_row(
            ui,
            &[
                (icons::ROTATE_CCW, tr("Повернуть на 90° против часовой")),
                (icons::ROTATE_CW, tr("Повернуть на 90° по часовой")),
                (icons::FLIP_H, tr("Отразить по горизонтали")),
                (icons::FLIP_V, tr("Отразить по вертикали")),
            ],
        );
        match hit {
            Some(i @ (0 | 1)) => {
                doc.checkpoint();
                t.rot += if i == 0 { -90.0_f32 } else { 90.0 }.to_radians();
                changed = true;
            }
            Some(2) => flip_axis = Some(true),
            Some(3) => flip_axis = Some(false),
            _ => {}
        }
    });

    if changed {
        doc.write_local(id, t);
        // остальным выделенным — то же приращение
        doc.apply_delta_to_others(id, &before, &t);
    }
    if let Some(horizontal) = flip_axis {
        flip(doc, horizontal);
    }

    // центр вращения — общий для всех состояний, не анимируется
    let mut pivot = doc.project.rig.parts[id].pivot;
    let mut pchanged = false;
    // поля — в колонке полей, как у «Масштаба» выше
    let mut reset = false;
    // «сбросить» — в конце колонки подписи: колонки полей не выступают за карточку
    widgets::row_tool(
        ui,
        tr("Центр"),
        |ui| reset = icons::enabled_button(ui, size.is_some(), icons::RESET, tr("Сбросить в центр изображения")).clicked(),
        |ui| {
            for (v, p) in [(&mut pivot.x, "X"), (&mut pivot.y, "Y")] {
                let r = num(ui, v, p, "", 0.5, 1);
                doc.track(&r);
                pchanged |= r.changed();
            }
        },
    );
    if reset {
        doc.checkpoint();
        if let Some(sz) = size {
            pivot = sz * 0.5;
            pchanged = true;
        }
    }
    if pchanged {
        doc.set_pivot(id, Vec2::new(pivot.x, pivot.y));
    }
}

/// Easing ключа на текущем кадре — если на нём есть ключ.
fn easing_row(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    if let Some(si) = doc.state {
        let frame = doc.frame;
        let current = doc.project.rig.states[si].tracks.get(id).and_then(|tr| tr.easing_at(frame));
        if let Some(cur) = current {
            row(ui, tr("Easing"), |ui| {
                let mut e = cur;
                let opts = Easing::ALL.map(|e| (e, easing_icon(e), e.label()));
                if widgets::segmented_icons(ui, &mut e, &opts).changed() {
                    doc.checkpoint();
                    doc.project.rig.states[si].tracks_mut(id).set_easing(frame, e);
                }
            });
        }
    }
}

/// Значок easing — тот же, что на ключе таймлайна.
fn easing_icon(e: Easing) -> egui::ImageSource<'static> {
    use uare_ui::icons as ui_icons;
    match e {
        Easing::Linear => ui_icons::EASE_LINEAR,
        Easing::EaseIn => ui_icons::EASE_IN,
        Easing::EaseOut => ui_icons::EASE_OUT,
        Easing::EaseInOut => ui_icons::EASE_IN_OUT,
        Easing::Step => ui_icons::EASE_STEP,
    }
}

fn misc_rows(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    let state = doc.current_state();
    let mut visible = doc.project.rig.visible_of(id, state);
    let mut z = doc.project.rig.z_of(id, state);

    if doc.state.is_none() && doc.project.rig.parts[id].sprite.is_some() {
        let mut mask = doc.project.rig.parts[id].mask;
        // тумблер в колонке полей, как «Видимость»
        let r = row(ui, tr("Маска"), |ui| ui.add(widgets::Switch::new(&mut mask, "")));
        if r.changed() {
            doc.checkpoint();
            doc.project.rig.parts[id].mask = mask;
            doc.touch();
        }
    }
    let vis = row(ui, tr("Видимость"), |ui| ui.add(widgets::Switch::new(&mut visible, "")));
    let zr = row(ui, tr("Z-index"), |ui| widgets::int(ui, &mut z, "", "", -1000..=1000, widgets::field_w(ui)));
    doc.track(&zr);
    if vis.changed() {
        doc.checkpoint();
    }

    if vis.changed() || zr.changed() {
        match doc.state {
            None => {
                let p = &mut doc.project.rig.parts[id];
                p.visible = visible;
                p.z = z;
            }
            Some(si) => {
                let base = &doc.project.rig.parts[id];
                let (bv, bz) = (base.visible, base.z);
                let o = doc.project.rig.states[si].override_mut(id);
                o.visible = (visible != bv).then_some(visible);
                o.z = (z != bz).then_some(z);
            }
        }
        doc.touch();
    }
}

/// Настройки проекта: холст экспорта и fps.
fn project_rows(ui: &mut egui::Ui, doc: &mut Document) {
    let mut c = doc.project.canvas;
    let mut export_canvas = doc.project.export_canvas;
    let mut changed = false;

    row(ui, tr("Холст"), |ui| {
        for (v, p) in [(&mut c.width, "W"), (&mut c.height, "H")] {
            let r = widgets::int(ui, v, p, "", 1..=8192, widgets::field_w(ui));
            doc.track(&r);
            changed |= r.changed();
        }
    });
    row(ui, tr("Начало"), |ui| {
        for (v, p) in [(&mut c.origin.x, "X"), (&mut c.origin.y, "Y")] {
            let r = num(ui, v, p, "", 1.0, 0);
            doc.track(&r);
            changed |= r.changed();
        }
    });
    row(ui, "", |ui| {
        let presets = [
            (icons::ORIGIN_BOTTOM, tr("Низ по центру — ноги персонажа"), 0.5, 1.0),
            (icons::ORIGIN_CENTER, tr("Центр холста"), 0.5, 0.5),
            (icons::ORIGIN_CORNER, tr("Левый верхний угол"), 0.0, 0.0),
        ];
        for (src, hint, x, y) in presets {
            if icons::button(ui, src, hint).clicked() {
                doc.checkpoint();
                c.origin = Vec2::new((c.width as f32 * x).round(), (c.height as f32 * y).round());
                changed = true;
            }
        }
    });
    let r = row(ui, tr("По холсту"), |ui| ui.add(widgets::Switch::new(&mut export_canvas, "")));
    if r.changed() {
        doc.checkpoint();
        changed = true;
    }
    // фон холста: тумблер «фон есть» в первой колонке, как у «По холсту»; цвет — во второй,
    // недоступен, пока фон выключен; как в UDrawThis
    let mut background = doc.project.background;
    row(ui, tr("Фон"), |ui| {
        let mut rgba = background.unwrap_or([255, 255, 255, 255]);
        let mut on = background.is_some();
        // колонка полей: тумблер в начале первой, образец — с начала второй
        let start = ui.cursor().left();
        let switched = ui.add(widgets::Switch::new(&mut on, "")).changed();
        let second = start + widgets::field_w(ui) + ui.spacing().item_spacing.x;
        ui.add_space((second - ui.cursor().left()).max(0.0));
        if switched {
            background = on.then_some([255, 255, 255, 255]);
        }
        if uare_ui::controls::color_swatch(ui, &mut rgba, on).changed() && on {
            background = Some(rgba);
        }
    });
    if background != doc.project.background {
        doc.project.background = background;
        doc.touch();
    }
    row(ui, tr("Частота"), |ui| {
        widgets::int(ui, &mut doc.project.fps, "", " fps", 1..=120, widgets::field_w(ui));
    });
    if changed {
        doc.project.canvas = c;
        doc.project.export_canvas = export_canvas;
        doc.touch();
    }
}

pub fn align_section(ui: &mut egui::Ui, doc: &mut Document, tex: &mut TextureCache, ctx: &egui::Context, st: &mut InspectorState) {
    widgets::card(
        ui,
        "sec-align",
        tr("Выравнивание"),
        |_| {},
        |ui| {
            // как в UDrawThis: подпись, под ней сегменты во всю ширину
            widgets::caption(ui, tr("Относительно"));
            let opts = AlignTo::ALL.map(|t| (t, t.label()));
            widgets::segmented_full(ui, &mut st.align_to, &opts);
            ui.add_space(4.0);
            let to = st.align_to;
            let mut run: Option<Align> = None;
            let mut buttons = |ui: &mut egui::Ui, list: &[(Align, egui::ImageSource<'static>, &str)]| {
                // кнопки — во всю ширину строки, правый край вровень с сегментами выше
                let items: Vec<_> = list.iter().map(|(op, src, hint)| (src.clone(), align::available(doc, to, *op), *hint)).collect();
                if let Some(i) = widgets::icon_cells(ui, &items) {
                    run = Some(list[i].0);
                }
            };
            row(ui, tr("По горизонтали"), |ui| {
                buttons(
                    ui,
                    &[
                        (Align::Left, icons::ALIGN_LEFT, tr("По левому краю")),
                        (Align::HCenter, icons::ALIGN_HCENTER, tr("По центру")),
                        (Align::Right, icons::ALIGN_RIGHT, tr("По правому краю")),
                        (Align::DistributeH, icons::DISTRIBUTE_H, tr("Распределить по горизонтали")),
                    ],
                );
            });
            row(ui, tr("По вертикали"), |ui| {
                buttons(
                    ui,
                    &[
                        (Align::Top, icons::ALIGN_TOP, tr("По верхнему краю")),
                        (Align::VCenter, icons::ALIGN_VCENTER, tr("По середине")),
                        (Align::Bottom, icons::ALIGN_BOTTOM, tr("По нижнему краю")),
                        (Align::DistributeV, icons::DISTRIBUTE_V, tr("Распределить по вертикали")),
                    ],
                );
            });
            if let Some(op) = run {
                align::apply(doc, tex, ctx, op, to);
            }
        },
    );
}

/// Отражение выделенных частей относительно их точек вращения (масштаб со знаком минус).
fn flip(doc: &mut Document, horizontal: bool) {
    let roots = doc.selected_roots();
    if roots.is_empty() {
        return;
    }
    doc.checkpoint();
    for id in roots {
        let mut t = doc.local_of(id);
        if horizontal {
            t.scale.x = -t.scale.x;
        } else {
            t.scale.y = -t.scale.y;
        }
        doc.write_local(id, t);
    }
}

/// Цветовые эффекты части. В эталоне — значения части, в состоянии — ключи на текущем кадре.
/// Точки изгиба: в эталоне — расстановка, в состоянии — углы сгиба на текущем кадре.
/// Часть, у которой можно править изгиб: выбрана одна часть со спрайтом (в состоянии — с точками).
pub fn bend_target(doc: &Document) -> Option<PartId> {
    let id = doc.selected.filter(|id| doc.selection.len() == 1 && doc.project.rig.parts.contains_key(*id))?;
    let part = &doc.project.rig.parts[id];
    (part.sprite.is_some() && (doc.state.is_none() || part.bendable())).then_some(id)
}

pub fn bend_section(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    let part = &doc.project.rig.parts[id];
    let count = part.bend.len();
    let note = if doc.state.is_some() {
        tr("Сгиб записывается в ключ слоя на текущем кадре вместе с позой")
    } else {
        tr("Точки ставятся от основания к кончику (плечо, локоть, кисть). Сгибать — в состоянии: тяните точки во вьюпорте")
    };
    widgets::card(
        ui,
        "sec-bend",
        tr("Изгиб"),
        |ui| {
            widgets::help(ui, note);
        },
        |ui| {
            let Some(_) = doc.state else {
                row(ui, tr("Точки"), |ui| {
                    let label = if doc.bend_edit { tr("Готово") } else { tr("Расставить") };
                    if ui.add(egui::Button::new(label).selected(doc.bend_edit)).on_hover_text(tr("Расставлять точки изгиба во вьюпорте")).clicked()
                    {
                        doc.bend_edit = !doc.bend_edit;
                    }
                    ui.label(tf("{} из {}", &[&count, &ukey_core::MAX_BEND_POINTS]));
                });
                row(ui, "", |ui| {
                    if ui.add_enabled(count > 0, egui::Button::new(tr("Очистить"))).clicked() {
                        doc.checkpoint();
                        doc.project.rig.parts[id].bend.clear();
                        doc.touch();
                    }
                });
                return;
            };
            let before = doc.project.rig.bend_of(id, doc.current_state(), doc.frame as f32);
            let mut deg = before.0.map(f32::to_degrees);
            let mut changed = false;
            for (k, a) in deg.iter_mut().enumerate().take(count - 1) {
                let r = row(ui, &tf("Сгиб {}", &[&(k + 1)]), |ui| num(ui, a, "", "°", 0.5, 1));
                doc.track(&r);
                changed |= r.changed();
            }
            if ui.add_enabled(!before.is_zero(), egui::Button::new(tr("Выпрямить"))).clicked() {
                doc.checkpoint();
                deg = [0.0; ukey_core::MAX_BEND_POINTS - 1];
                changed = true;
            }
            if changed {
                doc.write_bend(id, ukey_core::BendAngles(deg.map(f32::to_radians)));
            }
        },
    );
}

fn effects_section(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    widgets::card(
        ui,
        "sec-fx",
        tr("Эффекты"),
        |ui| {
            widgets::help(ui, tr("Правка ставит ключ эффекта на текущий кадр. Включаются эффекты в эталоне"));
        },
        |ui| {
            let before = doc.project.rig.effect_of(id, doc.current_state(), doc.frame as f32);
            let mut e = before;
            let mut changed = false;
            for (label, v, range) in [
                (tr("Прозрачность"), &mut e.alpha, 0.0..=100.0),
                (tr("Яркость"), &mut e.brightness, -100.0..=100.0),
                (tr("Тон"), &mut e.tint_amount, 0.0..=100.0),
            ] {
                let r = row(ui, label, |ui| widgets::percent_slider(ui, v, range));
                doc.track(&r);
                changed |= r.changed();
            }
            let r = row(ui, tr("Размытие"), |ui| widgets::px_slider(ui, &mut e.blur, 50.0, 1));
            doc.track(&r);
            changed |= r.changed();
            // 0 — без пикселизации
            let r = row(ui, tr("Пикселизация"), |ui| widgets::px_slider(ui, &mut e.pixelate, 64.0, 0));
            doc.track(&r);
            changed |= r.changed();
            row(ui, tr("Тон"), |ui| {
                let r = uare_ui::color::edit_rgb(ui, &mut e.tint);
                if r.clicked() {
                    doc.checkpoint();
                }
                changed |= r.changed();
                if ui.add_enabled(!e.is_identity(), egui::Button::new(tr("Сброс"))).on_hover_text(tr("Без эффектов")).clicked() {
                    doc.checkpoint();
                    e = ukey_core::Effect { tint: e.tint, ..Default::default() };
                    changed = true;
                }
            });
            if changed {
                doc.write_effect(id, e);
            }
        },
    );
}
