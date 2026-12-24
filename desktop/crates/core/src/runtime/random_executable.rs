//! Starts a program as a copy of itself under a random name, in the same folder.
//!
//! Beside each copy lies `.<name>.exe.runtime.json`, the record that makes it ours. Without a
//! record whose digest matches, a file is never touched, whatever it is called.

use std::ffi::OsString;

use crate::prelude::*;

/// Which programs start under a random name, `randomLaunch` in the configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RandomLaunch {
    pub manager: bool,
    /// The XXMI Launcher and the other loaders the manager starts.
    pub xxmi: bool,
}

impl Default for RandomLaunch {
    fn default() -> Self {
        Self { manager: true, xxmi: true }
    }
}

/// A copy ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedExecutable {
    pub source: PathBuf,
    pub executable: PathBuf,
    /// The random name without `.exe`.
    pub name: String,
    pub sha256: String,
}

/// How the manager goes on after [`start_manager`].
pub enum ManagerStart {
    /// As this process. `name` is the random name it runs under, if any.
    Stay { name: Option<String> },
    /// As another file. Give up the single-instance lock, call [`Handover::start`] and exit.
    Handover(Handover),
}

/// The file that takes over from this process.
#[must_use = "the manager does not start unless this is started"]
pub struct Handover {
    executable: PathBuf,
    arguments: Vec<OsString>,
    prepared: Option<PreparedExecutable>,
}

impl Handover {
    pub fn start(self) -> Result<()> {
        todo!()
    }
}

pub fn settings(_config: &Config) -> RandomLaunch {
    todo!()
}

/// The setting as saved, for the start of the program, before the configuration is loaded.
pub fn read_settings(_profile: &Path) -> RandomLaunch {
    todo!()
}

/// Copies `source` under a new random name and removes the copies earlier runs left.
pub fn prepare(_source: &Path) -> Result<PreparedExecutable> {
    todo!()
}

/// Removes a copy and its record. False when it is not ours or still runs.
pub fn release(_executable: &Path, _source: &Path) -> bool {
    todo!()
}

/// Runs `launch` with a random copy of `source`, and removes the copy when that fails.
pub fn launch_random<T>(_source: &Path, _launch: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    todo!()
}

/// Decides at the start of the program whether to go on under a random name.
/// Programs started from the build folder never do.
pub fn start_manager(_arguments: Vec<OsString>, _enabled: bool) -> Result<ManagerStart> {
    todo!()
}
