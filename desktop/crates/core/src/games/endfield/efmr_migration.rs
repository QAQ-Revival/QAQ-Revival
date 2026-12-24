//! The move of those who ran the native Vulkan runtime as EFMI's `d3d11.dll`, before it became EFMR.
//! Each step can run again: a later start finishes what an interrupted one left.
//!
//! 1. EFMR is installed into its folder.
//! 2. The runtime's settings and saved values go there under EFMR's names. One that is there stays.
//! 3. Every Mod that runtime loaded goes there, with what the manager keeps by its path.
//! 4. EFMR becomes the game's loader and is switched on.
//! 5. EFMI gets its DX11 runtime back. When only this fails it is tried again on the next start.

use std::{fs, sync::LazyLock};

use regex::Regex;

use super::present_method::Vendor;
use crate::{
    characters::shelves,
    install::mi_forks::{RuntimeBackend, runtime_backend},
    prelude::*,
    support::paths,
    system::files::copy_directory_recursive,
};

const SETTINGS: [(&str, &str); 7] = [
    ("ef-vulkan-uid.ini", "efmr-uid.ini"),
    ("ef-vulkan-names.ini", "efmr-names.ini"),
    ("ef-vulkan-options.ini", "efmr-options.ini"),
    ("ef-vulkan-hdr.ini", "efmr-hdr.ini"),
    ("ef-vulkan-camera.ini", "efmr-camera.ini"),
    ("ef-vulkan-hunting.ini", "efmr-hunting.ini"),
    ("ef-vulkan-user.ini", "efmr-user.ini"),
];
const SAVED_VALUES: &str = "d3dx_user.ini";
const NOT_SAME_DEVICE: i32 = 17;

/// What the move needs of the rest of the manager.
pub(super) trait MigrationHost {
    fn assert_stopped(&self) -> Result<()>;
    fn install(&self) -> Result<()>;
    /// Carries what the manager keeps by a Mod's path to its new one.
    fn relocate(&self, from_mods: &Path, to_mods: &Path, from: &Path, to: &Path) -> Result<()>;
    fn restore_dx11(&self) -> Result<()>;
    /// The steps up to the fourth are done.
    fn is_done(&self) -> bool;
    fn finish(&self) -> Result<()>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Migrated {
    /// `<character>/<Mod>`
    pub mods: Vec<String>,
    /// EFMI has its DX11 runtime again.
    pub restored: bool,
}

pub(super) fn has_legacy_runtime(efmi: &Path) -> bool {
    fs::read(efmi.join("d3d11.dll")).is_ok_and(|bytes| runtime_backend(&bytes) == RuntimeBackend::VulkanNative)
}

fn move_path(source: &Path, target: &Path) -> Result<()> {
    match fs::rename(source, target) {
        Err(error) if error.raw_os_error() == Some(NOT_SAME_DEVICE) => {}
        result => return Ok(result?),
    }
    if source.is_dir() {
        copy_directory_recursive(source, target)?;
        fs::remove_dir_all(source)?;
    } else {
        fs::copy(source, target)?;
        fs::remove_file(source)?;
    }
    Ok(())
}

/// The file EFMI saves values in, which `d3dx.ini` can name.
fn saved_values_file(efmi: &Path) -> PathBuf {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?im)^[ \t]*user_config[ \t]*=[ \t]*([^;\r\n]+)").expect("a valid pattern"));
    let configuration = fs::read(efmi.join("d3dx.ini")).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let configuration = configuration.unwrap_or_default();
    let name = NAME.captures(&configuration).map_or("", |found| found.get(1).map_or("", |name| name.as_str().trim()));
    let plain = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..";
    efmi.join(if plain { name } else { SAVED_VALUES })
}

