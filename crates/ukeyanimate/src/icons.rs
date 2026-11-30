//! Иконки line-md — Vjacheslav Trushkin, MIT (https://github.com/cyberalien/line-md).
//! Анимации SMIL убраны (финальный кадр), цвет белый — тонируется через `tint`.

use egui::{Image, ImageSource, Response, Ui};

pub const FIRST: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-double-left.svg");
pub const PREV: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-left.svg");
pub const NEXT: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-right.svg");
pub const LAST: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-double-right.svg");
pub const PLAY: ImageSource<'static> = egui::include_image!("../assets/icons/play.svg");
pub const PAUSE: ImageSource<'static> = egui::include_image!("../assets/icons/pause.svg");
pub const PLUS: ImageSource<'static> = egui::include_image!("../assets/icons/plus.svg");
pub const TRASH: ImageSource<'static> = egui::include_image!("../assets/icons/trash.svg");
pub const DUPLICATE: ImageSource<'static> = egui::include_image!("../assets/icons/clipboard-plus.svg");
pub const IMAGE: ImageSource<'static> = egui::include_image!("../assets/icons/image.svg");
pub const FOLDER: ImageSource<'static> = egui::include_image!("../assets/icons/folder.svg");
pub const EYE: ImageSource<'static> = egui::include_image!("../assets/icons/watch.svg");
pub const EYE_OFF: ImageSource<'static> = egui::include_image!("../assets/icons/watch-off.svg");
pub const ONION: ImageSource<'static> = egui::include_image!("../assets/icons/image-twotone.svg");
pub const KEY: ImageSource<'static> = egui::include_image!("../assets/icons/plus-circle.svg");
pub const CHEVRON_DOWN: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-down.svg");
pub const LOCK: ImageSource<'static> = egui::include_image!("../assets/icons/lock.svg");
pub const LOCK_OPEN: ImageSource<'static> = egui::include_image!("../assets/icons/lock-open.svg");
pub const LOOP: ImageSource<'static> = egui::include_image!("../assets/icons/loop.svg");
pub const HOME: ImageSource<'static> = egui::include_image!("../assets/icons/home.svg");

pub fn image(src: ImageSource<'static>, ui: &Ui) -> Image<'static> {
    Image::new(src).fit_to_exact_size(egui::vec2(16.0, 16.0)).tint(ui.visuals().text_color())
}

/// Кнопка-иконка с подсказкой.
pub fn button(ui: &mut Ui, src: ImageSource<'static>, hint: &str) -> Response {
    let img = image(src, ui);
    ui.add(egui::Button::image(img)).on_hover_text(hint)
}

/// Кнопка-иконка с подписью.
pub fn button_text(ui: &mut Ui, src: ImageSource<'static>, text: &str) -> Response {
    let img = image(src, ui);
    ui.add(egui::Button::image_and_text(img, text))
}

/// Переключатель-иконка.
pub fn toggle(ui: &mut Ui, on: &mut bool, src: ImageSource<'static>, hint: &str) -> Response {
    let img = image(src, ui);
    let r = ui.add(egui::Button::image(img).selected(*on)).on_hover_text(hint);
    if r.clicked() {
        *on = !*on;
    }
    r
}

/// Включённое/выключенное состояние кнопки.
pub fn enabled_button(ui: &mut Ui, enabled: bool, src: ImageSource<'static>, hint: &str) -> Response {
    let img = image(src, ui);
    ui.add_enabled(enabled, egui::Button::image(img)).on_hover_text(hint)
}
