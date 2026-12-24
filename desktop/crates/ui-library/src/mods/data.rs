//! The Mods of a character and what can be done to them, without drawing.

use qaqr_core::view::loaders::LoaderFilter;
use qaqr_ui::prelude::*;

/// Which Mods to show.
#[derive(Clone, Debug)]
pub struct ModsTarget {
    pub character: SharedString,
    /// The Mod to select.
    pub game_mod: Option<SharedString>,
    pub loaders: LoaderFilter,
}

/// The Mods of one character. Make a new one for another character.
pub struct CharacterMods {
    target: ModsTarget,
    #[allow(dead_code)]
    overlay: bool,
}

impl CharacterMods {
    /// `overlay` is true in the in-game window.
    pub fn new(target: ModsTarget, overlay: bool, _: &mut Context<Self>) -> Self {
        Self { target, overlay }
    }

    pub fn set_loaders(&mut self, loaders: LoaderFilter, cx: &mut Context<Self>) {
        self.target.loaders = loaders;
        cx.notify();
    }
}
