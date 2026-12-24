//! The list of pages at the left: the current game's modules, then the program's.

pub mod modules;
mod search;
mod view;

pub(crate) use search::{Hit, find};
