//! Настройки программы (не проекта): хранятся в ~/.config/ukeyanimate/settings.json.
//! Во Flatpak XDG_CONFIG_HOME указывает в песочницу приложения.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const UI_SCALES: [f32; 7] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75];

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
}

impl Default for Settings {
    fn default() -> Self {
        Self { ui_scale: 1.0, theme: ThemeKind::Dark, language: Lang::from_env() }
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ukeyanimate").join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Ошибки записи не критичны: настройки просто не сохранятся.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }
}
