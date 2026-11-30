//! Конвертация между glam (модель) и egui (экран).

pub fn to_glam(v: egui::Vec2) -> glam::Vec2 {
    glam::Vec2::new(v.x, v.y)
}

/// Цвет с premultiplied alpha, как требует epaint.
pub fn tint(r: u8, g: u8, b: u8, alpha: f32) -> egui::Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let m = |c: u8| (c as f32 * a) as u8;
    egui::Color32::from_rgba_premultiplied(m(r), m(g), m(b), (a * 255.0) as u8)
}
