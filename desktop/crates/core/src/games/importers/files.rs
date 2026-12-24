//! The folder of an importer: `d3d11.dll`, `d3dx.ini`, `Core/` and `ShaderFixes/` from the official packages, next to
//! the user's Mods, `d3dx_user.ini` and the bridges in `qaqm/`. It is the parent of the game's Mods folder, wherever
//! that is.

use std::{collections::BTreeMap, fs};

use super::profiles::{defaults, profile};
use crate::{
    games::{
        definitions::ENDFIELD,
        importer_launch::{CONFIG, IniValue, LOADER, RUNTIME, core_version, set_ini_values},
    },
    install::mi_forks::{self, Bundle, Replacement},
    prelude::*,
};

/// A repaired EFMI Core compiles this shader itself. Without the repair's source it would go on being used.
const COMPILED: &str = "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.cs_5_0.8000.bin";
/// What a package asks to have deleted, by the time it is to happen.
const DELETIONS: &str = "Core/auto_update.xcmd";

/// Whether an update may write a file. Everything else in the folder is the user's or the manager's.
fn is_owned(relative: &str) -> bool {
    let relative = relative.to_ascii_lowercase();
    relative.starts_with("core/") || relative.starts_with("shaderfixes/")
}

/// The importer's folder for a Mods folder, nothing when that is not called `Mods`.
pub fn root_of(mods: &Path) -> Option<PathBuf> {
    let folder = paths::resolve(mods);
    folder.file_name()?.eq_ignore_ascii_case("mods").then(|| folder.parent().map(Path::to_path_buf))?
}

pub fn is_installed(root: &Path, game_id: &str) -> bool {
    profile(game_id)
        .is_some_and(|profile| [RUNTIME, CONFIG, profile.core_script].iter().all(|name| root.join(name).is_file()))
}

/// The version of the installed Core, `1.5.0`.
pub fn installed_version(root: &Path, game_id: &str) -> Option<String> {
    core_version(&root.join(profile(game_id)?.core_script))
}

/// The files a section of `auto_update.xcmd` deletes. Only below `Core` or `ShaderFixes`, never those themselves.
fn deletions(script: &str, section: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = "";
    for line in script.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix('[').and_then(|line| line.split_once(']')) {
            current = head.0.trim();
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if !current.eq_ignore_ascii_case(section) || !key.trim().eq_ignore_ascii_case("delete") {
            continue;
        }
        let parts = value.trim().split(['\\', '/']).filter(|part| !matches!(*part, "" | "." | ".."));
        let relative = parts.collect::<Vec<_>>().join("/");
        if is_owned(&relative) {
            found.push(relative);
        }
    }
    found
}

