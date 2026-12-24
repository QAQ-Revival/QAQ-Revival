//! The values of Mod variables that are remembered between two starts of a game.

mod browser;
mod summary;
mod variables;

pub use browser::PersistBrowser;
pub use summary::PersistSummary;

use qaqr_ui::prelude::*;

/// The section of the settings that holds a [`PersistBrowser`].
pub const SECTION: &str = "persist";

/// A Mod whose remembered values are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersistTarget {
    pub game_id: SharedString,
    pub character: SharedString,
    /// `Mod::name`.
    pub name: SharedString,
}

/// What the browser shows next. It takes the target out.
#[derive(Default)]
struct Requested(Option<PersistTarget>);

impl Global for Requested {}

/// Opens the settings at the remembered values of a Mod.
pub fn open_manager(target: PersistTarget, cx: &mut App) {
    cx.set_global(Requested(Some(target)));
    session::open(Route::Settings(Some(SECTION.into())), cx);
}
