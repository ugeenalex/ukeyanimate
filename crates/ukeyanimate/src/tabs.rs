//! Вкладки: несколько открытых документов.
//!
//! Активный документ и всё, что к нему относится (текстуры, камера, таймлайн, свойства),
//! живут прямо в полях `App` — так остальной код работает с «текущим документом» как раньше.
//! Неактивные вкладки «припаркованы» в `Tab`; переключение — обмен содержимым.

use egui::{Pos2, Rect, Sense, Stroke, Vec2};

use crate::document::Document;
use crate::i18n::tr;
use crate::panels::inspector::InspectorState;
use crate::panels::timeline::Timeline;
use crate::panels::viewport::Viewport;
use crate::textures::TextureCache;
use crate::{icons, theme};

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

/// Что сделать по итогам кадра.
pub enum TabAction {
    Select(usize),
    Close(usize),
    New,
}

/// Подпись вкладки: имя, есть ли несохранённые изменения, полный путь для подсказки.
pub struct TabInfo {
    pub name: String,
    pub dirty: bool,
    pub path: Option<String>,
}

impl TabInfo {
    pub fn of(doc: &Document) -> Self {
        Self { name: doc.name(), dirty: doc.dirty, path: doc.path.as_ref().map(|p| p.display().to_string()) }
    }
}

const TAB_H: f32 = 30.0;
const CLOSE: f32 = 18.0;

/// Полоса вкладок. Средняя кнопка мыши закрывает вкладку, как в браузере.
pub fn bar(ui: &mut egui::Ui, tabs: &[TabInfo], active: usize) -> Option<TabAction> {
    let mut action = None;
    egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            for (i, t) in tabs.iter().enumerate() {
                if let Some(a) = tab(ui, t, i == active) {
                    action = Some(match a {
                        Hit::Select => TabAction::Select(i),
                        Hit::Close => TabAction::Close(i),
                    });
                }
            }
            ui.add_space(4.0);
            if icons::button(ui, icons::PLUS, tr("Новая вкладка (Ctrl+N)")).clicked() {
                action = Some(TabAction::New);
            }
        });
    });
    action
}

enum Hit {
    Select,
    Close,
}

fn tab(ui: &mut egui::Ui, t: &TabInfo, active: bool) -> Option<Hit> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = if active { theme::p().text } else { theme::p().text_weak };
    let galley = ui.painter().layout_no_wrap(t.name.clone(), font, color);
    let w = (galley.size().x + 14.0 + 8.0 + CLOSE + 8.0).clamp(90.0, 260.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, TAB_H), Sense::click());
    let close_rect = Rect::from_center_size(Pos2::new(rect.right() - 8.0 - CLOSE * 0.5, rect.center().y), Vec2::splat(CLOSE));
    let close_hot = resp.hover_pos().is_some_and(|p| close_rect.contains(p));

    let p = ui.painter_at(rect);
    let fill = if active {
        theme::p().panel
    } else if resp.hovered() {
        theme::p().row_hover
    } else {
        theme::p().header
    };
    p.rect_filled(rect, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, fill);
    if active {
        p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0)), 0.0, theme::p().accent);
    }
    // имя обрезается, если не помещается
    let text_rect = Rect::from_min_max(Pos2::new(rect.left() + 14.0, rect.top()), Pos2::new(close_rect.left() - 6.0, rect.bottom()));
    ui.painter_at(text_rect).galley(Pos2::new(text_rect.left(), rect.center().y - galley.size().y * 0.5), galley, color);

    // справа: под курсором — крестик; иначе точка «есть несохранённое», а у активной — крестик
    if resp.hovered() || (active && !t.dirty) {
        if close_hot {
            p.rect_filled(close_rect, 3.0, theme::p().button_hover);
        }
        let img = egui::Image::new(icons::CLOSE).tint(if close_hot { theme::p().text } else { theme::p().text_weak });
        img.paint_at(ui, close_rect.shrink(3.0));
    } else if t.dirty {
        p.circle_filled(close_rect.center(), 3.5, theme::p().text_weak);
    }

    let resp = match &t.path {
        Some(path) => resp.on_hover_text(path),
        None => resp,
    };
    if resp.middle_clicked() || (resp.clicked() && close_hot) {
        Some(Hit::Close)
    } else if resp.clicked() {
        Some(Hit::Select)
    } else {
        // отделяем неактивные вкладки тонкой линией снизу
        if !active {
            p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, theme::p().separator));
        }
        None
    }
}
