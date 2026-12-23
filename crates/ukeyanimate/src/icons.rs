//! Иконки Tabler Icons — Paweł Kuna, MIT (https://github.com/tabler/tabler-icons).
//! Цвет обводки белый — тонируется через `tint`.

use egui::{Image, ImageSource, Response, Ui};
pub use uare_ui::icons::{ARROW_DOWN, ARROW_LEFT, ARROW_RIGHT, ARROW_UP, CHEVRON_UP, DUPLICATE, HOME, IMAGE, MASK, PAUSE, PLAY, ROTATE_CCW, ROTATE_CW};

pub const FIRST: ImageSource<'static> = egui::include_image!("../assets/icons/player-skip-back.svg");
pub const PREV: ImageSource<'static> = egui::include_image!("../assets/icons/player-track-prev.svg");
pub const NEXT: ImageSource<'static> = egui::include_image!("../assets/icons/player-track-next.svg");
pub const LAST: ImageSource<'static> = egui::include_image!("../assets/icons/player-skip-forward.svg");
pub const CHEVRON_RIGHT: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-right.svg");
pub const CHEVRON_DOWN: ImageSource<'static> = egui::include_image!("../assets/icons/chevron-down.svg");
pub const LOOP: ImageSource<'static> = egui::include_image!("../assets/icons/repeat.svg");
pub const EYE: ImageSource<'static> = egui::include_image!("../assets/icons/eye.svg");
pub const EYE_OFF: ImageSource<'static> = egui::include_image!("../assets/icons/eye-off.svg");
pub const LOCK: ImageSource<'static> = egui::include_image!("../assets/icons/lock.svg");
pub const LOCK_OPEN: ImageSource<'static> = egui::include_image!("../assets/icons/lock-open.svg");
pub const FOLDER: ImageSource<'static> = egui::include_image!("../assets/icons/folder.svg");
pub const TRASH: ImageSource<'static> = egui::include_image!("../assets/icons/trash.svg");
pub const PLUS: ImageSource<'static> = egui::include_image!("../assets/icons/plus.svg");
pub const ONION: ImageSource<'static> = egui::include_image!("../assets/icons/layers-subtract.svg");
pub const BASE: ImageSource<'static> = egui::include_image!("../assets/icons/template.svg");
pub const STATE: ImageSource<'static> = egui::include_image!("../assets/icons/keyframes.svg");
pub const KEY: ImageSource<'static> = egui::include_image!("../assets/icons/keyframe.svg");

pub const ORIGIN_BOTTOM: ImageSource<'static> = egui::include_image!("../assets/icons/align-box-bottom-center.svg");
pub const ORIGIN_CENTER: ImageSource<'static> = egui::include_image!("../assets/icons/align-box-center-middle.svg");
pub const ORIGIN_CORNER: ImageSource<'static> = egui::include_image!("../assets/icons/align-box-left-top.svg");
pub const ALIGN_LEFT: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-left.svg");
pub const ALIGN_HCENTER: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-center.svg");
pub const ALIGN_RIGHT: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-right.svg");
pub const ALIGN_TOP: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-top.svg");
pub const ALIGN_VCENTER: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-middle.svg");
pub const ALIGN_BOTTOM: ImageSource<'static> = egui::include_image!("../assets/icons/layout-align-bottom.svg");
// в Tabler «vertical» — вертикальные планки, то есть распределение по горизонтали
pub const DISTRIBUTE_H: ImageSource<'static> = egui::include_image!("../assets/icons/layout-distribute-vertical.svg");
pub const DISTRIBUTE_V: ImageSource<'static> = egui::include_image!("../assets/icons/layout-distribute-horizontal.svg");
pub const RESET: ImageSource<'static> = egui::include_image!("../assets/icons/restore.svg");
pub const FLIP_H: ImageSource<'static> = egui::include_image!("../assets/icons/flip-horizontal.svg");
pub const FLIP_V: ImageSource<'static> = egui::include_image!("../assets/icons/flip-vertical.svg");
pub const FX: ImageSource<'static> = egui::include_image!("../assets/icons/sparkles.svg");
pub const PREVIEW: ImageSource<'static> = egui::include_image!("../assets/icons/picture-in-picture.svg");
pub fn image(src: ImageSource<'static>, ui: &Ui) -> Image<'static> {
    Image::new(src).fit_to_exact_size(egui::vec2(16.0, 16.0)).tint(ui.visuals().text_color())
}

/// Кнопка-иконка с подсказкой: без рамки (общий стиль `uare-ui`).
pub fn button(ui: &mut Ui, src: ImageSource<'static>, hint: &str) -> Response {
    uare_ui::icons::button(ui, src, hint)
}

/// Кнопка-иконка с подписью.
pub fn button_text(ui: &mut Ui, src: ImageSource<'static>, text: &str) -> Response {
    uare_ui::icons::button_text(ui, src, text)
}

/// Переключатель-иконка: включённый — значок цвета акцента на подложке.
pub fn toggle(ui: &mut Ui, on: &mut bool, src: ImageSource<'static>, hint: &str) -> Response {
    uare_ui::icons::toggle(ui, on, src, hint)
}

/// Включённое/выключенное состояние кнопки.
pub fn enabled_button(ui: &mut Ui, enabled: bool, src: ImageSource<'static>, hint: &str) -> Response {
    ui.add_enabled_ui(enabled, |ui| uare_ui::icons::button(ui, src, hint)).inner
}
