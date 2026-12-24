//! The details of the selected Mod.

use qaqr_ui::prelude::*;

use super::data::CharacterMods;

/// Shows the Mod that is selected in a [`CharacterMods`]. Fills the space it is given, from
/// 280 pixels on.
pub struct ModDetails {
    #[allow(dead_code)]
    mods: Entity<CharacterMods>,
}

impl ModDetails {
    pub fn new(mods: &Entity<CharacterMods>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { mods: mods.clone() }
    }
}

impl Render for ModDetails {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
