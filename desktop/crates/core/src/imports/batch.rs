//! Unpacking and installing what the review of an import lists.

use std::collections::BTreeMap;

use super::{ImportItem, ImportRequest, ImportResult, PreparedImport};
use crate::prelude::*;

/// The analysis of one item goes on.
pub static PREPARE_PROGRESS: Topic<PrepareProgress> = Topic::new();
/// The install goes on.
pub static INSTALL_PROGRESS: Topic<InstallProgress> = Topic::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrepareStatus {
    #[default]
    Pending,
    Running,
    Done,
    Skipped,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrepareProgress {
    /// The position of the item in the review.
    pub index: usize,
    pub total: usize,
    pub status: PrepareStatus,
    pub message: String,
    pub current_bytes: u64,
    /// 0 while the amount of work is not known.
    pub total_bytes: u64,
    /// The Mod's own name, once it is known.
    pub name: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstallProgress {
    pub current: usize,
    pub total: usize,
    pub mod_name: String,
    /// Set when an item is finished.
    pub success: Option<bool>,
}

/// An archive only its password opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PasswordQuestion {
    /// The position of the item in the review.
    pub index: usize,
    pub name: String,
    /// The last password did not fit.
    pub wrong: bool,
}

/// The analysis of a review: unpacks every archive, then asks once for all missing passwords.
pub struct Preparation {
    #[expect(dead_code, reason = "used once the bodies are written")]
    items: Vec<ImportItem>,
}

impl Preparation {
    pub fn new(items: Vec<ImportItem>) -> Self {
        Self { items }
    }

    /// Works on everything still open and returns the archives that need a password. Nothing left
    /// to ask means it is finished. Progress goes to [`PREPARE_PROGRESS`].
    pub fn run(&mut self) -> Vec<PasswordQuestion> {
        todo!()
    }

    /// How many items are ready to install.
    pub fn ready(&self) -> usize {
        todo!()
    }

    /// Passwords by index. The archives without one are left out of the import. Call
    /// [`run`](Self::run) again afterwards.
    pub fn answer(&mut self, _passwords: BTreeMap<usize, String>) {
        todo!()
    }

    /// One result per item, in order.
    pub fn finish(self) -> Vec<PreparedImport> {
        todo!()
    }
}

/// Removes unpacked archives of a review that was closed without installing.
pub fn discard(_prepared: &[PathBuf]) {
    todo!()
}

/// Installs the requests one after another and returns their outcomes, and after them the shared
/// scripts that had to be installed for the split folders. A failure does not stop the others.
pub fn install(_requests: Vec<ImportRequest>) -> Vec<ImportResult> {
    todo!()
}
