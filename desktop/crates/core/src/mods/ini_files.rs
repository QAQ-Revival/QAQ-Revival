//! The scripts of a Mod, as its loader reads them.

use std::{
    collections::{HashMap, HashSet},
    fs,
};

use crate::{prelude::*, support::collate};

/// Lists the scripts of a native Vulkan package.
const MANIFEST: &str = "ef-vulkan.mod";

/// A script with the parts that are appended to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub file: PathBuf,
    pub parts: Vec<PathBuf>,
    /// The `.ini` this script stands for; `file` itself unless a native package replaces it.
    pub logical: PathBuf,
}

fn has_extension(file: &Path, extension: &str) -> bool {
    file.extension().is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

/// Adds the files below a folder that `wanted` accepts. Links to folders are followed.
fn collect(dir: &Path, wanted: &dyn Fn(&Path) -> bool, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let (kind, path) = (entry.file_type()?, entry.path());
        if kind.is_dir() || kind.is_symlink() && path.is_dir() {
            collect(&path, wanted, files)?;
        } else if wanted(&path) {
            files.push(path);
        }
    }
    Ok(())
}

/// Every `.ini` below a folder.
pub fn ini_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    collect(dir, &|file| has_extension(file, "ini"), &mut files).with_context(|| dir.display().to_string())?;
    Ok(files)
}

/// The scripts below a folder, native entries first where a package has them.
pub fn mod_scripts(dir: &Path) -> Result<Vec<Script>> {
    let mut files = Vec::new();
    collect(dir, &is_script_file, &mut files).with_context(|| dir.display().to_string())?;
    Ok(select_scripts(&files))
}

/// True for the files [`select_scripts`] looks at: `.ini`, `.efvk`, `.efpart` and `ef-vulkan.mod`.
pub fn is_script_file(file: &Path) -> bool {
    ["ini", "efvk", "efpart"].iter().any(|extension| has_extension(file, extension)) || is_manifest(file)
}

fn is_manifest(file: &Path) -> bool {
    file.file_name().is_some_and(|name| name.eq_ignore_ascii_case(MANIFEST))
}

type Available<'a> = HashMap<String, &'a PathBuf>;

/// The scripts a manifest names. The native Vulkan runtime reads `entry = X.ini` as `X.efvk` with
/// its `part` files appended. It rejects a manifest that names a missing file and falls back to
/// the INI files, so nothing is returned for one here either.
fn read_manifest(manifest: &Path, available: &Available) -> Option<Vec<Script>> {
    let text = String::from_utf8_lossy(&fs::read(manifest).ok()?).into_owned();
    let dir = manifest.parent()?;
    let mut entries: Vec<Script> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim_end(), value.trim());
        if value.is_empty() {
            continue;
        }
        let target = paths::resolve(dir.join(value));
        if key.eq_ignore_ascii_case("entry") {
            if !has_extension(&target, "ini") {
                return None;
            }
            let native = *available.get(&paths::comparable(target.with_extension("efvk")))?;
            entries.push(Script { file: native.clone(), parts: Vec::new(), logical: target });
        } else if key.eq_ignore_ascii_case("part") {
            let part = *available.get(&paths::comparable(&target))?;
            entries.last_mut()?.parts.push(part.clone());
        }
    }
    Some(entries)
}

/// Of these files, the scripts a loader reads: the entries of a valid native manifest, and the
/// INI files nothing replaces.
pub fn select_scripts(files: &[PathBuf]) -> Vec<Script> {
    let available: Available = files.iter().map(|file| (paths::comparable(file), file)).collect();
    let native: Vec<Script> =
        files.iter().filter(|file| is_manifest(file)).filter_map(|file| read_manifest(file, &available)).flatten().collect();
    let replaced: HashSet<String> = native.iter().map(|script| paths::comparable(&script.logical)).collect();
    let fallback = files
        .iter()
        .filter(|file| has_extension(file, "ini") && !replaced.contains(&paths::comparable(file)))
        .map(|file| Script { file: file.clone(), parts: Vec::new(), logical: file.clone() });
    let mut scripts: Vec<Script> = native.iter().cloned().chain(fallback).collect();
    scripts.sort_by(|a, b| collate::compare(&a.file.to_string_lossy(), &b.file.to_string_lossy()));
    scripts
}

/// The text of a script with its parts.
pub fn read_script(script: &Script) -> std::io::Result<String> {
    read_script_with(script, |file| fs::read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

/// Like [`read_script`], taking each file's text from `read`.
pub fn read_script_with<E>(
    script: &Script,
    mut read: impl FnMut(&Path) -> std::result::Result<String, E>,
) -> std::result::Result<String, E> {
    let mut output = String::new();
    for (index, file) in std::iter::once(&script.file).chain(&script.parts).enumerate() {
        if index > 0 {
            output.push('\n');
        }
        let text = read(file)?;
        output.push_str(text.strip_prefix('\u{feff}').unwrap_or(&text));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_package_is_read_through_its_entries_and_parts_with_ini_files_as_the_fallback() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for (name, text) in [
            ("ef-vulkan.mod", "version = 1\nrequires = base-textures, entry-parts\nentry = Core/Menu.ini ; native menu\npart = Core/Menu.parts/001-key.efpart\nentry = Gone.ini\n"),
            ("Core/Menu.efvk", "\u{feff}namespace = Pack\\Menu\n[Present]\n"),
            ("Core/Menu.parts/001-key.efpart", "[KeyNative]\nkey = F6\n"),
            ("Core/Menu.ini", "[KeyLegacy]\nkey = F5\n"),
            ("Gone.efvk", "[Constants]\n"),
            ("Shared.ini", "[CommandListShared]\n"),
        ] {
            fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            fs::write(root.join(name), text).unwrap();
        }
        let names = |scripts: &[Script]| -> Vec<String> {
            scripts.iter().map(|script| script.file.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")).collect()
        };
        let scripts = mod_scripts(root).unwrap();
        assert_eq!(names(&scripts), ["Core/Menu.efvk", "Gone.efvk", "Shared.ini"]);
        assert_eq!(read_script(&scripts[0]).unwrap(), "namespace = Pack\\Menu\n[Present]\n\n[KeyNative]\nkey = F6\n");
        assert!(paths::same(&scripts[0].logical, root.join("Core/Menu.ini")));

        // A manifest the runtime rejects, here for a missing entry, leaves the INI files in charge.
        fs::remove_file(root.join("Gone.efvk")).unwrap();
        assert_eq!(names(&mod_scripts(root).unwrap()), ["Core/Menu.ini", "Shared.ini"]);
    }
}
