//! Characters, their Mods, imports and presets.

pub mod mods;

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct LibraryPage;

impl LibraryPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for LibraryPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
