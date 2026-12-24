//! The manager's own folder beside a loader's `d3dx.ini`, and the files the loader includes from it.

use std::fs;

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
    fs::create_dir_all(&folder)?;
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
pub fn is_state_file(name: &str) -> bool {
    let name = name.to_lowercase();
    name.strip_prefix("qaqm_state_").and_then(|rest| rest.strip_suffix(".ini")).is_some_and(|id| !id.is_empty())
}

/// The section that includes a state file.
pub fn state_include_section(file_name: &str) -> String {
    let stem = match file_name.len().checked_sub(4) {
        Some(end) if file_name.get(end..).is_some_and(|end| end.eq_ignore_ascii_case(".ini")) => &file_name[..end],
        _ => file_name,
    };
    let mut section = String::from("IncludePersistBridge_");
    let mut gap = false;
    for letter in stem.chars() {
        if letter.is_ascii_alphanumeric() {
            section.push(letter);
        } else if !gap {
            section.push('_');
        }
        gap = !letter.is_ascii_alphanumeric();
    }
    section
}

/// The file an `include = …` line names.
pub(super) fn included(line: &str) -> Option<&str> {
    let (field, value) = line.split_once('=')?;
    let value = value.trim();
    (field.trim().eq_ignore_ascii_case("include") && !value.is_empty()).then_some(value)
}

/// The text with an include of `target`, added in its own section when there is none.
pub fn ensure_include_entry(content: &str, section: &str, target: &str) -> String {
    let text = content.replace("\r\n", "\n");
    if text.lines().filter_map(included).any(|name| name.eq_ignore_ascii_case(target)) {
        return if text.ends_with('\n') { text } else { text + "\n" };
    }
    let block = format!("[{section}]\ninclude = {target}\n");
    match text.trim_end() {
        "" => block,
        text => format!("{text}\n\n{block}"),
    }
}

/// The text without that section.
pub fn remove_include_entry(content: &str, section: &str) -> String {
    let text = content.replace("\r\n", "\n");
    let mut kept = Vec::new();
    let mut skipping = false;
    for line in text.split('\n') {
        let header = line.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']'));
        if let Some(name) = header {
            skipping = name.eq_ignore_ascii_case(section);
        }
        if !skipping {
            kept.push(line);
        }
    }
    let mut text = kept.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    match text.trim_end() {
        "" => String::new(),
        text => format!("{text}\n"),
    }
}

/// Writes the text with line feeds unless the file already says the same. True when written.
pub fn write_file_if_changed(file: &Path, content: &str) -> Result<bool> {
    let text = content.replace("\r\n", "\n");
    if fs::read(file).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).replace("\r\n", "\n") == text) {
        return Ok(false);
    }
    fs::write(file, text).with_context(|| file.display().to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_include_is_added_once_and_taken_out_with_its_section() {
        let once = ensure_include_entry("[Other]\r\nx = 1\r\n\r\n", "IncludeHotkeys", "qaqm\\a.b.ini");
        assert_eq!(once, "[Other]\nx = 1\n\n[IncludeHotkeys]\ninclude = qaqm\\a.b.ini\n");
        assert_eq!(ensure_include_entry(&once, "IncludeHotkeys", "QAQM\\A.B.ini"), once);
        assert_eq!(remove_include_entry(&once, "includehotkeys"), "[Other]\nx = 1\n");
        assert_eq!(remove_include_entry("[IncludeHotkeys]\ninclude = x\n", "IncludeHotkeys"), "");
        assert_eq!(state_include_section("qaqm_state_a--1.INI"), "IncludePersistBridge_qaqm_state_a_1");
        assert!(is_state_file("QAQM_state_a1.ini") && !is_state_file("qaqm_state_.ini"));
    }
}
