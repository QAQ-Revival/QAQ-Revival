//! Which programs run, asked of the kernel. Unlike a process list of another program this also names the file of
//! one that runs as administrator while the manager does not.

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunningProgram {
    pub name: String,
    pub pid: u32,
    /// Nothing when Windows does not tell, as for some protected processes.
    pub file: Option<PathBuf>,
}

/// The running programs with one of `names`, whatever their case.
pub fn running_programs(_names: &[&str]) -> Result<Vec<RunningProgram>> {
    todo!()
}

/// Whether a program with one of these names runs. A listing that fails counts as not running.
pub fn any_running(names: &[&str]) -> bool {
    running_programs(names).is_ok_and(|programs| !programs.is_empty())
}
