//! Which programs run, asked of the kernel. Unlike a process list of another program this also names the file of
//! one that runs as administrator while the manager does not.

use crate::{
    prelude::*,
    system::windows::{process_file, processes},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunningProgram {
    pub name: String,
    pub pid: u32,
    /// Nothing when Windows does not tell, as for some protected processes.
    pub file: Option<PathBuf>,
}

/// The running programs with one of `names`, whatever their case.
pub fn running_programs(names: &[&str]) -> Result<Vec<RunningProgram>> {
    let wanted: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let found = processes()?.into_iter().filter(|process| wanted.contains(&process.name.to_lowercase()));
    Ok(found.map(|process| RunningProgram { file: process_file(process.pid), pid: process.pid, name: process.name }).collect())
}

/// Whether a program with one of these names runs. A listing that fails counts as not running.
pub fn any_running(names: &[&str]) -> bool {
    running_programs(names).is_ok_and(|programs| !programs.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_listed_with_its_file() {
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_string_lossy().to_uppercase();
        let found = running_programs(&[&name, "no-such-program.exe"]).unwrap();
        let this = found.iter().find(|program| program.pid == std::process::id()).unwrap();
        assert!(paths::same(this.file.as_ref().unwrap(), &file));
    }
}
