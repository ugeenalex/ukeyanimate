//! Файловые диалоги, чтение импорта и экспорт в фоновых потоках.
//!
//! Синхронный `rfd::FileDialog` блокирует цикл событий, пока диалог открыт, и GNOME через
//! несколько секунд показывает «приложение не отвечает». Поэтому диалоги (xdg-portal) и
//! тяжёлый CPU-экспорт выполняются в потоках, а результат приходит в UI через канал.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use crate::i18n::t_err;
use crate::import::{read_files, ReadFile};
use ukey_core::export::ExportOptions;
use ukey_core::project::EXTENSION;
use ukey_core::{PartId, Project};

/// Что делать после завершения «Сохранить как…» (например, открыть другой файл).
#[derive(Clone, Debug)]
pub enum After {
    Nothing,
    /// Закрыть вкладку с этим id.
    CloseTab(u64),
    /// Закрыть программу (после вопросов про все несохранённые вкладки).
    Quit,
}

pub enum JobResult {
    OpenPicked(Option<PathBuf>),
    SavePicked(Option<PathBuf>, After),
    /// Файлы импорта прочитаны; пусто — диалог отменён.
    ImportRead(Vec<ReadFile>),
    MaskPicked(Option<PathBuf>),
    ReplacePicked {
        part: PartId,
        state: Option<usize>,
        path: Option<PathBuf>,
    },
    ExportFolderPicked(Option<PathBuf>),
    ExportDone(Result<(usize, PathBuf), String>),
    /// Задание оборвалось паникой.
    Failed,
}

pub struct Jobs {
    tx: Sender<JobResult>,
    rx: Receiver<JobResult>,
    ctx: egui::Context,
    /// Открыт диалог или идёт экспорт — второй не запускаем.
    pub busy: bool,
}

impl Jobs {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, ctx, busy: false }
    }

    pub fn poll(&mut self) -> Option<JobResult> {
        let r = self.rx.try_recv().ok();
        if r.is_some() {
            self.busy = false;
        }
        r
    }

    fn spawn(&mut self, job: impl FnOnce() -> JobResult + Send + 'static) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            // паника на битом файле не должна оставить программу «занятой» навсегда
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            let _ = tx.send(done.unwrap_or(JobResult::Failed));
            ctx.request_repaint();
        });
        true
    }

    fn dialog(dir: Option<&Path>) -> rfd::FileDialog {
        let d = rfd::FileDialog::new();
        match dir {
            Some(dir) => d.set_directory(dir),
            None => d,
        }
    }

    pub fn pick_open(&mut self, dir: Option<&Path>) {
        let d = Self::dialog(dir).add_filter("UKeyAnimate", &[EXTENSION]);
        self.spawn(move || JobResult::OpenPicked(d.pick_file()));
    }

    pub fn pick_save(&mut self, dir: Option<&Path>, after: After) {
        let d = Self::dialog(dir).add_filter("UKeyAnimate", &[EXTENSION]).set_file_name(format!("character.{EXTENSION}"));
        self.spawn(move || {
            let p = d.save_file().map(|p| if p.extension().is_none() { p.with_extension(EXTENSION) } else { p });
            JobResult::SavePicked(p, after)
        });
    }

    /// `base` — куда класть PNG, созданные при чтении (`Document::import_base`).
    pub fn pick_import(&mut self, dir: Option<&Path>, base: PathBuf) {
        let d = Self::dialog(dir).add_filter(crate::i18n::tr("Картинки, PSD, SVG"), uare_ui::import::EXTENSIONS);
        self.spawn(move || JobResult::ImportRead(read_files(d.pick_files().unwrap_or_default(), &base)));
    }

    /// Импорт без диалога (файлы брошены на окно); `false` — занято другим заданием.
    pub fn read_import(&mut self, paths: Vec<PathBuf>, base: PathBuf) -> bool {
        self.spawn(move || JobResult::ImportRead(read_files(paths, &base)))
    }

    pub fn pick_mask(&mut self, dir: Option<&Path>) {
        let d = Self::dialog(dir).add_filter("PNG", &["png"]);
        self.spawn(move || JobResult::MaskPicked(d.pick_file()));
    }

    pub fn pick_replace(&mut self, dir: Option<&Path>, part: PartId, state: Option<usize>) {
        let d = Self::dialog(dir).add_filter("PNG", &["png"]);
        self.spawn(move || JobResult::ReplacePicked { part, state, path: d.pick_file() });
    }

    pub fn pick_export_dir(&mut self, dir: Option<&Path>) {
        let d = Self::dialog(dir);
        self.spawn(move || JobResult::ExportFolderPicked(d.pick_folder()));
    }

    /// Экспорт по снимку проекта: пользователь может продолжать работу.
    pub fn export(&mut self, project: Project, project_dir: Option<PathBuf>, out: PathBuf, only: Option<usize>, opts: ExportOptions) {
        self.spawn(move || {
            let r = crate::document::export_project(&project, project_dir.as_deref(), &out, only, &opts).map(|n| (n, out)).map_err(|e| t_err(&e));
            JobResult::ExportDone(r)
        });
    }
}
