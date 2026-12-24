//! The 3D preview of EFMR Mods of Endfield.

mod view;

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

/// Shows a Mod in the whole window, with everything that can be switched on it.
pub fn open_full(target: PreviewTarget, window: &mut Window, cx: &mut App) {
    let _ = (target, window, cx);
}