fn move_settings(efmi: &Path, efmr: &Path) -> Result<()> {
    fs::create_dir_all(efmr)?;
    for (from, to) in SETTINGS {
        let (source, target) = (efmi.join(from), efmr.join(to));
        if !source.exists() {
            continue;
        }
        if target.exists() {
            info!("[EFMR] Keeping {to}; {from} stays in EFMI");
        } else {
            move_path(&source, &target)?;
        }
    }
    // The runtime's own file holds only what differs from the values EFMI saved, and reads those as its
    // base. EFMI goes on writing its file, so EFMR gets a copy.
    let (saved, base) = (saved_values_file(efmi), efmr.join(SAVED_VALUES));
    if saved.exists() && !base.exists() {
        fs::copy(saved, base)?;
    }
    Ok(())
}

fn enabled_folders(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect()
}

/// The Mods the native runtime loaded: the enabled folders, libraries without a manifest included.
fn move_mods(host: &impl MigrationHost, efmi_mods: &Path, efmr_mods: &Path) -> Result<Vec<String>> {
    let mut moved = Vec::new();
    let is_off = |name: &str, prefix: &str| name.to_lowercase().starts_with(prefix);
    for item in shelves::items(efmi_mods)?.into_iter().filter(|item| !is_off(&item.name, "disabled")) {
        let group = &item.name;
        for name in enabled_folders(&item.root).into_iter().filter(|name| !is_off(name, "disabled_")) {
            let folder = shelves::new_root(efmr_mods, group, item.place.as_ref())?;
            let (source, target) = (item.root.join(&name), folder.join(&name));
            if target.exists() {
                warn!("[EFMR] Not moving {group}/{name}: EFMR already has a folder of that name");
                continue;
            }
            fs::create_dir_all(&folder)?;
            move_path(&source, &target)?;
            if let Err(error) = host.relocate(efmi_mods, efmr_mods, &source, &target) {
                // Without its saved states the Mod would start over, so it goes back until the next attempt.
                warn!("[EFMR] Moving the saved states of {group}/{name} failed, the Mod stays in EFMI: {error:#}");
                move_path(&target, &source)?;
                continue;
            }
            moved.push(format!("{group}/{name}"));
        }
    }
    Ok(moved)
}

/// Nothing when EFMI does not hold the native runtime.
pub(super) fn migrate(host: &impl MigrationHost, efmi: &Path, efmi_mods: Option<&Path>, efmr: &Path) -> Result<Option<Migrated>> {
    if !has_legacy_runtime(efmi) {
        return Ok(None);
    }
    host.assert_stopped()?;
    let mut mods = Vec::new();
    if !host.is_done() {
        host.install()?;
        move_settings(efmi, efmr)?;
        if let Some(efmi_mods) = efmi_mods.filter(|folder| !paths::same(folder, efmr.join("Mods"))) {
            mods = move_mods(host, efmi_mods, &efmr.join("Mods"))?;
        }
        host.finish()?;
    }
    let restored = host.restore_dx11();
    if let Err(error) = &restored {
        warn!("[EFMR] EFMI keeps the native runtime until the next start: {error:#}");
    }
    Ok(Some(Migrated { mods, restored: restored.is_ok() }))
}

