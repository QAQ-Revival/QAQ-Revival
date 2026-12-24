//! The files that let a 3DMigoto loader read keys while the game is not in front, and that bring
//! remembered Mod states and changed loader keys into its configuration.
//!
//! `d3dx.ini` includes `qaqm\qaqm_includer.ini`, which includes everything else of the manager.
//! The game reads them when it starts.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
};

use anyhow::{Context, Result};
use regex::{Captures, Regex};

use super::activity;
use crate::{
    games::{environment, settings},
    persist::{layout, service},
    support::config::{self, Fields},
};

/// Loader folders whose bridge was written since the manager started.
static PREPARED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

static BRIDGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*include\s*=\s*qaqm[/\\]qaqm_includer\.ini[^\S\n]*\r?$").expect("the pattern is constant")
});

fn bridge_target() -> String {
    format!("{}\\{}", layout::BRIDGE_DIR, layout::INCLUDER_FILE)
}

/// Whether this `d3dx.ini` includes the manager's files.
pub fn includes_bridge(d3dx: &str) -> bool {
    BRIDGE.is_match(d3dx)
}

/// Writes the bridge of the current game. Call it before the loader starts and after an import.
/// Fails when the remembered Mod states cannot be prepared; a file that cannot be written is
/// logged, since the game plays without it.
pub fn ensure_bridge_for_active_game() -> Result<()> {
    let game_id = settings::active_game_id();
    let Some(loader) = environment::loader_environment(&game_id) else { return Ok(()) };
    activity::prepare(None);
    service::prepare(&game_id, Default::default())?;
    let mut prepared = PREPARED.lock().unwrap_or_else(PoisonError::into_inner);
    let prepared = prepared.get_or_insert_default();
    if prepared.contains(&loader.root) {
        if is_intact(&loader.root, &loader.d3dx) {
            return Ok(());
        }
        log::info!("the bridge of {} is incomplete and written again", loader.root.display());
        prepared.remove(&loader.root);
    }
    let folder = layout::ensure_bridge_dir(&loader.root).and_then(|_| write_bridge(&loader.root));
    let config = write_config(&loader.d3dx);
    let failures = [folder, config].into_iter().filter_map(Result::err).inspect(|error| log::warn!("{error:#}")).count();
    if failures == 0 {
        prepared.insert(loader.root);
    }
    Ok(())
}

/// A game update or another program may have replaced the files.
fn is_intact(root: &Path, d3dx: &Path) -> bool {
    [layout::KEYPRESS_FILE, layout::INCLUDER_FILE].iter().all(|name| layout::bridge_file(root, name).exists())
        // One that cannot be read now is left alone.
        && fs::read(d3dx).map_or(true, |bytes| includes_bridge(&String::from_utf8_lossy(&bytes)))
}

fn write_bridge(root: &Path) -> Result<()> {
    let file = |name| layout::bridge_file(root, name);
    layout::write_file_if_changed(&file(layout::KEYPRESS_FILE), "[System]\ncheck_foreground_window = 0\n")?;
    match fs::OpenOptions::new().write(true).create_new(true).open(file(layout::ACTIVE_INCLUDE_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error.into()),
        _ => {}
    }
    let includer = file(layout::INCLUDER_FILE);
    let current = fs::read(&includer).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    let mut next = layout::ensure_include_entry(&current, "IncludeKeypress", layout::KEYPRESS_FILE);
    next = layout::ensure_include_entry(&next, "IncludePersistBridgeActive", layout::ACTIVE_INCLUDE_FILE);
    // The game shows a warning for an include of a file that is not there.
    next = if file(layout::HOTKEYS_FILE).exists() {
        layout::ensure_include_entry(&next, layout::HOTKEYS_SECTION, layout::HOTKEYS_FILE)
    } else {
        layout::remove_include_entry(&next, layout::HOTKEYS_SECTION)
    };
    if current.replace("\r\n", "\n").trim() != next.trim() {
        fs::write(&includer, next).with_context(|| includer.display().to_string())?;
    }
    Ok(())
}

/// Adds the bridge to `d3dx.ini`, after a copy of the file as it was is kept beside it.
fn write_config(d3dx: &Path) -> Result<()> {
    let original = String::from_utf8_lossy(&fs::read(d3dx)?).into_owned();
    let Some(next) = with_bridge(&original) else { return Ok(()) };
    let mut backup = d3dx.as_os_str().to_owned();
    backup.push(".qaqmbak");
    if !Path::new(&backup).exists() {
        fs::copy(d3dx, &backup)?;
    }
    fs::write(d3dx, next).with_context(|| d3dx.display().to_string())
}

