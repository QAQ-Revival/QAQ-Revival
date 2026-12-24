//! The manager's log files, `manager-<day>.log`, and the pages that show them.
//!
//! An entry is `[2026-01-31 08:00:00.000] [INFO] [area] title` with the time in UTC, followed by
//! the lines of its detail.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    Import,
    Mod,
    Settings,
    Game,
    #[default]
    System,
}

impl Area {
    pub const ALL: [Self; 5] = [Self::Import, Self::Mod, Self::Settings, Self::Game, Self::System];

    pub fn name(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Mod => "mod",
            Self::Settings => "settings",
            Self::Game => "game",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Level {
    #[default]
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LogFilter {
    pub area: Option<Area>,
    pub level: Option<Level>,
    pub query: String,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Milliseconds since 1970.
    pub time: i64,
    pub level: Level,
    pub area: Area,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    /// At most a hundred entries, newest first.
    pub rows: Vec<LogEntry>,
    pub more: bool,
    /// How many days are kept; 0 keeps everything.
    pub days: u32,
}

/// The days a log may be kept for. 0 keeps everything.
pub const RETENTION_CHOICES: [u32; 4] = [0, 3, 7, 30];

pub struct History {
    directory: PathBuf,
}

impl History {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self { directory: directory.into() }
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    /// Reads how long to keep logs and drops older files.
    pub fn initialize(&self) -> Result<()> {
        todo!()
    }
    /// Adds one entry. Writing happens on a thread of its own.
    pub fn append(&self, _entry: String) {
        todo!()
    }
    /// Waits until everything appended so far is on disk.
    pub fn flush(&self) {
        todo!()
    }
    pub fn list(&self, _filter: &LogFilter) -> Result<LogPage> {
        todo!()
    }
    pub fn set_retention(&self, _days: u32) -> Result<u32> {
        todo!()
    }
    pub fn clear(&self) -> Result<()> {
        todo!()
    }
    /// Writes every matching entry to a text file and returns how many there were.
    pub fn export(&self, _filter: &LogFilter, _destination: &Path) -> Result<usize> {
        todo!()
    }
}
