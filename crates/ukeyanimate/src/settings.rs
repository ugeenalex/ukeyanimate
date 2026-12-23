//! Настройки программы (не проекта): хранятся в ~/.config/ukeyanimate/settings.json.
//! Во Flatpak XDG_CONFIG_HOME указывает в песочницу приложения.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uare_ui::float::Dock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

pub use crate::i18n::Lang;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Масштаб интерфейса (zoom factor egui).
    pub ui_scale: f32,
    pub theme: ThemeKind,
    pub language: Lang,
    /// Недавние проекты, последний открытый — первым.
    pub recent: Vec<PathBuf>,
    /// Под Wayland открывать окно через XWayland, чтобы работало перо планшета (после перезапуска).
    pub tablet_x11: bool,
    /// Размер холста последнего созданного файла — им открывается стартовый экран.
    pub new_size: [u32; 2],
    /// Плавающие панели: развёрнута ли и размер.
    pub panels: Panels,
    /// Замок «Пропорционально» у масштаба.
    pub scale_lock: bool,
}

/// «Сцена» слева, «Свойства» справа, таймлайн снизу.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub left: Dock,
    pub right: Dock,
    pub bottom: Dock,
}

impl Default for Panels {
    fn default() -> Self {
        Self { left: Dock::new(290.0), right: Dock::new(420.0), bottom: Dock::new(300.0) }
    }
}

/// Сколько недавних файлов помнить.
pub const RECENT_MAX: usize = 10;

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_scale: 1.0,
            theme: ThemeKind::Dark,
            language: Lang::from_env(),
            recent: Vec::new(),
            tablet_x11: true,
            new_size: [256, 256],
            panels: Panels::default(),
            scale_lock: false,
        }
    }
}

/// Папка настроек программы.
pub fn dir() -> Option<PathBuf> {
    uare_ui::config::dir("ukeyanimate")
}

fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Поднимает файл наверх списка недавних и сохраняет настройки.
    pub fn push_recent(&mut self, path: &std::path::Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT_MAX);
        self.save();
    }

    /// Ошибки записи не критичны: настройки просто не сохранятся.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = uare_ui::config::write_atomic(&p, json.as_bytes());
        }
    }
}
