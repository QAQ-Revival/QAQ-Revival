//! The Mods of one character: their pictures, switching them, and everything about one of them.
//!
//! [`CharacterMods`] holds the data and carries out what the user asks for; it draws nothing.
//! [`ModDetails`] draws one of them. [`ModsView`] is the page of the main window with both.

mod ai;
mod character;
mod details;
mod dialogs;
mod marks;
mod menu;
mod page;
mod pool;
mod say;

pub use character::{Backups, CharacterMods, CharacterModsEvent, ModsTarget, SectionEdit};
pub use details::ModDetails;
pub use menu::{mod_key, mod_menu, outfit_menu, version_menu};
pub use page::{ModsEvent, ModsView};
