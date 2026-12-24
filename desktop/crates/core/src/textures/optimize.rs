//! Rewrites textures in place, one backed-up run at a time.
//!
//! An original is copied and verified before it is touched; each file is swapped in by renaming a
//! finished copy beside it; a failure or a cancel puts every file of the run back and verifies it.

use crate::prelude::*;

/// Whether textures can be converted here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConverterStatus {
    Ready { label: String },
    /// `texconv.exe` is not in the installation.
    Missing,
    /// It is not the file the manager was built with.
    WrongChecksum,
}

/// One kept run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunSummary {
    /// Empty when nothing was converted, so there is nothing to put back.
    pub run_id: String,
    pub created_at: String,
    pub status: RunStatus,
    pub replaced: usize,
    pub skipped: usize,
    pub size_before: u64,
    pub size_after: u64,
}

/// `settings.textures.runStatus.<name>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    #[default]
    Running,
    Completed,
    /// Undone, except for files that could not be put back.
    RollbackFailed,
    RolledBack,
    PartlyRestored,
    Restored,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub restored: usize,
    pub failed: usize,
    /// Files changed since the run, which were left alone.
    pub conflicts: Vec<PathBuf>,
}
