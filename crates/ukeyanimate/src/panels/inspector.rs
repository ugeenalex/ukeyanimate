use glam::Vec2;
use ukey_core::{Easing, PartId};

use crate::document::Document;
use crate::icons;
use crate::textures::TextureCache;

pub enum InspectorAction {
    ReplaceSprite(PartId),
}

/// Делает checkpoint один раз на начало правки виджета.
fn track(doc: &mut Document, r: &egui::Response) {
    if r.drag_started() || r.gained_focus() {
        doc.checkpoint();
    }
}

pub fn ui(ui: &mut egui::Ui, doc: &mut Document, tex: &TextureCache) -> Option<InspectorAction> {
    let mut action = None;

    if let Some(si) = doc.state {
        ui.heading("Состояние");
        let mut name = doc.project.rig.states[si].name.clone();
        let r = ui.text_edit_singleline(&mut name);
        track(doc, &r);
        if r.changed() {
            doc.project.rig.states[si].name = name;
        }
        ui.label(egui::RichText::new("Правки позы ставят ключ на текущий кадр (автоключ)").small().weak());
        ui.separator();
    }

    let Some(id) = doc.selected.filter(|id| doc.project.rig.parts.contains_key(*id)) else {
        project_section(ui, doc);
        return None;
    };

    ui.heading("Часть");
    let n = doc.selection.len();
    if n > 1 {
        ui.label(egui::RichText::new(format!("Выделено частей: {n}. Правки трансформации применяются ко всем как приращение")).small().weak());
    }
    let mut name = doc.project.rig.parts[id].name.clone();
    let r = ui.text_edit_singleline(&mut name);
    track(doc, &r);
    if r.changed() {
        doc.project.rig.parts[id].name = name;
    }

    sprite_section(ui, doc, tex, id, &mut action);
    ui.separator();
    transform_section(ui, doc, id);
    ui.separator();
    misc_section(ui, doc, id);
    action
}

fn sprite_section(ui: &mut egui::Ui, doc: &mut Document, tex: &TextureCache, id: PartId, action: &mut Option<InspectorAction>) {
    let state = doc.current_state();
    let overridden = state.and_then(|s| s.overrides.get(id)).and_then(|o| o.sprite.clone());
    let sprite = doc.project.rig.sprite_of(id, state).map(str::to_owned);

    ui.horizontal(|ui| {
        ui.label("Спрайт:");
        match &sprite {
            Some(s) => {
                let short = std::path::Path::new(s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let mut t = egui::RichText::new(short);
                if tex.is_missing(s) {
                    t = t.color(ui.visuals().error_fg_color);
                }
                ui.label(t).on_hover_text(s);
            }
            None => {
                ui.weak("— группа —");
            }
        }
    });
    if overridden.is_some() {
        ui.label(egui::RichText::new("переопределён в этом состоянии").small().color(ui.visuals().warn_fg_color));
    }
    ui.horizontal(|ui| {
        let hint = if doc.state.is_some() { "Заменить только в этом состоянии" } else { "Заменить в эталоне — изменится во всех состояниях" };
        if icons::button_text(ui, icons::IMAGE, "Заменить…").on_hover_text(hint).clicked() {
            *action = Some(InspectorAction::ReplaceSprite(id));
        }
        if let (Some(si), Some(_)) = (doc.state, &overridden) {
            if ui.button("Сбросить к эталону").clicked() {
                doc.checkpoint();
                doc.project.rig.states[si].override_mut(id).sprite = None;
            }
        }
    });
}

fn transform_section(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    ui.heading("Трансформация");
    let mut t = doc.local_of(id);
    let mut deg = t.rot.to_degrees();
    let mut changed = false;

    egui::Grid::new("xf").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Позиция");
        for v in [&mut t.pos.x, &mut t.pos.y] {
            let r = ui.add(egui::DragValue::new(v).speed(0.5).max_decimals(2));
            track(doc, &r);
            changed |= r.changed();
        }
        ui.end_row();

        ui.label("Поворот");
        let r = ui.add(egui::DragValue::new(&mut deg).speed(0.5).suffix("°").max_decimals(2));
        track(doc, &r);
        changed |= r.changed();
        ui.end_row();

        ui.label("Масштаб");
        for v in [&mut t.scale.x, &mut t.scale.y] {
            let r = ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(3));
            track(doc, &r);
            changed |= r.changed();
        }
        ui.end_row();
    });

    if changed {
        t.rot = deg.to_radians();
        let before = doc.local_of(id);
        doc.write_local(id, t);
        // остальным выделенным — то же приращение
        doc.apply_delta_to_others(id, &before, &t);
    }

    // pivot — общий для всех состояний, не анимируется
    let mut pivot = doc.project.rig.parts[id].pivot;
    let mut pchanged = false;
    ui.horizontal(|ui| {
        ui.label("Центр вращения");
        for v in [&mut pivot.x, &mut pivot.y] {
            let r = ui.add(egui::DragValue::new(v).speed(0.5).max_decimals(1));
            track(doc, &r);
            pchanged |= r.changed();
        }
    })
    .response
    .on_hover_text("В пикселях изображения. Во вьюпорте — перетащите жёлтую точку");
    if pchanged {
        doc.set_pivot(id, Vec2::new(pivot.x, pivot.y));
    }

    // easing ключа на текущем кадре
    if let Some(si) = doc.state {
        let frame = doc.frame;
        let current = doc.project.rig.states[si].tracks.get(id).and_then(|tr| tr.easing_at(frame));
        if let Some(cur) = current {
            ui.horizontal(|ui| {
                ui.label("Easing ключа");
                egui::ComboBox::from_id_salt("easing").selected_text(cur.label()).show_ui(ui, |ui| {
                    for e in Easing::ALL {
                        if ui.selectable_label(cur == e, e.label()).clicked() && cur != e {
                            doc.checkpoint();
                            doc.project.rig.states[si].tracks_mut(id).set_easing(frame, e);
                        }
                    }
                });
            });
        }
    }
}

