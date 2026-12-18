//! Вкладки: несколько открытых документов.
//!
//! Активный документ и всё, что к нему относится (текстуры, камера, таймлайн, свойства),
//! живут прямо в полях `App` — так остальной код работает с «текущим документом» как раньше.
//! Неактивные вкладки «припаркованы» в `Tab`; переключение — обмен содержимым.

use crate::document::Document;
use crate::panels::inspector::InspectorState;
use crate::panels::timeline::Timeline;
use crate::panels::viewport::Viewport;
use crate::textures::TextureCache;

/// Документ вместе с состоянием его панелей.
#[derive(Default)]
pub struct Tab {
    pub doc: Document,
    pub textures: TextureCache,
    pub viewport: Viewport,
    pub timeline: Timeline,
    pub inspector: InspectorState,
}

/// Место вкладки в полосе. `parked = None` — это активная вкладка, её содержимое в `App`.
pub struct Slot {
    pub id: u64,
    pub parked: Option<Box<Tab>>,
}

pub use uare_ui::tabs::{bar, TabAction, TabInfo};

/// Подпись вкладки документа.
pub fn info(doc: &Document) -> TabInfo {
    TabInfo { name: doc.name(), dirty: doc.dirty, path: doc.path.as_ref().map(|p| p.display().to_string()) }
}
