use std::path::PathBuf;

use egui::Key;

use crate::document::Document;
use crate::i18n::{t_err, tf, tr};
use crate::jobs::{After, JobResult, Jobs};
use crate::panels::inspector::{self, InspectorAction, InspectorState};
use crate::panels::states;
use crate::panels::timeline::{self, Timeline, TimelineAction};
use crate::panels::viewport::{Onion, Viewport};
use crate::preview::Preview;
use crate::settings::{Lang, PanelState, Panels, Settings, ThemeKind, UI_SCALES};
use crate::tabs::{self, Slot, Tab, TabAction, TabInfo};
use crate::textures::{used_sprites, TextureCache};
use crate::widgets::menu::{self, Mark, MENU_W};
use uare_ui::about::{About, AppInfo};
use uare_ui::shortcuts::{self as sc, Shortcut};
use uare_ui::start::{Group, Preset, StartAction, StartScreen, StartView};

/// Что показывает «О программе»; `version.json` публикует CI рядом с Flatpak-репозиторием.
const ABOUT: AppInfo = AppInfo { name: "UKeyAnimate", version: env!("CARGO_PKG_VERSION"), version_url: "https://ugeenalex.github.io/ukeyanimate/version.json" };

/// Свои пресеты UKeyAnimate на стартовом экране — перед общими.
const START_GROUPS: &[Group] = &[Group {
    ru: "Игры",
    en: "Games",
    presets: &[
        Preset { ru: "Тайл", en: "Tile", width: 64, height: 64 },
        Preset { ru: "Спрайт", en: "Sprite", width: 128, height: 128 },
        Preset { ru: "Персонаж", en: "Character", width: 256, height: 256 },
        Preset { ru: "Высокий", en: "Tall", width: 256, height: 512 },
        Preset { ru: "Крупный спрайт", en: "Large sprite", width: 512, height: 512 },
        Preset { ru: "Босс", en: "Boss", width: 1024, height: 1024 },
    ],
}];

/// Шаг масштаба холста с клавиатуры и из меню.
const ZOOM_STEP: f32 = 1.25;
use crate::{theme, widgets};
use ukey_core::export::ExportLayout;

/// Параметры окна экспорта, не хранящиеся в проекте.
struct ExportDialog {
    dir: String,
    /// Все состояния или только текущее.
    all: bool,
    /// Что будет записано — рисуется в фоне при каждой смене настроек.
    preview: uare_ui::export::Preview,
}

