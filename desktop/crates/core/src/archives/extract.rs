//! Unpacking archives with the programs that come with the manager.

use std::ffi::OsStr;

use crate::prelude::*;

/// The code of the error for a missing or wrong password. Only [`Purpose::Batch`] asks for one.
pub const PASSWORD_REQUIRED: &str = "ARCHIVE_PASSWORD";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Purpose {
    /// One Mod.
    #[default]
    Mod,
    /// The analysis of an import, which can ask the user for a password.
    Batch,
    /// Files of a loader; only the texts of the errors differ.
    Update,
}

#[derive(Clone)]
pub struct ExtractOptions {
    /// Drops a folder that holds everything else. The folder of an integrated pack stays.
    pub flatten: bool,
    pub purpose: Purpose,
    pub password: Option<String>,
    pub cancel: task::CancelToken,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self { flatten: true, purpose: Purpose::Mod, password: None, cancel: Default::default() }
    }
}

/// What a console program answered.
#[derive(Clone, Debug, Default)]
pub struct ToolOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Unpacks `archive` into `target`, which is created when missing: RAR and self-extracting files
/// with UnRAR, everything else with 7-Zip and then Bandizip if it is installed.
pub fn extract(_archive: &Path, _target: &Path, _options: &ExtractOptions) -> Result<()> {
    todo!()
}

/// Moves the contents of a single folder up, unless it is `Mods` or wraps an integrated pack.
pub fn flatten_single_subfolder(_folder: &Path) {
    todo!()
}

/// Runs an unpacking program without a window and waits for it. The password goes to its input,
/// never to its command line, and never to the log.
pub fn run_tool(
    _program: &Path,
    _arguments: &[&OsStr],
    _password: Option<&str>,
    _cancel: &task::CancelToken,
) -> Result<ToolOutput> {
    todo!()
}
