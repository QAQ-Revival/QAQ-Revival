//! Presets: sets of Mods that are switched on together.
//!
//! [`shared`] is the list every window shows. The functions beside it act on one preset by its id;
//! they ask in the window they are called from and answer with a message.

mod content;
mod edit;
mod list;
mod model;
mod page;

pub use edit::{create, edit};
pub use model::{Load, Presets, PresetsEvent, apply, delete, menu, reload, shared, snapshot};
pub use page::PresetsPage;

use qaqr_core::{api::presets::Preset, view::presets as view};
use qaqr_ui::prelude::*;

pub fn name(preset: &Preset) -> SharedString {
    view::name(preset).into()
}

pub fn mod_count(preset: &Preset) -> usize {
    view::counts(preset).0
}

pub fn character_count(preset: &Preset) -> usize {
    view::counts(preset).1
}
