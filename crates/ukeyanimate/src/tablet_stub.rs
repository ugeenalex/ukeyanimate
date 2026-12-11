//! Перо распознаётся только на Linux (XInput2); на других системах курсор системный.

#[derive(Clone, Debug, Default)]
pub struct Tablet;

impl Tablet {
    pub fn start(_cc: &eframe::CreationContext<'_>) -> Self {
        Self
    }

    pub const fn pen_active(&self) -> bool {
        false
    }
}
