//! The manager's log. `info!`, `warn!` and `error!` go to its files too; [`event`] adds an entry
//! with an area and details, as the logs page shows them.

use std::{path::PathBuf, sync::OnceLock};

use serde::Serialize;

pub use super::history::{Area, History, Level};

pub fn directory() -> PathBuf {
    super::paths::profile_dir().join("logs")
}

pub fn history() -> &'static History {
    static HISTORY: OnceLock<History> = OnceLock::new();
    HISTORY.get_or_init(|| History::new(directory()))
}

/// Installs the `log` backend and records panics. Call it once, before anything logs.
pub fn initialize() {
    todo!()
}

/// Records an operation. Details may hold local paths and archive passwords, so they go to the
/// user's own files only. Text is written as it is, everything else as indented JSON; `()` adds
/// no details.
pub fn event(_area: Area, _level: Level, _title: impl AsRef<str>, _detail: impl Serialize) {
    todo!()
}
