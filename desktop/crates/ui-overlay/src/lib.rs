//! The window over the game: what the character on screen wears, and everything else one wants to
//! change without leaving the game.
//!
//! [`OverlayWindow`] is all the program needs. It makes the native windows ahead, shows them when
//! the hotkey asks for them, and stands them where [`qaqr_core::overlay::window`] says.

mod characters;
mod chrome;
mod controls;
mod dlss5;
mod mods;
mod native;
mod presets;
mod say;
mod settings;
mod side;
#[cfg(feature = "driver")]
mod stage;
mod state;
mod view;
mod window;

#[cfg(feature = "driver")]
pub use stage::Stage;
pub use window::OverlayWindow;