/// EFMR runs on NVIDIA only. As a default nobody picked it gives way to EFMI on another card; an unknown
/// one changes nothing.
pub(super) fn falls_back_to_efmi(is_efmr: bool, was_picked: bool, vendor: Vendor) -> bool {
    is_efmr && !was_picked && vendor == Vendor::Other
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Host {
        running: Cell<bool>,
        done: Cell<bool>,
        fails_dx11: Cell<bool>,
        /// The Mod whose saved states cannot be moved.
        stuck: RefCell<String>,
        steps: RefCell<Vec<String>>,
        runtime: PathBuf,
    }

    impl MigrationHost for Host {
        fn assert_stopped(&self) -> Result<()> {
            ensure!(!self.running.get(), "game running");
            Ok(())
        }
        fn install(&self) -> Result<()> {
            self.steps.borrow_mut().push("install".into());
            Ok(())
        }
        fn relocate(&self, _: &Path, to_mods: &Path, _: &Path, to: &Path) -> Result<()> {
            ensure!(to.exists(), "moved first");
            let name = to.strip_prefix(to_mods)?.to_string_lossy().into_owned();
            ensure!(name != *self.stuck.borrow(), "locked");
            Ok(())
        }
        fn restore_dx11(&self) -> Result<()> {
            ensure!(!self.fails_dx11.get(), "no DX11 runtime");
            Ok(fs::write(&self.runtime, "dx11")?)
        }
        fn is_done(&self) -> bool {
            self.done.get()
        }
        fn finish(&self) -> Result<()> {
            self.done.set(true);
            Ok(())
        }
    }

    #[test]
    fn settings_and_enabled_mods_move_and_an_interrupted_move_goes_on() {
        let folder = tempfile::tempdir().unwrap();
        let (efmi, efmr) = (folder.path().join("EFMI"), folder.path().join("EFMR"));
        let write = |file: &str, text: &str| {
            let file = folder.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        let native: Vec<u8> = "QAQ-Revival/EF-Vulkan-Libs".encode_utf16().flat_map(u16::to_le_bytes).collect();
        write("EFMI/d3d11.dll", "");
        let host = Host { runtime: efmi.join("d3d11.dll"), ..Default::default() };
        let run = || migrate(&host, &efmi, Some(&efmi.join("Mods")), &efmr);
        assert_eq!(run().unwrap(), None);
        fs::write(&host.runtime, native).unwrap();
        write("EFMI/d3dx.ini", "[Include]\r\n user_config = mine.ini ; saved\r\n");
        write("EFMI/mine.ini", "$a = 1");
        write("EFMI/ef-vulkan-options.ini", "[native]");
        write("EFMI/ef-vulkan-uid.ini", "old");
        write("EFMR/efmr-uid.ini", "new");
        for name in ["A/Coat", "A/DISABLED_Old", "A/Hat", "DISABLED-pack/X", ".hidden/X", "B/Taken"] {
            write(&format!("EFMI/Mods/{name}/mod.ini"), name);
        }
        write("EFMR/Mods/B/Taken/mod.ini", "other");
        host.running.set(true);
        assert!(run().is_err());
        assert!(host.steps.borrow().is_empty());
        host.running.set(false);
        host.fails_dx11.set(true);
        *host.stuck.borrow_mut() = r"A\Hat".into();
        assert_eq!(run().unwrap(), Some(Migrated { mods: vec!["A/Coat".into()], restored: false }));
        let text = |file: &str| fs::read_to_string(folder.path().join(file)).ok();
        assert_eq!(text("EFMR/efmr-uid.ini").as_deref(), Some("new"));
        assert_eq!((text("EFMR/efmr-options.ini").as_deref(), text("EFMI/ef-vulkan-options.ini")), (Some("[native]"), None));
        assert_eq!((text("EFMR/d3dx_user.ini"), text("EFMI/mine.ini")), (Some("$a = 1".into()), Some("$a = 1".into())));
        assert_eq!(text("EFMR/Mods/A/Coat/mod.ini").as_deref(), Some("A/Coat"));
        for stays in ["A/DISABLED_Old", "A/Hat", "DISABLED-pack/X", ".hidden/X", "B/Taken"] {
            assert_eq!(text(&format!("EFMI/Mods/{stays}/mod.ini")).as_deref(), Some(stays));
        }
        host.fails_dx11.set(false);
        assert_eq!(run().unwrap(), Some(Migrated { mods: Vec::new(), restored: true }));
        assert_eq!(*host.steps.borrow(), ["install"]);
        assert_eq!(run().unwrap(), None);
    }

    #[test]
    fn only_a_default_gives_way_on_another_card() {
        assert!(falls_back_to_efmi(true, false, Vendor::Other));
        for (efmr, picked, vendor) in
            [(true, true, Vendor::Other), (false, false, Vendor::Other), (true, false, Vendor::Nvidia), (true, false, Vendor::Unknown)]
        {
            assert!(!falls_back_to_efmi(efmr, picked, vendor));
        }
    }
}
