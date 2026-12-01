#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod align;
mod app;
mod document;
mod en;
mod i18n;
mod icons;
mod jobs;
mod panels;
mod preview;
mod settings;
mod tabs;
mod textures;
mod theme;
mod util;
mod widgets;

pub const APP_ID: &str = "io.github.ugeenalex.ukeyanimate";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("UKeyAnimate")
            .with_app_id(APP_ID)
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon-256.png")).unwrap_or_default()),
        ..Default::default()
    };
    // все файлы из командной строки открываются во вкладках
    let open: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
    eframe::run_native("UKeyAnimate", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, open)))))
}
