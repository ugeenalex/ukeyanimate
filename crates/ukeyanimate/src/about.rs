//! Окно «О программе» и проверка обновлений.
//!
//! CI публикует рядом с Flatpak-репозиторием `version.json` вида `{"version": "0.1.14"}`.
//! При запуске программа один раз в фоне сравнивает его со своей версией.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::RichText;

use crate::i18n::{tf, tr};
use crate::theme;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const VERSION_URL: &str = "https://ugeenalex.github.io/ukeyanimate/version.json";

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Checking,
    Latest,
    Available(String),
    Failed,
}

/// Версия как кортеж чисел; лишние части и суффиксы игнорируются.
fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
}

fn newer(remote: &str, local: &str) -> bool {
    let (mut r, mut l) = (parse(remote), parse(local));
    let n = r.len().max(l.len());
    r.resize(n, 0);
    l.resize(n, 0);
    r > l
}

fn fetch() -> anyhow::Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let body = agent.get(VERSION_URL).call()?.body_mut().read_to_string()?;
    let v: serde_json::Value = serde_json::from_str(&body)?;
    v["version"].as_str().map(str::to_owned).ok_or_else(|| anyhow::anyhow!("нет поля version"))
}

pub struct About {
    pub open: bool,
    update: Arc<Mutex<Update>>,
    announced: bool,
}

impl About {
    /// Запускает фоновую проверку обновлений.
    pub fn new(ctx: &egui::Context) -> Self {
        let update = Arc::new(Mutex::new(Update::Checking));
        let (slot, ctx) = (update.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = match fetch() {
                Ok(v) if newer(&v, VERSION) => Update::Available(v),
                Ok(_) => Update::Latest,
                Err(_) => Update::Failed,
            };
            if let Ok(mut s) = slot.lock() {
                *s = result;
            }
            ctx.request_repaint();
        });
        Self { open: false, update, announced: false }
    }

    pub fn update(&self) -> Update {
        self.update.lock().map(|u| u.clone()).unwrap_or(Update::Failed)
    }

    /// Новая версия, о которой ещё не сообщали в строке состояния (сообщается один раз).
    pub fn take_announcement(&mut self) -> Option<String> {
        if self.announced {
            return None;
        }
        match self.update() {
            Update::Available(v) => {
                self.announced = true;
                Some(v)
            }
            Update::Checking => None,
            _ => {
                self.announced = true;
                None
            }
        }
    }

    pub fn window(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let update = self.update();
        let mut open = self.open;
        egui::Window::new(tr("О программе"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(300.0, 0.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.add(egui::Image::new(egui::include_image!("../assets/app-icon-256.png")).fit_to_exact_size(egui::vec2(96.0, 96.0)));
                    ui.add_space(8.0);
                    ui.label(RichText::new("UKeyAnimate").font(theme::title()).color(theme::p().text));
                    ui.label(RichText::new(tf("Версия {}", &[&VERSION])).color(theme::p().text_weak));
                    ui.add_space(4.0);
                    match &update {
                        Update::Checking => {
                            ui.label(RichText::new(tr("Проверка обновлений…")).color(theme::p().text_weak));
                        }
                        Update::Latest => {
                            ui.label(RichText::new(tr("Установлена последняя версия")).color(theme::p().text_weak));
                        }
                        Update::Failed => {
                            ui.label(RichText::new(tr("Не удалось проверить обновления")).color(theme::p().text_weak));
                        }
                        Update::Available(v) => {
                            ui.label(RichText::new(tf("Доступна версия {}", &[v])).color(theme::p().accent));
                            ui.label(RichText::new(tr("Обновить: flatpak update")).font(theme::mono()).color(theme::p().text_weak));
                        }
                    }
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.label(RichText::new("Created by UAreCreative").color(theme::p().text_weak));
                    ui.add_space(4.0);
                });
            });
        self.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn compare_versions() {
        assert!(newer("0.1.15", "0.1.14"));
        assert!(newer("0.2.0", "0.1.99"));
        assert!(newer("v1.0", "0.9.9"));
        assert!(!newer("0.1.14", "0.1.14"));
        assert!(!newer("0.1.9", "0.1.14"));
        assert!(!newer("0.1", "0.1.0"));
    }
}
