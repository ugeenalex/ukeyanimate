use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};
use ukey_core::export::ExportOptions;
use ukey_core::project::EXTENSION;

use crate::document::Document;
use crate::panels::hierarchy::{self, HierarchyAction};
use crate::panels::inspector::{self, InspectorAction};
use crate::panels::timeline::{self, Timeline};
use crate::panels::viewport::{Onion, Viewport};
use crate::textures::TextureCache;

const SC_UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const SC_REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const SC_REDO2: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const SC_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SC_OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SC_NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);

/// Что сделать после подтверждения «сохранить изменения?».
#[derive(Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

pub struct App {
    doc: Document,
    textures: TextureCache,
    viewport: Viewport,
    timeline: Timeline,
    onion: Onion,
    export_opts: ExportOptions,
    status: Option<(String, bool)>,
    pending: Option<Pending>,
    allow_close: bool,
    seen_revision: u64,
    last_title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let mut app = Self {
            doc: Document::default(),
            textures: TextureCache::default(),
            viewport: Viewport::default(),
            timeline: Timeline::default(),
            onion: Onion::default(),
            export_opts: ExportOptions::default(),
            status: None,
            pending: None,
            allow_close: false,
            seen_revision: 0,
            last_title: String::new(),
        };
        if let Some(p) = open {
            app.open_path(p);
        }
        app
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), false));
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), true));
    }

    // ---------- файлы ----------

    fn request(&mut self, p: Pending) {
        if self.doc.dirty {
            self.pending = Some(p);
        } else {
            self.run_pending(p);
        }
    }

    fn run_pending(&mut self, p: Pending) {
        match p {
            Pending::New => self.replace_doc(Document::default()),
            Pending::Open(path) => {
                let path = path.or_else(|| rfd::FileDialog::new().add_filter("UKeyAnimate", &[EXTENSION]).pick_file());
                if let Some(path) = path {
                    self.open_path(path);
                }
            }
            Pending::Quit => {
                self.allow_close = true;
            }
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match Document::open(&path) {
            Ok(doc) => {
                self.replace_doc(doc);
                self.info(format!("Открыт {}", path.display()));
            }
            Err(e) => self.error(format!("Ошибка открытия: {e:#}")),
        }
    }

    fn replace_doc(&mut self, doc: Document) {
        self.doc = doc;
        self.textures.clear();
        self.viewport.reset_camera();
    }

    /// `true`, если сохранено.
    fn save(&mut self, save_as: bool) -> bool {
        let path = match (&self.doc.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("UKeyAnimate", &[EXTENSION])
                .set_file_name(format!("character.{EXTENSION}"))
                .save_file()
                .map(|p| if p.extension().is_none() { p.with_extension(EXTENSION) } else { p }),
        };
        let Some(path) = path else { return false };
        match self.doc.save_to(&path) {
            Ok(()) => {
                self.textures.clear(); // ключи спрайтов могли стать относительными
                self.info(format!("Сохранено: {}", path.display()));
                true
            }
            Err(e) => {
                self.error(format!("Ошибка сохранения: {e:#}"));
                false
            }
        }
    }

    fn import_sprites(&mut self) {
        let mut dlg = rfd::FileDialog::new().add_filter("PNG", &["png"]);
        if let Some(dir) = self.doc.dir() {
            dlg = dlg.set_directory(dir);
        }
        if let Some(paths) = dlg.pick_files() {
            let n = self.doc.import_sprites(&paths);
            self.info(format!("Импортировано спрайтов: {n}"));
        }
    }

    fn replace_sprite(&mut self, id: ukey_core::PartId) {
        let mut dlg = rfd::FileDialog::new().add_filter("PNG", &["png"]);
        if let Some(dir) = self.doc.dir() {
            dlg = dlg.set_directory(dir);
        }
        let Some(path) = dlg.pick_file() else { return };
        let key = self.doc.sprite_key(&path);
        self.doc.checkpoint();
        match self.doc.state {
            None => self.doc.project.rig.parts[id].sprite = Some(key),
            Some(si) => self.doc.project.rig.states[si].override_mut(id).sprite = Some(key),
        }
    }

    fn export(&mut self, only_current: bool) {
        if self.doc.project.rig.states.is_empty() {
            return self.error("Нет состояний для экспорта");
        }
        let only = if only_current {
            match self.doc.state {
                Some(s) => Some(s),
                None => return self.error("Выберите состояние для экспорта"),
            }
        } else {
            None
        };
        let mut dlg = rfd::FileDialog::new();
        if let Some(dir) = self.doc.dir() {
            dlg = dlg.set_directory(dir);
        }
        let Some(out) = dlg.pick_folder() else { return };
        match self.doc.export(&out, only, &self.export_opts) {
            Ok(n) => self.info(format!("Экспортировано состояний: {n} в {}", out.display())),
            Err(e) => self.error(format!("Ошибка экспорта: {e:#}")),
        }
    }

    // ---------- UI ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_shortcut(&SC_REDO) || i.consume_shortcut(&SC_REDO2)) {
            self.doc.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_UNDO)) {
            self.doc.undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_SAVE)) {
            self.save(false);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_OPEN)) {
            self.request(Pending::Open(None));
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_NEW)) {
            self.request(Pending::New);
        }

        // одиночные клавиши — только когда не печатаем в поле ввода
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if pressed(Key::Enter) {
            self.doc.toggle_play();
        }
        if pressed(Key::ArrowLeft) || pressed(Key::Comma) {
            self.doc.set_frame(self.doc.frame as i64 - 1);
        }
        if pressed(Key::ArrowRight) || pressed(Key::Period) {
            self.doc.set_frame(self.doc.frame as i64 + 1);
        }
        if pressed(Key::Home) {
            self.doc.frame = 0;
        }
        if pressed(Key::K) {
            timeline::add_key(&mut self.doc);
        }
        if pressed(Key::Delete) {
            // в состоянии Del удаляет ключ на текущем кадре, иначе — часть
            if self.doc.state.is_none() || !timeline::delete_key(&mut self.doc) {
                self.doc.delete_selected();
            }
        }
        if pressed(Key::O) {
            self.onion.enabled = !self.onion.enabled;
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Файл", |ui| {
                if ui.button("Новый   Ctrl+N").clicked() {
                    self.request(Pending::New);
                }
                if ui.button("Открыть…   Ctrl+O").clicked() {
                    self.request(Pending::Open(None));
                }
                if ui.button("Сохранить   Ctrl+S").clicked() {
                    self.save(false);
                }
                if ui.button("Сохранить как…").clicked() {
                    self.save(true);
                }
                ui.separator();
                if ui.button("Импорт спрайтов…").clicked() {
                    self.import_sprites();
                }
                if ui.button("Перезагрузить изображения").on_hover_text("После правки PNG во внешнем редакторе").clicked() {
                    self.textures.clear();
                }
                ui.separator();
                if ui.button("Экспорт текущего состояния…").clicked() {
                    self.export(true);
                }
                if ui.button("Экспорт всех состояний…").clicked() {
                    self.export(false);
                }
                ui.add(egui::DragValue::new(&mut self.export_opts.padding).range(0..=64).prefix("отступ кадра: ").suffix(" px"));
                ui.checkbox(&mut self.export_opts.write_frames, "Также отдельные PNG кадров");
                ui.separator();
                if ui.button("Выход").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Правка", |ui| {
                if ui.add_enabled(self.doc.history.can_undo(), egui::Button::new("Отменить   Ctrl+Z")).clicked() {
                    self.doc.undo();
                }
                if ui.add_enabled(self.doc.history.can_redo(), egui::Button::new("Повторить   Ctrl+Shift+Z")).clicked() {
                    self.doc.redo();
                }
            });
            ui.menu_button("Вид", |ui| {
                if ui.button("Сбросить камеру").clicked() {
                    self.viewport.reset_camera();
                }
                ui.checkbox(&mut self.onion.enabled, "Onion skin   O");
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some((msg, err)) = &self.status {
                    let color = if *err { ui.visuals().error_fg_color } else { ui.visuals().weak_text_color() };
                    ui.label(egui::RichText::new(msg).color(color));
                }
            });
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending.clone() else { return };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.heading("Есть несохранённые изменения");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Сохранить").clicked() {
                    choice = Some(1);
                }
                if ui.button("Не сохранять").clicked() {
                    choice = Some(2);
                }
                if ui.button("Отмена").clicked() {
                    choice = Some(0);
                }
            });
        });
        match choice {
            Some(1) => {
                self.pending = None;
                if self.save(false) {
                    self.run_pending(pending);
                }
            }
            Some(2) => {
                self.pending = None;
                self.doc.dirty = false;
                self.run_pending(pending);
            }
            Some(_) => self.pending = None,
            None => {}
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // закрытие окна с несохранёнными изменениями
        if ctx.input(|i| i.viewport().close_requested()) && self.doc.dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }

        self.shortcuts(&ctx);
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        if self.doc.tick(dt) {
            ctx.request_repaint();
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));

        let mut h_action = None;
        egui::Panel::left("hierarchy").resizable(true).default_size(240.0).show(ui, |ui| {
            h_action = hierarchy::ui(ui, &mut self.doc);
        });

        let mut i_action = None;
        egui::Panel::right("inspector").resizable(true).default_size(260.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                i_action = inspector::ui(ui, &mut self.doc, &self.textures);
            });
        });

        egui::Panel::bottom("timeline").resizable(true).default_size(220.0).show(ui, |ui| {
            self.timeline.ui(ui, &mut self.doc, &mut self.onion);
        });

        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.viewport.ui(ui, &mut self.doc, &mut self.textures, &self.onion);
        });

        if let Some(HierarchyAction::ImportSprites) = h_action {
            self.import_sprites();
        }
        if let Some(InspectorAction::ReplaceSprite(id)) = i_action {
            self.replace_sprite(id);
        }

        self.confirm_dialog(&ctx);

        if self.seen_revision != self.doc.revision {
            self.seen_revision = self.doc.revision;
            self.textures.prune(&self.doc.project.rig);
        }
        let title = self.doc.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}
