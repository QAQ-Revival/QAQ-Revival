//! Presets: sets of Mods that are switched on together.
//!
//! [`shared`] is the list every window shows. The functions beside it act on one preset; they ask
//! and answer in the window they are called from.

mod model;
mod page;

pub use model::{Load, Presets, PresetsEvent, apply, shared, snapshot};
pub use page::PresetsPage;
use qaqr_ui::prelude::*;
use qaqr_core::{api::presets::Preset, view::presets as view};

pub fn name(preset: &Preset) -> SharedString {
    view::name(preset).into()
}

pub fn mod_count(preset: &Preset) -> usize {
    view::counts(preset).0
}

pub fn character_count(preset: &Preset) -> usize {
    view::counts(preset).1
}
