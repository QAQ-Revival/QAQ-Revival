//! Runs the Python scripts of the developer kit and reads the JSON lines they print.

use std::ffi::OsString;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    #[default]
    Info,
    Warn,
    Error,
    Success,
    Progress,
}

/// One line of a script, or its end.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptOutput {
    /// A JSON object the script printed.
    Message(Map<String, Value>),
    Log { message: String, level: LogLevel },
    /// The script ended, with -1 when it could not be started.
    Finished { exit_code: i32 },
}

#[derive(Clone, Debug)]
pub struct ScriptRun {
    pub python: String,
    pub script: PathBuf,
    pub arguments: Vec<OsString>,
    pub environment: Vec<(String, OsString)>,
}

/// A script that is running.
#[derive(Clone, Debug)]
pub struct ScriptProcess {
    pub pid: u32,
}

impl ScriptProcess {
    /// Ends the script and everything it started.
    pub fn stop(&self) -> Result<()> {
        todo!()
    }
}

/// Starts a script. `output` is called from another thread for each line and once at the end.
pub fn run(_run: ScriptRun, _output: impl Fn(ScriptOutput) + Send + Sync + 'static) -> Result<ScriptProcess> {
    todo!()
}
