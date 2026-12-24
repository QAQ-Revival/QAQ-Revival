//! The manager's own folder beside a loader's `d3dx.ini`, and the files the loader includes from it.

use crate::prelude::*;

pub const BRIDGE_DIR: &str = "qaqm";
pub const INCLUDER_FILE: &str = "qaqm_includer.ini";
pub const KEYPRESS_FILE: &str = "qaqm_keypress.ini";
pub const ACTIVE_INCLUDE_FILE: &str = "qaqm_persist_active.ini";
/// Key bindings changed here; included after `d3dx.ini`, so they override its values.
pub const HOTKEYS_FILE: &str = "qaqm_hotkeys.ini";
pub const HOTKEYS_SECTION: &str = "IncludeHotkeys";

pub fn bridge_dir(root: &Path) -> PathBuf {
    root.join(BRIDGE_DIR)
}

/// The folder, created when missing.
pub fn ensure_bridge_dir(root: &Path) -> Result<PathBuf> {
    let folder = bridge_dir(root);
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

pub fn bridge_file(root: &Path, name: &str) -> PathBuf {
    bridge_dir(root).join(name)
}

/// Where older managers kept saved values.
pub fn state_dir(root: &Path) -> PathBuf {
    bridge_dir(root).join("cache")
}

/// `qaqm_state_….ini`.
pub fn is_state_file(_name: &str) -> bool {
    todo!()
}

/// The section that includes a state file.
pub fn state_include_section(_file_name: &str) -> String {
    todo!()
}

/// The text with an include of `target`, added in its own section when there is none.
pub fn ensure_include_entry(_content: &str, _section: &str, _target: &str) -> String {
    todo!()
}

/// The text without that section.
pub fn remove_include_entry(_content: &str, _section: &str) -> String {
    todo!()
}

/// Writes the text with line feeds unless the file already says the same. True when written.
pub fn write_file_if_changed(_file: &Path, _content: &str) -> Result<bool> {
    todo!()
}
