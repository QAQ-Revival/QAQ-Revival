//! The 3D preview of EFMR Mods of Endfield.

mod covers;
mod full;
mod model;
mod panel;
mod stage;
mod tools;
mod view;

pub use covers::open_covers;
pub use full::open_full;
pub use view::ModelPreview;

use qaqr_core::api::mods::Mod;
use qaqr_ui::prelude::*;

/// Which Mod to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewTarget {
    pub character: SharedString,
    /// `Mod::name`.
    pub name: SharedString,
    /// The name people read.
    pub title: SharedString,
}

/// Whether a Mod of the current game can be shown in 3D.
pub fn supports(game_mod: &Mod) -> bool {
    game_mod.loader.as_deref() == Some("efmr")
}
