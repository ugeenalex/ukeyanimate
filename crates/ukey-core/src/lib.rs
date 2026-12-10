//! Ядро редактора перекладной анимации: модель, вычисление позы, история, проект, экспорт.
//! Не зависит от UI.

pub mod anim;
pub mod bend;
pub mod effects;
pub mod export;
pub mod history;
pub mod project;
pub mod rig;
pub mod transform;

pub use anim::{Easing, KeyCopy, PartTracks, Track};
pub use bend::{BendAngles, Deform, GridMesh, MAX_BEND_POINTS};
pub use effects::{ColorXform, DropShadow, Effect, FxOffset, GradientMask, Mask, Outline, OutlinePos};
pub use history::History;
pub use project::Project;
pub use rig::{Clip, DrawItem, LayerFx, LayerOwner, Override, Part, PartId, Rig, State, LAYER_PALETTE};
pub use transform::{Offset, Transform};
