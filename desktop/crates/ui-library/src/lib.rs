//! Characters, their Mods, imports and presets.
//!
//! What other crates use: [`library::LibraryExt::library`] with the characters and the loader
//! filter of the current game, [`imports::start`] to import files, [`characters`] with the list of
//! characters and [`characters::pick`] to choose one, [`overview::LibraryTools`] for what can be
//! done to a character, and [`overview::cover::crop`] to cut a picture.

pub mod characters;
pub mod imports;
pub mod library;
pub mod mods;
pub mod overview;
mod page;
pub mod presets;

pub use page::{LibraryPage, move_mod, open_character};
pub use presets::PresetsPage;