/// Ширина всплывающего раздела у полосы слева от «Свойств».
const DOCK_POPOVER_W: f32 = 340.0;
/// Самая узкая панель «Свойств».
const RIGHT_MIN: f32 = 380.0;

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
    /// Размер плавающей панели изменён перетаскиванием и ещё не записан в настройки.
    panels_dirty: bool,
    /// Открытый раздел полосы слева от «Свойств» (изгиб, выравнивание, привязка, проект).
    dock_open: Option<usize>,
    jobs: Jobs,
    trim_padding: u32,
    /// Прошлый экспорт был «Все состояния»: его повторяет Ctrl+Shift+E.
    last_export_all: Option<bool>,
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
    tablet: uare_ui::tablet::Tablet,
    /// Стартовый экран: размер нового файла и недавние файлы. `None` — работа с вкладками.
    start: Option<StartScreen>,
    /// Единственная вкладка — заглушка под стартовым экраном (запуск или закрыта последняя);
    /// её заменит первый созданный или открытый файл.
    blank: bool,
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
            panels_dirty: false,
            dock_open: None,
            jobs: Jobs::new(cc.egui_ctx.clone()),
            trim_padding: 2,
            last_export_all: None,
            export_dialog: None,
            status: None,
            pending: None,
            allow_close: false,
            seen_revision: 0,
            last_title: String::new(),
            about: About::new(&cc.egui_ctx, ABOUT),
            tablet: uare_ui::tablet::Tablet::start(cc),
            start: None,
            blank: false,
        };
        // первый открытый файл встанет на место заглушки
        app.blank = true;
        for p in open {
            app.open_path(p);
        }
        // без файлов (или ни один не открылся) — стартовый экран
        if app.blank {
            app.open_start();
        }
        app
    }

    // ---------- стартовый экран ----------

    fn open_start(&mut self) {
        let [w, h] = self.settings.new_size;
        self.start = Some(StartScreen::new(w, h));
    }

    /// Есть ли настоящие вкладки, к которым можно вернуться со стартового экрана.
    fn has_work(&self) -> bool {
        !self.blank
    }

    fn start_screen(&mut self, ui: &mut egui::Ui) {
        let Some(start) = self.start.as_mut() else { return };
        let view = StartView {
            app_name: "UKeyAnimate",
            icon: egui::include_image!("../assets/app-icon-256.png"),
            groups: START_GROUPS,
            recent: &self.settings.recent,
            can_close: !self.blank,
        };
        let Some(action) = start.show(ui, &view) else { return };
        match action {
            StartAction::Create { width, height } => {
                let mut doc = Document::default();
                // начало координат — центр низа холста, как у холста по умолчанию (ноги персонажа)
                doc.project.canvas = ukey_core::project::Canvas { width, height, origin: glam::Vec2::new(width as f32 * 0.5, height as f32 * 0.875) };
                self.add_tab(doc);
                self.viewport.fit = true;
                self.settings.new_size = [width, height];
                self.settings.save();
                self.start = None;
                self.info(tf("Новый файл {} × {}", &[&width, &height]));
            }
            StartAction::Open(p) => self.open_path(p),
            StartAction::Browse => self.jobs.pick_open(self.doc.dir()),
            StartAction::ClearRecent => {
                self.settings.recent.clear();
                self.settings.save();
            }
            StartAction::Close => self.start = None,
        }
    }

    /// Файлы, брошенные на окно: `.ukey` открываются вкладками, картинки, PSD и SVG —
    /// импортируются в текущий проект.
    fn handle_drop(&mut self, ctx: &egui::Context) {
        uare_ui::import::drop_overlay(ctx, tr("Отпустите, чтобы импортировать"));
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() {
            return;
        }
        let (projects, rest): (Vec<PathBuf>, Vec<PathBuf>) =
            dropped.into_iter().partition(|p| uare_ui::import::extension(p).as_deref() == Some(ukey_core::project::EXTENSION));
        for p in projects {
            self.open_path(p);
        }
        let files: Vec<PathBuf> = rest.into_iter().filter(|p| uare_ui::import::is_supported(p)).collect();
        if !files.is_empty() {
            if self.start.is_some() {
                self.error(tr("Создайте или откройте проект, чтобы импортировать файлы"));
            } else {
                self.import(&files);
            }
        }
    }

    /// Импорт файлов в текущий проект с итогом в строке состояния.
    fn import(&mut self, paths: &[PathBuf]) {
        let (n, errors) = self.doc.import_files(paths);
        match errors.first() {
            None => self.info(tf("Импортировано частей: {}", &[&n])),
            Some((path, e)) => {
                let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                self.error(tf("Не удалось импортировать {}: {}", &[&name, &tr(e.message())]));
            }
        }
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
        if self.blank {
            self.blank = false;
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
            // последняя вкладка не исчезает, а становится пустой — и показывается стартовый экран
            self.put_active(Box::default());
            self.blank = true;
            self.open_start();
            return;
        }
        self.tabs.remove(self.active);
        self.active = self.active.min(self.tabs.len() - 1);
        let next = self.tabs[self.active].parked.take().expect("у неактивной вкладки есть содержимое");
        self.put_active(next);
    }

    fn tab_infos(&self) -> Vec<TabInfo> {
        self.tabs.iter().map(|s| tabs::info(s.parked.as_ref().map_or(&self.doc, |t| &t.doc))).collect()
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
            self.start = None;
            return self.switch_to(i);
        }
        match Document::open(&path) {
            Ok(doc) => {
                self.add_tab(doc);
                self.start = None;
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
        let all = self.last_export_all.unwrap_or(false) || self.doc.state.is_none();
        self.export_dialog = Some(ExportDialog { dir, all, preview: uare_ui::export::Preview::default() });
    }

    /// Ctrl+Shift+E: экспорт с прошлыми настройками в прошлую папку; если её нет — окно.
    fn export_again(&mut self) {
        let dir = self.doc.project.export_dir.as_ref().and(self.doc.export_dir());
        let all = self.last_export_all.unwrap_or(self.doc.state.is_none()) || self.doc.state.is_none();
        match dir {
            Some(dir) if !self.doc.project.rig.states.is_empty() => self.run_export(&dir.to_string_lossy(), all),
            _ => self.open_export(),
        }
    }

    fn run_export(&mut self, dir: &str, all: bool) {
        if dir.trim().is_empty() {
            return self.error(tr("Укажите папку для экспорта"));
        }
        let out = PathBuf::from(dir.trim());
        self.last_export_all = Some(all);
        let only = if all { None } else { self.doc.state };
        self.doc.set_export_dir(&out);
        let opts = self.doc.export_options(self.trim_padding);
        let dir = self.doc.dir().map(std::path::Path::to_path_buf);
        self.jobs.export(self.doc.project.clone(), dir, out, only, opts);
        self.info(tr("Экспорт…"));
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.export_dialog.take() else { return };
        let state_name = self.doc.current_state().map(|s| s.name.clone());
        let n_states = self.doc.project.rig.states.len();
        if state_name.is_none() {
            d.all = true;
        }
        self.request_export_preview(&mut d);
        // вкладки — раскладка результата; у каждой свои подсказки, общие настройки состояний и области
        let tabs = [uare_ui::export::Tab { label: tr("Лист спрайтов"), enabled: true }, uare_ui::export::Tab { label: tr("Кадры PNG"), enabled: true }];
        let mut tab = usize::from(self.doc.project.export_layout == ExportLayout::Frames);
        let mut preview = std::mem::take(&mut d.preview);
        let action = uare_ui::export::window(ctx, &tabs, &mut tab, &mut d.dir, uare_ui::export::Dest::Folder, &mut preview, |ui, tab| {
            widgets::fit_fields(ui);
            let hint = if tab == 0 {
                tr("Все кадры состояния одной сеткой в один PNG + JSON с размерами")
            } else {
                tr("Каждый кадр — отдельный PNG в папке состояния + JSON")
            };
            // что делает вкладка — в «?», не строкой
            // строка фиксированной высоты: `with_layout` в окне занимал бы всю высоту экрана
            let row = egui::vec2(ui.available_width(), 22.0);
            ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| widgets::help(ui, hint));
            let p = &mut self.doc.project;
            widgets::row(ui, tr("Состояния"), |ui| {
                let current = match &state_name {
                    Some(name) => tf("Текущее: {}", &[&name]),
                    None => tr("Текущее (не выбрано)").to_owned(),
                };
                let all = tf("Все ({})", &[&n_states]);
                widgets::segmented_with(ui, &mut d.all, &[(false, &current, state_name.is_some()), (true, &all, true)]);
            });
            widgets::row(ui, tr("Область"), |ui| {
                ui.add(widgets::Switch::new(&mut p.export_canvas, tr("по холсту")));
            });
            if !p.export_canvas {
                widgets::row(ui, tr("Отступ"), |ui| {
                    widgets::int(ui, &mut self.trim_padding, "", " px", 0..=64, 90.0);
                });
            }
            ui.add_space(4.0);
            let states = if d.all { n_states } else { 1 };
            let files = if tab == 0 {
                tf("Будет записано: {} PNG + {} JSON", &[&states, &states])
            } else {
                tf("Будет записано: папок с кадрами {} + {} JSON", &[&states, &states])
            };
            ui.label(egui::RichText::new(files).color(theme::p().text_weak));
        });
        d.preview = preview;
        let layout = if tab == 0 { ExportLayout::SpriteSheet } else { ExportLayout::Frames };
        self.doc.project.export_layout = layout;
        match action {
            Some(uare_ui::export::Action::Export) => self.run_export(&d.dir.clone(), d.all),
            Some(uare_ui::export::Action::Cancel) => {}
            Some(uare_ui::export::Action::Browse) => {
                let start = (!d.dir.is_empty()).then(|| PathBuf::from(&d.dir));
                self.jobs.pick_export_dir(start.as_deref().or(self.doc.dir()));
                self.export_dialog = Some(d);
            }
            None => self.export_dialog = Some(d),
        }
    }

    /// Предпросмотр по текущим настройкам окна; тот же набор настроек повторно не рисуется.
    fn request_export_preview(&mut self, d: &mut ExportDialog) {
        let only = if d.all { None } else { self.doc.state };
        let p = &self.doc.project;
        let c = p.canvas;
        let key = uare_ui::export::key(&(
            self.doc.edits,
            only,
            p.export_layout,
            p.export_canvas,
            self.trim_padding,
            [c.width, c.height, c.origin.x.to_bits(), c.origin.y.to_bits()],
        ));
        let opts = self.doc.export_options(self.trim_padding);
        let (doc, textures) = (&self.doc, &mut self.textures);
        d.preview.request(key, || {
            let project = doc.project.clone();
            let lib = textures.cpu_lib(doc.dir(), used_sprites(&project.rig)).clone();
            Box::new(move || crate::document::export_preview(&project, &lib, only, &opts))
        });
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
            JobResult::ImportPicked(paths) if !paths.is_empty() => self.import(&paths),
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
        // общая таблица сочетаний UKeyAnimate и UDrawThis; модификаторы сравниваются точно
        let on = |s: &Shortcut| s.pressed(ctx);
        if self.start.is_some() {
            // стартовый экран: только файлы и выход, документа под ним нет
            if on(&sc::QUIT) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if on(&sc::OPEN) {
                self.jobs.pick_open(self.doc.dir());
            }
            return;
        }
        if on(&sc::REDO) || on(&sc::REDO_ALT) {
            self.doc.redo();
        }
        if on(&sc::UNDO) {
            self.doc.undo();
        }
        if on(&sc::SAVE_AS) {
            self.save(true, After::Nothing);
        }
        if on(&sc::SAVE) {
            self.save(false, After::Nothing);
        }
        if on(&sc::QUIT) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if on(&sc::OPEN) {
            self.jobs.pick_open(self.doc.dir());
        }
        if on(&sc::NEW) {
            self.open_start();
        }
        if on(&sc::CLOSE_TAB) {
            self.close_tab(self.active);
        }
        let n = self.tabs.len();
        if on(&sc::PREV_TAB) {
            self.switch_to((self.active + n - 1) % n);
        }
        if on(&sc::NEXT_TAB) {
            self.switch_to((self.active + 1) % n);
        }
        if on(&sc::EXPORT) {
            self.open_export();
        }
        if on(&sc::EXPORT_AGAIN) {
            self.export_again();
        }
        // масштаб холста (не интерфейса)
        if on(&sc::ZOOM_IN) || on(&sc::ZOOM_IN_ALT) {
            self.viewport.zoom_by(ZOOM_STEP);
        }
        if on(&sc::ZOOM_OUT) {
            self.viewport.zoom_by(1.0 / ZOOM_STEP);
        }
        if on(&sc::ZOOM_100) {
            self.viewport.zoom_100();
        }
        if on(&sc::ZOOM_FIT) {
            self.viewport.fit = true;
        }
        let vs = &mut self.viewport.settings;
        if on(&sc::RULERS) {
            vs.rulers = !vs.rulers;
        }
        if on(&sc::SNAP) {
            vs.snap = !vs.snap;
        }
        if on(&sc::GUIDES) {
            vs.guides = !vs.guides;
        }

        if sc::IMPORT.pressed(ctx) && self.start.is_none() {
            self.jobs.pick_import(self.doc.dir());
        }

        // одиночные клавиши и буфер — только когда не печатаем в поле ввода
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        // картинка из буфера (скриншот, «Копировать изображение») — новой частью
        let pasted = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::PasteImage(img) => Some(uare_ui::import::pasted_image(img)),
                _ => None,
            })
        });
        if let Some(img) = pasted.filter(|_| self.start.is_none()) {
            match self.doc.import_clipboard_image(&img) {
                Ok(()) => self.info(tr("Картинка вставлена новой частью")),
                Err(e) => self.error(tf("Не удалось вставить картинку: {}", &[&tr(e.message())])),
            }
        }
        // Ctrl+C/X/V приходят событиями Copy/Cut/Paste, а не нажатиями клавиш
        let (copy, cut, paste) = ctx.input(|i| {
            i.events.iter().fold((false, false, false), |(c, x, v), e| match e {
                egui::Event::Copy => (true, x, v),
                egui::Event::Cut => (c, true, v),
                egui::Event::Paste(_) => (c, x, true),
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
        if sc::SELECT_ALL.pressed(ctx) {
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
        let work = self.start.is_none();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.add(egui::Image::new(egui::include_image!("../assets/app-icon-256.png")).fit_to_exact_size(egui::vec2(18.0, 18.0)));
            ui.add_space(4.0);
            ui.menu_button(tr("Файл"), |ui| {
                ui.set_min_width(MENU_W);
                if menu::item(ui, tr("Новый…"), "Ctrl+N").clicked() {
                    self.open_start();
                }
                if menu::item(ui, tr("Открыть…"), "Ctrl+O").clicked() {
                    self.jobs.pick_open(self.doc.dir());
                }
                ui.add_enabled_ui(!self.settings.recent.is_empty(), |ui| {
                    ui.menu_button(tr("Недавние файлы"), |ui| self.recent_menu(ui));
                });
                // на стартовом экране документа нет — команды над ним недоступны
                ui.add_enabled_ui(work, |ui| {
                    // во вложенном ui пункты меню иначе берут ширину по своему тексту
                    ui.set_min_width(MENU_W);
                    if menu::item(ui, tr("Закрыть вкладку"), "Ctrl+W").clicked() {
                        self.close_tab(self.active);
                    }
                    ui.separator();
                    if menu::item(ui, tr("Сохранить"), "Ctrl+S").clicked() {
                        self.save(false, After::Nothing);
                    }
                    if menu::item(ui, tr("Сохранить как…"), "Ctrl+Shift+S").clicked() {
                        self.save(true, After::Nothing);
                    }
                    ui.separator();
                    if menu::action(ui, true, tr("Импорт…"), &sc::IMPORT).clicked() {
                        self.jobs.pick_import(self.doc.dir());
                    }
                    if menu::item(ui, tr("Перезагрузить изображения"), "").on_hover_text(tr("После правки PNG во внешнем редакторе")).clicked()
                    {
                        self.textures.clear();
                    }
                    ui.separator();
                    if menu::action(ui, true, tr("Экспорт…"), &sc::EXPORT).clicked() {
                        self.open_export();
                    }
                    if menu::action(ui, true, tr("Повторить экспорт"), &sc::EXPORT_AGAIN).clicked() {
                        self.export_again();
                    }
                });
                ui.separator();
                if menu::item(ui, tr("Выход"), "Ctrl+Q").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.add_enabled_ui(work, |ui| {
                ui.menu_button(tr("Правка"), |ui| {
                    ui.set_min_width(MENU_W);
                    if menu::item_if(ui, self.doc.history.can_undo(), tr("Отменить"), "Ctrl+Z").clicked() {
                        self.doc.undo();
                    }
                    if menu::item_if(ui, self.doc.history.can_redo(), tr("Повторить"), "Ctrl+Shift+Z").clicked() {
                        self.doc.redo();
                    }
                    ui.separator();
                    let has_keys = self.doc.state.is_some();
                    if menu::item_if(ui, has_keys, tr("Копировать ключи"), "Ctrl+C").clicked() {
                        let n = self.doc.copy_keys();
                        self.info(tf("Скопировано ключей: {}", &[&n]));
                    }
                    if menu::item_if(ui, has_keys, tr("Вырезать ключи"), "Ctrl+X").clicked() && self.doc.copy_keys() > 0 {
                        self.doc.delete_keys();
                    }
                    if menu::item_if(ui, has_keys && self.doc.has_key_clipboard(), tr("Вставить ключи на бегунок"), "Ctrl+V").clicked() {
                        self.doc.paste_keys();
                    }
                    ui.separator();
                    if menu::item(ui, tr("Выделить все слои"), "Ctrl+A").clicked() {
                        let all: Vec<_> = self.doc.project.rig.walk_tree().into_iter().map(|(p, _)| p).collect();
                        self.doc.select_only(None);
                        for id in all {
                            self.doc.select_click(id, false, true);
                        }
                    }
                    if menu::item(ui, tr("Снять выделение"), "Esc").on_hover_text(tr("Покажет настройки проекта и холста")).clicked()
                    {
                        self.doc.select_only(None);
                        self.doc.key_selection.clear();
                    }
                })
            });
            ui.add_enabled_ui(work, |ui| {
                ui.menu_button(tr("Вид"), |ui| {
                    ui.set_min_width(MENU_W);
                    if menu::row(ui, true, Mark::Space, tr("Приблизить"), &sc::ZOOM_IN.label()).clicked() {
                        self.viewport.zoom_by(ZOOM_STEP);
                    }
                    if menu::row(ui, true, Mark::Space, tr("Отдалить"), &sc::ZOOM_OUT.label()).clicked() {
                        self.viewport.zoom_by(1.0 / ZOOM_STEP);
                    }
                    if menu::row(ui, true, Mark::Space, "100 %", &sc::ZOOM_100.label()).clicked() {
                        self.viewport.zoom_100();
                    }
                    if menu::row(ui, true, Mark::Space, tr("Вписать холст"), &sc::ZOOM_FIT.label()).clicked() {
                        self.viewport.fit = true;
                    }
                    ui.separator();
                    menu::check(ui, &mut self.onion.enabled, "Onion skin", "O");
                    menu::check(ui, &mut self.preview.open, tr("Предпросмотр"), "P");
                    ui.separator();
                    let s = &mut self.viewport.settings;
                    menu::check(ui, &mut s.rulers, tr("Линейки"), "Ctrl+R");
                    menu::check(ui, &mut s.guides, tr("Направляющие"), "Ctrl+;");
                    menu::check(ui, &mut s.lock_guides, tr("Закрепить направляющие"), "");
                    menu::check(ui, &mut s.snap, tr("Привязка"), "Ctrl+Shift+;")
                        .on_hover_text(tr("Что именно притягивает — в разделе «Привязка» панели «Свойства». Alt при перетаскивании — временно без привязки"));
                    ui.separator();
                    if menu::row(ui, true, Mark::Space, tr("Удалить все направляющие"), "").clicked() {
                        self.doc.project.guides = Default::default();
                        self.doc.touch();
                    }
                })
            });
            ui.menu_button(tr("Настройки"), |ui| {
                ui.set_min_width(MENU_W);
                ui.menu_button(tr("Масштаб интерфейса"), |ui| {
                    ui.set_min_width(MENU_W * 0.7);
                    let cur = ui.ctx().zoom_factor();
                    // только отсюда: Ctrl+0 / Ctrl+± масштабируют холст
                    for s in UI_SCALES {
                        if menu::row(ui, true, Mark::Radio((cur - s).abs() < 0.01), &format!("{:.0} %", s * 100.0), "").clicked() {
                            ui.ctx().set_zoom_factor(s);
                        }
                    }
                });
                ui.menu_button(tr("Тема"), |ui| {
                    ui.set_min_width(MENU_W * 0.7);
                    for (kind, name) in [(ThemeKind::Dark, tr("Тёмная")), (ThemeKind::Light, tr("Светлая"))] {
                        if menu::row(ui, true, Mark::Radio(self.settings.theme == kind), name, "").clicked() {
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
                        if menu::row(ui, true, Mark::Radio(self.settings.language == lang), name, "").clicked() {
                            self.settings.language = lang;
                            self.settings.save();
                            crate::i18n::set(lang);
                        }
                    }
                });
                ui.separator();
                let r = menu::check(ui, &mut self.settings.tablet_x11, tr("Графический планшет (XWayland)"), "")
                    .on_hover_text(tr("Под Wayland перо работает только через XWayland. Изменение вступит в силу после перезапуска"));
                if r.changed() {
                    self.settings.save();
                    self.info(tr("Режим планшета изменится после перезапуска"));
                }
            });

            ui.menu_button(tr("Справка"), |ui| {
                ui.set_min_width(MENU_W);
                if menu::item(ui, tr("О программе…"), "").clicked() {
                    self.about.open = true;
                }
            });
        });
    }

    /// Строка состояния внизу окна, как в UDrawThis: слева сообщение, справа координаты курсора и масштаб.
    fn status_bar(&self, ui: &mut egui::Ui) {
        let weak = theme::p().text_weak;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // масштаб и координаты — только когда виден холст
            if self.start.is_none() {
                ui.label(egui::RichText::new(format!("{:.0} %", self.viewport.zoom() * 100.0)).color(weak)).on_hover_text(tr("Масштаб холста"));
                if let Some(p) = self.viewport.cursor {
                    ui.label(egui::RichText::new(format!("X {:.0}  Y {:.0}", p.x, p.y)).color(weak).monospace());
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if self.jobs.busy {
                    ui.spinner();
                }
                if let Some((msg, err)) = &self.status {
                    let color = if *err { ui.visuals().error_fg_color } else { weak };
                    ui.add(egui::Label::new(egui::RichText::new(msg).color(color)).truncate());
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
            if menu::item(ui, &name, &dir).on_hover_text(p.display().to_string()).clicked() {
                open = Some(p.clone());
            }
        }
        ui.separator();
        if menu::item(ui, tr("Очистить список"), "").clicked() {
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

    /// Окна поверх всего, сохранение масштаба и заголовок окна — общие для стартового экрана и работы.
    fn finish_frame(&mut self, ctx: &egui::Context) {
        self.confirm_dialog(ctx);
        self.export_window(ctx);
        self.about.window(ctx, egui::include_image!("../assets/app-icon-256.png"));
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        while let Some(r) = self.jobs.poll() {
            self.handle_job(r);
        }
        self.handle_drop(&ctx);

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
        // вкладки видны, если есть что открыть, — и над стартовым экраном тоже
        if self.start.is_none() || self.has_work() {
            let strip = egui::Frame::new().fill(theme::p().bg).inner_margin(egui::Margin { left: 8, right: 8, top: 2, bottom: 0 });
            let infos = self.tab_infos();
            // над стартовым экраном ни одна вкладка не подсвечена
            let active = self.start.is_none().then_some(self.active);
            let tab_action = egui::Panel::top("tabs").frame(strip).show(ui, |ui| tabs::bar(ui, &infos, active)).inner;
            match tab_action {
                Some(TabAction::Select(i)) => {
                    self.switch_to(i);
                    self.start = None;
                }
                Some(TabAction::Close(i)) => self.close_tab(i),
                Some(TabAction::New) => self.open_start(),
                None => {}
            }
        }

        egui::Panel::bottom("status").frame(bar).show(ui, |ui| self.status_bar(ui));

        if self.start.is_some() {
            egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.start_screen(ui));
            self.finish_frame(&ctx);
            return;
        }

        // холст — во всё окно, панели плавают над ним и сворачиваются в значки
        use uare_ui::float::{self, Edge};
        let area = ui.available_rect_before_wrap();
        let ruler = if self.viewport.settings.rulers { crate::panels::guides::RULER } else { 0.0 };
        let inner = egui::Rect::from_min_max(area.min + egui::vec2(ruler, ruler), area.max);
        let before = self.settings.panels;
        let (mut dl, mut dr, mut db) = (before.left.dock(), before.right.dock(), before.bottom.dock());
        // поля «Свойств» по сетке с обозначениями и единицами не помещаются в панель уже RIGHT_MIN
        dr.size = dr.size.max(RIGHT_MIN);
        let place = uare_ui::float::place(inner, dl, dr, Some(db));
        // полоса разделов — слева от «Свойств» (под их значком, если свёрнуты); свободная часть
        // кончается у неё
        let strip_pos = if dr.open {
            egui::pos2(place.right.left() - float::GAP - float::STRIP_W, place.right.top())
        } else {
            egui::pos2(place.right.left(), place.right.bottom() + float::GAP)
        };
        let mut free = place.free;
        // открытый раздел закрывает часть холста — кнопки вьюпорта встают левее него
        let popover_w = if self.dock_open.is_some() { DOCK_POPOVER_W + float::GAP } else { 0.0 };
        free.max.x = free.max.x.min(strip_pos.x - popover_w).max(free.min.x);
        self.viewport.free = Some(free);

        egui::CentralPanel::no_frame().show(ui, |ui| {
            self.viewport.pen = self.tablet.pen_active();
            self.viewport.ui(ui, &mut self.doc, &mut self.textures, &self.onion);
        });

        float::panel(&ctx, "ukey-scene", place.left, Edge::Left, &mut dl, tr("Сцена"), true, uare_ui::icons::SIDEBAR_LEFT, 220.0..=480.0, |ui, _| {
            states::ui(ui, &mut self.doc);
        });

        let mut i_action = None;
        float::panel(
            &ctx,
            "ukey-props",
            place.right,
            Edge::Right,
            &mut dr,
            tr("Свойства"),
            true,
            uare_ui::icons::SIDEBAR_RIGHT,
            RIGHT_MIN..=600.0,
            |ui, _| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // содержимое не должно расширять панель
                    ui.set_width(ui.available_width());
                    ui.set_max_width(ui.available_width());
                    i_action = inspector::ui(ui, &mut self.doc, &mut self.textures, &mut self.inspector);
                });
            },
        );

        // полоса разделов слева от «Свойств»: изгиб, выравнивание, привязка, настройки проекта
        let bend = inspector::bend_target(&self.doc);
        let items = [
            float::DockItem { icon: uare_ui::icons::BEND, title: tr("Изгиб"), enabled: bend.is_some() },
            float::DockItem { icon: uare_ui::icons::ALIGN, title: tr("Выравнивание"), enabled: !self.doc.selection.is_empty() },
            float::DockItem { icon: uare_ui::icons::MAGNET, title: tr("Привязка"), enabled: true },
            float::DockItem { icon: uare_ui::icons::ADJUSTMENTS, title: tr("Настройки проекта"), enabled: true },
        ];
        let strip = float::strip(&ctx, "ukey-docks", strip_pos, &items, &mut self.dock_open);
        if let Some(i) = self.dock_open {
            let bottom = place.bottom.filter(|_| db.open).map_or(inner.bottom() - float::GAP, |b| b.top() - float::GAP);
            float::popover(&ctx, "ukey-dock-pop", i, strip, DOCK_POPOVER_W, bottom, |ui| match i {
                0 => {
                    if let Some(id) = bend {
                        inspector::bend_section(ui, &mut self.doc, id);
                    }
                }
                1 => inspector::align_section(ui, &mut self.doc, &mut self.textures, &ctx, &mut self.inspector),
                2 => inspector::snap_section(ui, &mut self.viewport.settings),
                _ => inspector::project_panel(ui, &mut self.doc),
            });
        }

        let mut t_action = None;
        if let Some(rect) = place.bottom {
            float::panel(
                &ctx,
                "ukey-timeline",
                rect,
                Edge::Bottom,
                &mut db,
                tr("Таймлайн и слои"),
                false,
                uare_ui::icons::BOTTOMBAR,
                140.0..=700.0,
                |ui, dock| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 6 }).show(ui, |ui| {
                        t_action = self.timeline.ui(ui, &mut self.doc, &mut self.textures, &mut self.onion, &mut self.preview.open, dock);
                    });
                },
            );
        }

        let now = Panels { left: PanelState::from_dock(dl), right: PanelState::from_dock(dr), bottom: PanelState::from_dock(db) };
        if now != before {
            self.settings.panels = now;
            // размер пишется в файл по отпусканию мыши, сворачивание — сразу
            if !ctx.input(|i| i.pointer.any_down())
                || now.left.open != before.left.open
                || now.right.open != before.right.open
                || now.bottom.open != before.bottom.open
            {
                self.settings.save();
            } else {
                self.panels_dirty = true;
            }
        } else if self.panels_dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.panels_dirty = false;
            self.settings.save();
        }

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
        self.finish_frame(&ctx);
    }
}
