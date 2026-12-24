//! Publishing Mods and the tools of developer mode: the button in the bar, the password, and the
//! sheets that open from them. All of it is hidden until the developer kit is unlocked.
//!
//! The window calls [`init`] once, puts a [`DeveloperMenu`] into its bar and lists what
//! [`publishing`] has going on in the background.

mod access;
mod cloud;
mod links;
mod naming;
mod parts;
#[cfg(feature = "preview")]
pub mod preview;
mod publish;
mod publishing;
mod scope;

pub use access::DeveloperMenu;
pub use publishing::{Background, PublishTask, Publishing, Tool, publishing};

use gpui_kit::App;

/// Call after `qaqr_ui::init`.
pub fn init(cx: &mut App) {
    publishing::init(cx);
    access::init(cx);
}
