use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};

use crate::about::About;
use crate::document::Document;
use crate::i18n::{t_err, tf, tr};
use crate::icons;
use crate::jobs::{After, JobResult, Jobs};
use crate::panels::inspector::{self, InspectorAction, InspectorState};
use crate::panels::states;
use crate::panels::timeline::{self, Timeline, TimelineAction};
use crate::panels::viewport::{Onion, Viewport};
use crate::preview::Preview;
use crate::settings::{Lang, Settings, ThemeKind, UI_SCALES};
use crate::tabs::{self, Slot, Tab, TabAction, TabInfo};
use crate::textures::TextureCache;
use crate::widgets::{menu_check, menu_item, menu_item_if, menu_row, Mark, MENU_W};
use crate::{theme, widgets};
use ukey_core::export::ExportLayout;

const SC_UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const SC_REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const SC_REDO2: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const SC_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SC_SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const SC_QUIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
const SC_OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SC_NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const SC_RULERS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const SC_GUIDES: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Semicolon);
const SC_SNAP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Semicolon);
const SC_EXPORT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::E);
const SC_SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
const SC_CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
const SC_NEXT_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Tab);
const SC_PREV_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Tab);

const SIDE_W: f32 = 260.0;

/// Параметры окна экспорта, не хранящиеся в проекте.
struct ExportDialog {
    dir: String,
    /// Все состояния или только текущее.
    all: bool,
}

