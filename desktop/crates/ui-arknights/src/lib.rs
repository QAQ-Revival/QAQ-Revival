//! The Arknights library: operators by part, stories, name cards, previews.
//!
//! The manager shows [`ArknightsPage::new`], the window in the game the same pages in one column
//! with [`ArknightsPage::compact`]. Both draw from [`ArknightsLibrary`]. Call [`host_reviews`]
//! once for the main window, so that imports can ask there.

mod actions;
mod compare;
mod library;
mod page;
mod part;
mod preview;
mod sound;
mod thumb;
mod tools;

pub use actions::Operations;
pub use compare::host_reviews;
pub use library::{ArknightsEvent, ArknightsLibrary, Directory};
pub use page::{ArknightsPage, CompactOptions, Focus, Links, Target, open};
pub use part::{PartScope, PartView, QualitySwitch, Related};
pub use preview::{Place, PreviewEvent, PreviewOptions, Previewer, open_file, stop_sounds};
pub use thumb::{Subject, Thumb};
