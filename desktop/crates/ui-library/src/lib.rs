//! Characters, their Mods, imports and presets.
//!
//! What other crates use: [`library::LibraryExt::library`] with the characters and the loader
//! filter of the current game, [`imports::start`] to import files, [`characters::pick`] to let the
//! user choose a character.

pub mod imports;
pub mod library;
pub mod mods;
pub mod presets;

pub use presets::PresetsPage;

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