fn misc_section(ui: &mut egui::Ui, doc: &mut Document, id: PartId) {
    let state = doc.current_state();
    let mut visible = doc.project.rig.visible_of(id, state);
    let mut z = doc.project.rig.z_of(id, state);

    let vis = ui.checkbox(&mut visible, "Видимость");
    let zr = ui.horizontal(|ui| {
        ui.label("Z-порядок");
        ui.add(egui::DragValue::new(&mut z).range(-1000..=1000))
    }).inner;
    track(doc, &zr);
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
        doc.dirty = true;
    }
}

/// Настройки проекта: холст экспорта и fps. Показываются, когда ничего не выбрано.
fn project_section(ui: &mut egui::Ui, doc: &mut Document) {
    ui.heading("Проект");
    ui.weak("Ничего не выбрано — настройки проекта");
    ui.add_space(4.0);

    let mut c = doc.project.canvas;
    let mut export_canvas = doc.project.export_canvas;
    let mut changed = false;
    egui::Grid::new("canvas").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Холст");
        for v in [&mut c.width, &mut c.height] {
            let r = ui.add(egui::DragValue::new(v).range(1..=8192).suffix(" px"));
            track(doc, &r);
            changed |= r.changed();
        }
        ui.end_row();
        ui.label("Начало (0,0)");
        for v in [&mut c.origin.x, &mut c.origin.y] {
            let r = ui.add(egui::DragValue::new(v).speed(1.0).max_decimals(0));
            track(doc, &r);
            changed |= r.changed();
        }
        ui.end_row();
    });
    ui.horizontal(|ui| {
        for (label, x, y) in [("низ-центр", 0.5, 1.0), ("центр", 0.5, 0.5), ("лево-верх", 0.0, 0.0)] {
            if ui.small_button(label).clicked() {
                doc.checkpoint();
                c.origin = Vec2::new((c.width as f32 * x).round(), (c.height as f32 * y).round());
                changed = true;
            }
        }
    });
    let r = ui.checkbox(&mut export_canvas, "Экспортировать по холсту").on_hover_text("Выкл. — кадр обрезается по содержимому всех кадров");
    if r.changed() {
        doc.checkpoint();
        changed = true;
    }
    if changed {
        doc.project.canvas = c;
        doc.project.export_canvas = export_canvas;
        doc.dirty = true;
    }
}
