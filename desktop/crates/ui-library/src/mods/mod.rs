//! The Mods of one character: their pictures, switching them, and everything about one of them.
//!
//! [`CharacterMods`] holds the data and carries out what the user asks for; it draws nothing.
//! [`ModDetails`] draws one of them. [`ModsView`] is the page of the main window with both.

mod data;
mod details;
mod view;

pub use data::{CharacterMods, ModsTarget};
pub use details::ModDetails;
pub use view::{ModsEvent, ModsView};