pub struct App {
    // ---- активная вкладка (остальные припаркованы в `tabs`) ----
    doc: Document,
    textures: TextureCache,
    viewport: Viewport,
    timeline: Timeline,
    inspector: InspectorState,
    // ---- общее для всех вкладок ----
    tabs: Vec<Slot>,
    active: usize,
    next_tab_id: u64,
    /// Вкладка, из которой запущен текущий фоновый диалог: результат применяется к ней.
    job_tab: Option<u64>,
    onion: Onion,
    settings: Settings,
    preview: Preview,
    jobs: Jobs,
    trim_padding: u32,
    /// Открытое окно экспорта.
    export_dialog: Option<ExportDialog>,
    status: Option<(String, bool)>,
    /// Отложенное действие, ждущее ответа «сохранить изменения?».
    pending: Option<After>,
    allow_close: bool,
    seen_revision: u64,
    last_title: String,
    about: About,
    /// Перо планшета: под XWayland курсор пера во вьюпорте рисуется свой.
    tablet: crate::tablet::Tablet,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Vec<PathBuf>) -> Self {
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, settings.theme == ThemeKind::Light);
        crate::i18n::set(settings.language);
        cc.egui_ctx.set_zoom_factor(settings.ui_scale);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut app = Self {
            doc: Document::default(),
            textures: TextureCache::default(),
            viewport: Viewport::default(),
            timeline: Timeline::default(),
            inspector: InspectorState::default(),
            tabs: vec![Slot { id: 0, parked: None }],
            active: 0,
            next_tab_id: 1,
            job_tab: None,
            onion: Onion::default(),
            settings,
            preview: Preview::default(),
            jobs: Jobs::new(cc.egui_ctx.clone()),
            trim_padding: 2,
            export_dialog: None,
            status: None,
            pending: None,
            allow_close: false,
            seen_revision: 0,
            last_title: String::new(),
            about: About::new(&cc.egui_ctx),
            tablet: crate::tablet::Tablet::start(cc),
        };
        for p in open {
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

    // ---------- вкладки ----------

    /// Забирает активную вкладку из полей `App` (поля остаются пустыми).
    fn take_active(&mut self) -> Box<Tab> {
        let tab = Box::new(Tab {
            doc: std::mem::take(&mut self.doc),
            textures: std::mem::take(&mut self.textures),
            viewport: std::mem::take(&mut self.viewport),
            timeline: std::mem::take(&mut self.timeline),
            inspector: std::mem::take(&mut self.inspector),
        });
        // настройки вида общие — остаются в App
        self.viewport.settings = tab.viewport.settings.clone();
        tab
    }

    /// Делает вкладку активной. Настройки вида (линейки, привязка) общие для всех вкладок.
    fn put_active(&mut self, tab: Box<Tab>) {
        let settings = self.viewport.settings.clone();
        let Tab { doc, textures, viewport, timeline, inspector } = *tab;
        (self.doc, self.textures, self.viewport, self.timeline, self.inspector) = (doc, textures, viewport, timeline, inspector);
        self.viewport.settings = settings;
        self.preview.invalidate();
        self.seen_revision = u64::MAX;
    }

    fn switch_to(&mut self, i: usize) {
        if i == self.active || i >= self.tabs.len() {
            return;
        }
        let current = self.take_active();
        self.tabs[self.active].parked = Some(current);
        let next = self.tabs[i].parked.take().expect("у неактивной вкладки есть содержимое");
        self.active = i;
        self.put_active(next);
    }

    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|s| s.id == id)
    }

    /// Открывает документ в новой вкладке (или на месте пустой «Без имени»).
    fn add_tab(&mut self, doc: Document) {
        if self.doc.is_pristine() {
            self.put_active(Box::new(Tab { doc, ..Tab::default() }));
            return;
        }
        let current = self.take_active();
        self.tabs[self.active].parked = Some(current);
        self.tabs.push(Slot { id: self.next_tab_id, parked: None });
        self.next_tab_id += 1;
        self.active = self.tabs.len() - 1;
        self.put_active(Box::new(Tab { doc, ..Tab::default() }));
    }

    /// Закрывает вкладку; если в ней есть несохранённое — сначала спрашивает.
    fn close_tab(&mut self, i: usize) {
        self.switch_to(i);
        let id = self.tabs[self.active].id;
        if self.doc.dirty {
            self.pending = Some(After::CloseTab(id));
        } else {
            self.remove_active();
        }
    }

    fn remove_active(&mut self) {
        if self.tabs.len() == 1 {
            // последняя вкладка не исчезает, а становится пустой
            self.put_active(Box::default());
            return;
        }
        self.tabs.remove(self.active);
        self.active = self.active.min(self.tabs.len() - 1);
        let next = self.tabs[self.active].parked.take().expect("у неактивной вкладки есть содержимое");
        self.put_active(next);
    }

    fn tab_infos(&self) -> Vec<TabInfo> {
        self.tabs.iter().map(|s| TabInfo::of(s.parked.as_ref().map_or(&self.doc, |t| &t.doc))).collect()
    }

    // ---------- файлы ----------

    fn run(&mut self, after: After) {
        match after {
            After::Nothing => {}
            After::CloseTab(id) => {
                if self.tab_index(id) == Some(self.active) {
                    self.remove_active();
                }
            }
            After::Quit => {
                // по очереди спрашиваем про каждую вкладку с несохранённым
                let dirty = self.tabs.iter().position(|s| s.parked.as_ref().map_or(self.doc.dirty, |t| t.doc.dirty));
                match dirty {
                    Some(i) => {
                        self.switch_to(i);
                        self.pending = Some(After::Quit);
                    }
                    None => self.allow_close = true,
                }
            }
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        // уже открыт — просто переходим на его вкладку
        let same = |d: &Document| d.path.as_deref().is_some_and(|p| p == path);
        if let Some(i) = self.tabs.iter().position(|s| s.parked.as_ref().map_or(same(&self.doc), |t| same(&t.doc))) {
            return self.switch_to(i);
        }
        match Document::open(&path) {
            Ok(doc) => {
                self.add_tab(doc);
                self.settings.push_recent(&path);
                self.info(tf("Открыт {}", &[&(path.display())]));
            }
            Err(e) => {
                // пропавший файл убираем из недавних
                if !path.exists() {
                    self.settings.recent.retain(|p| *p != path);
                    self.settings.save();
                }
                self.error(tf("Ошибка открытия: {}", &[&t_err(&e)]))
            }
        }
    }

    /// Сохраняет; если пути нет — открывает диалог, а `after` выполнится после выбора файла.
    fn save(&mut self, save_as: bool, after: After) {
        match (&self.doc.path, save_as) {
            (Some(p), false) => {
                let p = p.clone();
                if self.save_to(p) {
                    self.run(after);
                }
            }
            _ => self.jobs.pick_save(self.doc.dir(), after),
        }
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        match self.doc.save_to(&path) {
            Ok(()) => {
                self.settings.push_recent(&path);
                self.textures.clear(); // ключи спрайтов могли стать относительными
                self.info(tf("Сохранено: {}", &[&(path.display())]));
                true
            }
            Err(e) => {
                self.error(tf("Ошибка сохранения: {}", &[&t_err(&e)]));
                false
            }
        }
    }

    fn open_export(&mut self) {
        if self.doc.project.rig.states.is_empty() {
            return self.error(tr("Нет состояний для экспорта"));
        }
        let dir = self.doc.export_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        self.export_dialog = Some(ExportDialog { dir, all: self.doc.state.is_none() });
    }

    fn run_export(&mut self, d: &ExportDialog) {
        if d.dir.trim().is_empty() {
            return self.error(tr("Укажите папку для экспорта"));
        }
        let out = PathBuf::from(d.dir.trim());
        let only = if d.all { None } else { self.doc.state };
        self.doc.set_export_dir(&out);
        let opts = self.doc.export_options(self.trim_padding);
        let dir = self.doc.dir().map(std::path::Path::to_path_buf);
        self.jobs.export(self.doc.project.clone(), dir, out, only, opts);
        self.info(tr("Экспорт…"));
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.export_dialog.take() else { return };
        let (mut go, mut close) = (false, false);
        let state_name = self.doc.current_state().map(|s| s.name.clone());
        let n_states = self.doc.project.rig.states.len();
        egui::Modal::new(egui::Id::unique("export-dialog")).show(ctx, |ui| {
            ui.set_width(460.0);
            widgets::fit_fields(ui);
            ui.label(egui::RichText::new(tr("Экспорт")).font(theme::title()));
            ui.add_space(6.0);
            let p = &mut self.doc.project;
            widgets::row(ui, tr("Формат"), |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(&mut p.export_layout, ExportLayout::SpriteSheet, tr("Лист спрайтов (Sprite Sheet)"))
                        .on_hover_text(tr("Все кадры одной сеткой в один PNG + JSON с размерами"));
                    ui.radio_value(&mut p.export_layout, ExportLayout::Frames, tr("Отдельные кадры (PNG Sequence)"))
                        .on_hover_text(tr("Каждый кадр — отдельный PNG в папке состояния + JSON"));
                });
            });
            widgets::row(ui, tr("Состояния"), |ui| {
                ui.vertical(|ui| {
                    if let Some(name) = &state_name {
                        ui.radio_value(&mut d.all, false, tf("Текущее: {}", &[&name]));
                    } else {
                        ui.add_enabled(false, egui::RadioButton::new(false, tr("Текущее (не выбрано)")));
                        d.all = true;
                    }
                    ui.radio_value(&mut d.all, true, tf("Все ({})", &[&n_states]));
                });
            });
            widgets::row(ui, tr("Область"), |ui| {
                ui.checkbox(&mut p.export_canvas, tr("по холсту"));
                if !p.export_canvas {
                    widgets::int(ui, &mut self.trim_padding, tr("отступ"), " px", 0..=64, 110.0);
                }
            });
            widgets::row(ui, tr("Папка"), |ui| {
                let w = ui.available_width() - 40.0;
                ui.add_sized([w, theme::ROW_H - 2.0], egui::TextEdit::singleline(&mut d.dir).hint_text(tr("путь к папке")));
                if icons::button(ui, icons::FOLDER_OPEN, tr("Выбрать папку…")).clicked() {
                    let start = (!d.dir.is_empty()).then(|| PathBuf::from(&d.dir));
                    self.jobs.pick_export_dir(start.as_deref().or(self.doc.dir()));
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if icons::button_text(ui, icons::EXPORT, tr("Экспортировать")).clicked() {
                    go = true;
                }
                if ui.button(tr("Отмена")).clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.run_export(&d);
        } else if !close && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.export_dialog = Some(d);
        }
    }

    fn handle_job(&mut self, r: JobResult) {
        // диалог запускался из определённой вкладки — результат относится к ней
        if let Some(i) = self.job_tab.take().and_then(|id| self.tab_index(id)) {
            if !matches!(r, JobResult::OpenPicked(_) | JobResult::ExportDone(_)) {
                self.switch_to(i);
            }
        }
        match r {
            JobResult::OpenPicked(Some(p)) => self.open_path(p),
            JobResult::SavePicked(Some(p), after) => {
                if self.save_to(p) {
                    self.run(after);
                }
            }
            JobResult::ImportPicked(paths) if !paths.is_empty() => {
                let n = self.doc.import_sprites(&paths);
                self.info(tf("Импортировано спрайтов: {}", &[&n]));
            }
            JobResult::MaskPicked(Some(path)) => {
                if !self.doc.add_mask(&path) {
                    self.error(tr("Не удалось открыть картинку маски"));
                }
            }
            JobResult::ReplacePicked { part, state, path: Some(path) } => {
                if !self.doc.project.rig.parts.contains_key(part) {
                    return;
                }
                let key = self.doc.sprite_key(&path);
                self.doc.checkpoint();
                match state.filter(|s| *s < self.doc.project.rig.states.len()) {
                    None => self.doc.project.rig.parts[part].sprite = Some(key),
                    Some(si) => self.doc.project.rig.states[si].override_mut(part).sprite = Some(key),
                }
            }
            JobResult::ExportFolderPicked(Some(dir)) => {
                if let Some(d) = &mut self.export_dialog {
                    d.dir = dir.to_string_lossy().into_owned();
                }
            }
            JobResult::ExportDone(Ok((n, out))) => self.info(tf("Экспортировано состояний: {} в {}", &[&n, &(out.display())])),
            JobResult::ExportDone(Err(e)) => self.error(tf("Ошибка экспорта: {}", &[&e])),
            _ => {} // диалог отменён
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
        // Ctrl+Shift+S проверяется раньше Ctrl+S: иначе Shift будет проигнорирован
        if ctx.input_mut(|i| i.consume_shortcut(&SC_SAVE_AS)) {
            self.save(true, After::Nothing);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_SAVE)) {
            self.save(false, After::Nothing);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_QUIT)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_OPEN)) {
            self.jobs.pick_open(self.doc.dir());
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_NEW)) {
            self.add_tab(Document::default());
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_CLOSE_TAB)) {
            self.close_tab(self.active);
        }
        let n = self.tabs.len();
        if ctx.input_mut(|i| i.consume_shortcut(&SC_PREV_TAB)) {
            self.switch_to((self.active + n - 1) % n);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_NEXT_TAB)) {
            self.switch_to((self.active + 1) % n);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_EXPORT)) {
            self.open_export();
        }
        let vs = &mut self.viewport.settings;
        if ctx.input_mut(|i| i.consume_shortcut(&SC_RULERS)) {
            vs.rulers = !vs.rulers;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_SNAP)) {
            vs.snap = !vs.snap;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_GUIDES)) {
            vs.guides = !vs.guides;
        }

        // одиночные клавиши и буфер — только когда не печатаем в поле ввода
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        // Ctrl+C/X/V приходят событиями Copy/Cut/Paste, а не нажатиями клавиш
        let (copy, cut, paste) = ctx.input(|i| {
            i.events.iter().fold((false, false, false), |(c, x, v), e| match e {
                egui::Event::Copy => (true, x, v),
                egui::Event::Cut => (c, true, v),
                egui::Event::Paste(_) | egui::Event::PasteImage(_) => (c, x, true),
                _ => (c, x, v),
            })
        });
        if copy || cut {
            let n = self.doc.copy_keys();
            if n > 0 {
                // Вставка (Ctrl+V) приходит, только если в системном буфере что-то есть
                ctx.copy_text(tf("UKeyAnimate: ключей {}", &[&n]));
                if cut {
                    self.doc.delete_keys();
                }
                self.info(tf("Скопировано ключей: {}", &[&n]));
            }
        }
        if paste {
            let n = self.doc.paste_keys();
            if n > 0 {
                self.info(tf("Вставлено ключей: {} на кадр {}", &[&n, &(self.doc.frame + 1)]));
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_SELECT_ALL)) {
            let all: Vec<_> = self.doc.project.rig.walk_tree().into_iter().map(|(p, _)| p).collect();
            self.doc.select_only(None);
            for id in all {
                self.doc.select_click(id, false, true);
            }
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
        if pressed(Key::End) && self.doc.state.is_some() {
            self.doc.frame = self.doc.length().saturating_sub(1);
        }
        if pressed(Key::K) {
            timeline::add_key(&mut self.doc);
        }
        if pressed(Key::Delete) {
            // в состоянии Del удаляет ключ на текущем кадре, иначе — часть
            if self.doc.state.is_none() || self.doc.delete_keys() == 0 {
                self.doc.delete_selected();
            }
        }
        if pressed(Key::O) {
            self.onion.enabled = !self.onion.enabled;
        }
        if pressed(Key::P) {
            self.preview.open = !self.preview.open;
        }
        if pressed(Key::Escape) {
            self.doc.select_only(None);
            self.doc.key_selection.clear();
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.add(egui::Image::new(egui::include_image!("../assets/app-icon-256.png")).fit_to_exact_size(egui::vec2(18.0, 18.0)));
            ui.add_space(4.0);
            ui.menu_button(tr("Файл"), |ui| {
                ui.set_min_width(MENU_W);
                if menu_item(ui, tr("Новый"), "Ctrl+N").clicked() {
                    self.add_tab(Document::default());
                }
                if menu_item(ui, tr("Открыть…"), "Ctrl+O").clicked() {
                    self.jobs.pick_open(self.doc.dir());
                }
                ui.add_enabled_ui(!self.settings.recent.is_empty(), |ui| {
                    ui.menu_button(tr("Недавние файлы"), |ui| self.recent_menu(ui));
                });
                if menu_item(ui, tr("Закрыть вкладку"), "Ctrl+W").clicked() {
                    self.close_tab(self.active);
                }
                ui.separator();
                if menu_item(ui, tr("Сохранить"), "Ctrl+S").clicked() {
                    self.save(false, After::Nothing);
                }
                if menu_item(ui, tr("Сохранить как…"), "Ctrl+Shift+S").clicked() {
                    self.save(true, After::Nothing);
                }
                ui.separator();
                if menu_item(ui, tr("Импорт спрайтов…"), "").clicked() {
                    self.jobs.pick_import(self.doc.dir());
                }
                if menu_item(ui, tr("Перезагрузить изображения"), "").on_hover_text(tr("После правки PNG во внешнем редакторе")).clicked()
                {
                    self.textures.clear();
                }
                ui.separator();
                if menu_item(ui, tr("Экспорт…"), "Ctrl+E").clicked() {
                    self.open_export();
                }
                ui.separator();
                if menu_item(ui, tr("Выход"), "Ctrl+Q").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button(tr("Правка"), |ui| {
                ui.set_min_width(MENU_W);
                if menu_item_if(ui, self.doc.history.can_undo(), tr("Отменить"), "Ctrl+Z").clicked() {
                    self.doc.undo();
                }
                if menu_item_if(ui, self.doc.history.can_redo(), tr("Повторить"), "Ctrl+Shift+Z").clicked() {
                    self.doc.redo();
                }
                ui.separator();
                let has_keys = self.doc.state.is_some();
                if menu_item_if(ui, has_keys, tr("Копировать ключи"), "Ctrl+C").clicked() {
                    let n = self.doc.copy_keys();
                    self.info(tf("Скопировано ключей: {}", &[&n]));
                }
                if menu_item_if(ui, has_keys, tr("Вырезать ключи"), "Ctrl+X").clicked() && self.doc.copy_keys() > 0 {
                    self.doc.delete_keys();
                }
                if menu_item_if(ui, has_keys && self.doc.has_key_clipboard(), tr("Вставить ключи на бегунок"), "Ctrl+V").clicked() {
                    self.doc.paste_keys();
                }
                ui.separator();
                if menu_item(ui, tr("Выделить все слои"), "Ctrl+A").clicked() {
                    let all: Vec<_> = self.doc.project.rig.walk_tree().into_iter().map(|(p, _)| p).collect();
                    self.doc.select_only(None);
                    for id in all {
                        self.doc.select_click(id, false, true);
                    }
                }
                if menu_item(ui, tr("Снять выделение"), "Esc").on_hover_text(tr("Покажет настройки проекта и холста")).clicked()
                {
                    self.doc.select_only(None);
                    self.doc.key_selection.clear();
                }
            });
            ui.menu_button(tr("Вид"), |ui| {
                ui.set_min_width(MENU_W);
                if menu_row(ui, true, Mark::Space, tr("Сбросить камеру"), "").clicked() {
                    self.viewport.reset_camera();
                }
                ui.separator();
                menu_check(ui, &mut self.onion.enabled, "Onion skin", "O");
                menu_check(ui, &mut self.preview.open, tr("Предпросмотр"), "P");
                ui.separator();
                let s = &mut self.viewport.settings;
                menu_check(ui, &mut s.rulers, tr("Линейки"), "Ctrl+R");
                menu_check(ui, &mut s.guides, tr("Направляющие"), "Ctrl+;");
                menu_check(ui, &mut s.lock_guides, tr("Закрепить направляющие"), "");
                menu_check(ui, &mut s.snap, tr("Привязка"), "Ctrl+Shift+;")
                    .on_hover_text(tr("К направляющим, краям и центру холста, точке 0,0. Alt при перетаскивании — временно без привязки"));
                ui.separator();
                if menu_row(ui, true, Mark::Space, tr("Удалить все направляющие"), "").clicked() {
                    self.doc.project.guides = Default::default();
                    self.doc.touch();
                }
            });
            ui.menu_button(tr("Настройки"), |ui| {
                ui.set_min_width(MENU_W);
                ui.menu_button(tr("Масштаб интерфейса"), |ui| {
                    ui.set_min_width(MENU_W * 0.7);
                    let cur = ui.ctx().zoom_factor();
                    for s in UI_SCALES {
                        let hint = if s == 1.0 { "Ctrl+0" } else { "" };
                        if menu_row(ui, true, Mark::Radio((cur - s).abs() < 0.01), &format!("{:.0} %", s * 100.0), hint).clicked() {
                            ui.ctx().set_zoom_factor(s);
                        }
                    }
                    ui.separator();
                    // egui сам обрабатывает эти сочетания; здесь — подсказка
                    menu_row(ui, false, Mark::Space, tr("Крупнее"), "Ctrl+=");
                    menu_row(ui, false, Mark::Space, tr("Мельче"), "Ctrl+−");
                });
                ui.menu_button(tr("Тема"), |ui| {
                    ui.set_min_width(MENU_W * 0.7);
                    for (kind, name) in [(ThemeKind::Dark, tr("Тёмная")), (ThemeKind::Light, tr("Светлая"))] {
                        if menu_row(ui, true, Mark::Radio(self.settings.theme == kind), name, "").clicked() {
                            self.settings.theme = kind;
                            self.settings.save();
                            theme::apply(ui.ctx(), kind == ThemeKind::Light);
                        }
                    }
                });
                // названия языков не переводятся: каждый ищет свой
                ui.menu_button("Язык / Language", |ui| {
                    ui.set_min_width(MENU_W * 0.7);
                    for (lang, name) in [(Lang::Ru, "Русский"), (Lang::En, "English")] {
                        if menu_row(ui, true, Mark::Radio(self.settings.language == lang), name, "").clicked() {
                            self.settings.language = lang;
                            self.settings.save();
                            crate::i18n::set(lang);
                        }
                    }
                });
                ui.separator();
                let r = menu_check(ui, &mut self.settings.tablet_x11, tr("Графический планшет (XWayland)"), "")
                    .on_hover_text(tr("Под Wayland перо работает только через XWayland. Изменение вступит в силу после перезапуска"));
                if r.changed() {
                    self.settings.save();
                    self.info(tr("Режим планшета изменится после перезапуска"));
                }
            });

            ui.menu_button(tr("Справка"), |ui| {
                ui.set_min_width(MENU_W);
                if menu_item(ui, tr("О программе…"), "").clicked() {
                    self.about.open = true;
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.jobs.busy {
                    ui.spinner();
                }
                if let Some((msg, err)) = &self.status {
                    let color = if *err { ui.visuals().error_fg_color } else { ui.visuals().weak_text_color() };
                    ui.label(egui::RichText::new(msg).color(color));
                }
            });
        });
    }

    /// Подменю «Недавние файлы»: имя слева, папка справа.
    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(MENU_W * 1.4);
        let mut open = None;
        for p in &self.settings.recent {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
            // длинную папку сокращаем с начала: важнее её конец
            let dir = match dir.char_indices().rev().nth(39) {
                Some((i, _)) => format!("…{}", &dir[i..]),
                None => dir,
            };
            if menu_item(ui, &name, &dir).on_hover_text(p.display().to_string()).clicked() {
                open = Some(p.clone());
            }
        }
        ui.separator();
        if menu_item(ui, tr("Очистить список"), "").clicked() {
            self.settings.recent.clear();
            self.settings.save();
        }
        if let Some(p) = open {
            self.open_path(p);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        enum Choice {
            Save,
            Discard,
            Cancel,
        }
        let Some(after) = self.pending.clone() else { return };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.heading(tr("Есть несохранённые изменения"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (c, label) in [(Choice::Save, tr("Сохранить")), (Choice::Discard, tr("Не сохранять")), (Choice::Cancel, tr("Отмена"))]
                {
                    if ui.button(label).clicked() {
                        choice = Some(c);
                    }
                }
            });
        });
        let Some(choice) = choice else { return };
        self.pending = None;
        match choice {
            Choice::Save => self.save(false, after),
            Choice::Discard => {
                self.doc.dirty = false;
                self.run(after);
            }
            Choice::Cancel => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        while let Some(r) = self.jobs.poll() {
            self.handle_job(r);
        }

        // закрытие окна: про каждую вкладку с несохранённым спросим по очереди
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.pending.is_none() {
                self.run(After::Quit);
            }
        }

        self.shortcuts(&ctx);
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        if self.doc.tick(dt) {
            ctx.request_repaint();
        }

        let bar = egui::Frame::new().fill(theme::p().bg).inner_margin(egui::Margin::symmetric(8, 4));
        egui::Panel::top("menu").frame(bar).show(ui, |ui| self.menu(ui));
        let strip = egui::Frame::new().fill(theme::p().bg).inner_margin(egui::Margin { left: 8, right: 8, top: 2, bottom: 0 });
        let infos = self.tab_infos();
        let tab_action = egui::Panel::top("tabs").frame(strip).show(ui, |ui| tabs::bar(ui, &infos, self.active)).inner;
        match tab_action {
            Some(TabAction::Select(i)) => self.switch_to(i),
            Some(TabAction::Close(i)) => self.close_tab(i),
            Some(TabAction::New) => self.add_tab(Document::default()),
            None => {}
        }

        let side = egui::Frame::new().fill(theme::p().panel).inner_margin(egui::Margin { left: 10, right: 10, top: 0, bottom: 8 });

        egui::Panel::left("hierarchy").frame(side).resizable(true).default_size(SIDE_W + 20.0).min_size(220.0).show(ui, |ui| {
            widgets::panel_header(ui, tr("Сцена"));
            states::ui(ui, &mut self.doc);
        });

        let mut i_action = None;
        // ширина задаётся панелью, а не содержимым: она не «скачет» при смене выделения
        egui::Panel::right("inspector").frame(side).resizable(true).default_size(SIDE_W + 60.0).min_size(280.0).show(ui, |ui| {
            widgets::panel_header(ui, tr("Свойства"));
            egui::Panel::bottom("project-settings")
                .frame(egui::Frame::new().fill(theme::p().panel).inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: 0 }))
                .resizable(false)
                .show(ui, |ui| inspector::project_panel(ui, &mut self.doc));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // содержимое не должно расширять панель
                ui.set_width(ui.available_width());
                ui.set_max_width(ui.available_width());
                i_action = inspector::ui(ui, &mut self.doc, &mut self.textures, &mut self.viewport.settings, &mut self.inspector);
            });
        });

        let mut t_action = None;
        let bottom = egui::Frame::new().fill(theme::p().panel).inner_margin(egui::Margin { left: 10, right: 10, top: 0, bottom: 6 });
        egui::Panel::bottom("timeline").frame(bottom).resizable(true).default_size(300.0).min_size(140.0).show(ui, |ui| {
            ui.add_space(4.0);
            t_action = self.timeline.ui(ui, &mut self.doc, &mut self.textures, &mut self.onion, &mut self.preview.open);
        });

        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.viewport.pen = self.tablet.pen_active();
            self.viewport.ui(ui, &mut self.doc, &mut self.textures, &self.onion);
        });

        if let Some(TimelineAction::NewMask) = t_action {
            self.jobs.pick_mask(self.doc.dir());
        }
        if let Some(TimelineAction::ImportSprites) = t_action {
            self.jobs.pick_import(self.doc.dir());
        }
        if let Some(InspectorAction::ReplaceSprite(id)) = i_action {
            self.jobs.pick_replace(self.doc.dir(), id, self.doc.state);
        }

        self.preview.ui(&ctx, &self.doc, &mut self.textures);
        self.confirm_dialog(&ctx);
        self.export_window(&ctx);
        self.about.window(&ctx);
        if let Some(v) = self.about.take_announcement() {
            self.info(tf("Доступна версия {}", &[&v]));
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // запомнить, из какой вкладки открыт фоновый диалог
        if self.jobs.busy && self.job_tab.is_none() {
            self.job_tab = Some(self.tabs[self.active].id);
        }

        // масштаб интерфейса меняется и из меню, и горячими клавишами egui — сохраняем любое изменение
        let zoom = ctx.zoom_factor();
        if (zoom - self.settings.ui_scale).abs() > 0.001 {
            self.settings.ui_scale = zoom;
            self.settings.save();
        }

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