/// `d3dx.ini` with the include in it, or nothing when it is fine as it is. The loader reads only
/// one `[Include]` section, so several are joined.
fn with_bridge(original: &str) -> Option<String> {
    static SECTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?im)^\[Include\]").expect("the pattern is constant"));
    static LEGACY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^(\s*include\s*=\s*)qaqm_includer\.ini([^\S\n]*)$").expect("the pattern is constant")
    });
    let mut text = original.replace("\r\n", "\n");
    let several = SECTION.find_iter(&text).nth(1).is_some();
    if several {
        text = join_includes(&text);
    }
    if includes_bridge(&text) {
        return several.then_some(text);
    }
    let target = bridge_target();
    // Earlier versions kept the includer beside d3dx.ini.
    if LEGACY.is_match(&text) {
        return Some(LEGACY.replace(&text, |found: &Captures| format!("{}{target}{}", &found[1], &found[2])).into_owned());
    }
    if let Some(section) = SECTION.find(&text) {
        text.insert_str(section.end(), &format!("\ninclude = {target}"));
        return Some(text);
    }
    Some(format!("{}\n\n[Include]\ninclude = {target}\n", text.trim_end()))
}

/// One `[Include]` section at the end with every line of the others once.
fn join_includes(text: &str) -> String {
    let (mut kept, mut included) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    let mut inside = false;
    for line in text.split('\n') {
        if line.starts_with('[') {
            inside = line.to_ascii_lowercase().starts_with("[include]");
            if inside {
                continue;
            }
        }
        if !inside {
            kept.push(line);
        } else if !line.trim().is_empty() && seen.insert(line.trim().to_lowercase()) {
            included.push(line.trim());
        }
    }
    format!("{}\n\n[Include]\n{}\n", kept.join("\n").trim_end(), included.join("\n"))
}

/// Lets the current game's loader read keys while another window is in front, or not. Only this
/// setting is touched: the rest of the bridge is written when a game starts.
pub fn set_background_keypress(enabled: bool) {
    let Some(loader) = environment::loader_environment(&settings::active_game_id()) else { return };
    let result = layout::ensure_bridge_dir(&loader.root).and_then(|folder| {
        let file = folder.join(layout::KEYPRESS_FILE);
        let current = match fs::read(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            bytes => bytes?,
        };
        Ok(fs::write(&file, with_background_keys(&String::from_utf8_lossy(&current), enabled))?)
    });
    if let Err(error) = result {
        log::warn!("background keys were not switched: {error:#}");
    }
}

fn with_background_keys(content: &str, enabled: bool) -> String {
    const SETTING: &str = "check_foreground_window";
    let value = format!("{SETTING} = {}", u8::from(!enabled));
    let mut lines: Vec<&str> = content.lines().filter(|line| !line.is_empty()).collect();
    if !lines.first().is_some_and(|line| line.trim_start().to_ascii_lowercase().starts_with("[system]")) {
        lines = vec!["[System]"];
    }
    let is_setting = |line: &str| line.split_once('=').is_some_and(|(name, _)| name.trim() == SETTING);
    match lines.iter_mut().find(|line| is_setting(line)) {
        Some(line) => *line = &value,
        None => lines.push(&value),
    }
    lines.join("\n") + "\n"
}

/// The settings ask for reloads from the overlay or a preset, which need background keys.
pub fn wants_background_keypress() -> bool {
    config::read(|config| {
        config.flag("overlayAutoReloadEnabled", false) || config.flag("overlayPresetAutoReloadEnabled", false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const INCLUDE: &str = "include = qaqm\\qaqm_includer.ini";

    #[test]
    fn the_include_is_added_once_wherever_it_fits() {
        for (before, after) in [
            ("[Loader]\r\nx = 1\r\n", format!("[Loader]\nx = 1\n\n[Include]\n{INCLUDE}\n")),
            ("[Include]\ninclude_recursive = Mods\n[System]\n", format!("[Include]\n{INCLUDE}\ninclude_recursive = Mods\n[System]\n")),
            ("[Include]\n include = QAQM_includer.ini \n", format!("[Include]\n {INCLUDE} \n")),
        ] {
            let next = with_bridge(before).unwrap();
            assert_eq!(next, after);
            assert_eq!(with_bridge(&next), None);
            assert_eq!(with_bridge(&next.replace('\n', "\r\n")), None);
        }
        assert_eq!(with_bridge("[include]\ninclude = qaqm/qaqm_includer.ini"), None);
    }

    #[test]
    fn several_include_sections_become_one() {
        let text = format!("[Include]\ninclude_recursive = Mods\n{INCLUDE}\n\n[Loader]\nx = 1\n\n[include]\n{INCLUDE}\ninclude = extra.ini\n[Includes]\ny = 2\n");
        let joined = format!("[Loader]\nx = 1\n\n[Includes]\ny = 2\n\n[Include]\ninclude_recursive = Mods\n{INCLUDE}\ninclude = extra.ini\n");
        assert_eq!(with_bridge(&text).unwrap(), joined);
        assert_eq!(with_bridge(&joined), None);
    }

    #[test]
    fn background_keys_switch_one_line() {
        assert_eq!(with_background_keys("", true), "[System]\ncheck_foreground_window = 0\n");
        assert_eq!(with_background_keys("junk\n", false), "[System]\ncheck_foreground_window = 1\n");
        assert_eq!(
            with_background_keys("[System]\r\ncheck_foreground_window=1\r\nother = 2\r\n", true),
            "[System]\ncheck_foreground_window = 0\nother = 2\n"
        );
    }
}