/// The files at or below a relative path, as they are on disk.
fn below(root: &Path, relative: &str) -> Vec<String> {
    let entries = walkdir::WalkDir::new(root.join(relative)).into_iter().flatten();
    let files = entries.filter(|entry| entry.file_type().is_file());
    files
        .filter_map(|entry| Some(entry.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/")))
        .collect()
}

/// Puts an official Core package into the folder and returns how many files changed. Files of the user in
/// `ShaderFixes` and an existing `d3dx.ini` stay. Everything is written together or not at all.
pub fn install_core(root: &Path, game_id: &str, bundle: &Bundle) -> Result<usize> {
    let read = |name: &str| bundle.files.get(name).map(fs::read).transpose();
    let script = read(DELETIONS)?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
    let mut plans: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    for relative in ["PreInstall", "PostInstall"].iter().flat_map(|section| deletions(&script, section)) {
        plans.extend(below(root, &relative).into_iter().map(|file| (file, None)));
    }
    if game_id == ENDFIELD {
        plans.insert(COMPILED.into(), None);
    }
    for (relative, file) in bundle.files.iter().filter(|(relative, _)| is_owned(relative)) {
        plans.insert(relative.clone(), Some(fs::read(file)?));
    }
    if !root.join(CONFIG).is_file() {
        let fresh = read(CONFIG)?.with_context(|| t!("settings.mi.fork.invalidBundle"))?;
        plans.insert(CONFIG.into(), Some(set_ini_values(fresh, &defaults())));
    }
    let changed: Vec<Replacement> = plans
        .into_iter()
        .filter(|(relative, contents)| fs::read(root.join(relative)).ok() != *contents)
        .map(|(relative, contents)| Replacement { relative, contents })
        .collect();
    fs::create_dir_all(root.join("Mods"))?;
    mi_forks::ensure_plain(root)?;
    if !changed.is_empty() {
        mi_forks::replace_files(root, &changed)?;
    }
    Ok(changed.len())
}

/// Before every start: the values the runtime cannot do without, and the leftovers the package asks to have removed.
/// `screen` is the size of the main screen in pixels, for a runtime that cannot tell the window's.
pub fn prepare_config(root: &Path, game_id: &str, target: &str, screen: Option<(u32, u32)>) -> Result<()> {
    let file = root.join(CONFIG);
    let before = fs::read(&file).with_context(|| file.display().to_string())?;
    let mut values: Vec<IniValue> =
        vec![("Loader", "target", target.into()), ("Loader", "loader", LOADER.into())];
    values.extend(profile(game_id).into_iter().flat_map(|profile| profile.values()));
    if let Some((width, height)) = screen {
        values.push(("System", "screen_width", width.to_string()));
        values.push(("System", "screen_height", height.to_string()));
    }
    let next = set_ini_values(before.clone(), &values);
    if next != before {
        mi_forks::write_atomic(&file, Some(&next))?;
    }
    let script = fs::read(root.join(DELETIONS)).unwrap_or_default();
    for relative in deletions(&String::from_utf8_lossy(&script), "PreLaunch") {
        let left = root.join(relative);
        if left.is_file() {
            fs::remove_file(&left).with_context(|| left.display().to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::test_files::write;

    const D3DX: &str = "[Loader]\r\ntarget = other.exe\r\nloader = XXMI Launcher.exe\r\n\r\n[Hunting]\r\nhunting = 2\r\n\r\n[Rendering]\r\ntexture_hash = 1\r\n";

    #[test]
    fn a_core_replaces_its_own_files_and_keeps_what_is_the_users() {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path()).join("EFMI");
        let script = "[PreInstall]\ndelete = Core\\Old\\\ndelete = Mods\\Mine\ndelete = ..\\..\\Core\n[PreLaunch]\ndelete = ShaderFixes\\help.ini\n";
        let package = [
            (CONFIG, D3DX),
            ("README.md", "no"),
            ("Core/EFMI/main.ini", "global $version = 1.51"),
            ("ShaderFixes/new.txt", "new"),
            (DELETIONS, script),
        ];
        let files = package.map(|(name, text)| (name.to_owned(), write(&folder.path().join("package"), name, text)));
        let bundle = Bundle { files: files.into(), ..Default::default() };
        let read = |name: &str| fs::read_to_string(root.join(name)).unwrap();
        write(&root, "Core/Old/deep/file.ini", "");
        write(&root, "Mods/Mine/mod.ini", "mine");
        write(&root, "ShaderFixes/own.txt", "own");
        install_core(&root, ENDFIELD, &bundle).unwrap();
        assert!(!root.join("Core/Old/deep/file.ini").exists());
        assert_eq!((read("Mods/Mine/mod.ini").as_str(), read("ShaderFixes/own.txt").as_str()), ("mine", "own"));
        assert!(!root.join("README.md").exists());
        assert!(read(CONFIG).contains("hunting = 0\r\n"), "a new d3dx.ini starts without shader hunting");
        assert_eq!(installed_version(&root, ENDFIELD).as_deref(), Some("1.5.1"));
        write(&root, CONFIG, D3DX);
        assert_eq!(install_core(&root, ENDFIELD, &bundle).unwrap(), 0, "nothing is written twice");
        assert_eq!(read(CONFIG), D3DX);

        write(&root, "ShaderFixes/help.ini", "");
        prepare_config(&root, ENDFIELD, "Endfield.exe", Some((3840, 2160))).unwrap();
        let config = read(CONFIG);
        for line in [
            "target = Endfield.exe",
            "loader = EFMRLoader.exe",
            "texture_hash = 0",
            "track_region_hashes = 1",
            "screen_width = 3840",
            "hunting = 2",
        ] {
            assert!(config.contains(&format!("{line}\r\n")), "{line}");
        }
        assert!(!root.join("ShaderFixes/help.ini").exists());
    }
}
