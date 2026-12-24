//! All remembered values: games, characters, Mods, variables.

use super::PersistTarget;
use qaqr_ui::prelude::*;

/// Everything below the title of the settings section. It fills the width it is given and grows
/// in height, so the page around it scrolls.
pub struct PersistBrowser {
    at: PersistTarget,
}

impl PersistBrowser {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self { at: PersistTarget::default() }
    }
}

impl Render for PersistBrowser {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(self.at.name.clone())
    }
}
