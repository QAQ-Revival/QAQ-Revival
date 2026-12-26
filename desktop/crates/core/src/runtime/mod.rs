//! Where the program and its data live, and its updates.

pub mod data_paths;
pub mod executable_name;
pub mod managed_paths;
pub mod path_report;
pub mod random_executable;
pub mod single_instance;
pub mod software_update;
pub mod software_updates;

/// Stable paths used by shortcuts and the update worker. The compatibility archive
/// carries the full manager under the old name until its next update.
pub const PROGRAM: &str = "Mira.exe";
pub const LEGACY_PROGRAM: &str = "QAQ-Revival.exe";

pub fn manager_path(folder: &std::path::Path) -> std::path::PathBuf {
    let program = folder.join(PROGRAM);
    if program.is_file() { program } else { folder.join(LEGACY_PROGRAM) }
}
