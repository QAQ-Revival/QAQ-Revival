//! Paths into an XXMI folder that moved below the data folder, in the configuration and in the
//! files of the tools that ran there.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use serde_json::{Map, Value};

use crate::support::{hash, js, paths};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub from: String,
    pub to: PathBuf,
}

/// Where the managed XXMI folder was before, if this installation moved one. A marker without
/// the launcher it describes does not count.
pub fn read_mappings(data_root: &Path) -> Vec<Mapping> {
    let destination = data_root.join("XXMI");
    let read = || -> Option<Mapping> {
        let marker: Value = serde_json::from_str(&fs::read_to_string(destination.join(".qaqr-managed.json")).ok()?).ok()?;
        let from = marker.get("migratedFrom")?.as_str()?;
        let known = marker.get("protocol")?.as_u64() == Some(1) && marker.get("owner")?.as_str() == Some("QAQ-Revival");
        let moved = known && is_absolute(from) && !paths::same(from, &destination);
        (moved && destination.join("Resources/Bin/XXMI Launcher.exe").exists())
            .then(|| Mapping { from: from.to_owned(), to: destination.clone() })
    };
    read().into_iter().collect()
}

fn is_absolute(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/')
}

/// The parts of an absolute path without `.` and `..`, the drive first.
fn parts(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            ".." => {}
            part => parts.push(part),
        }
    }
    parts
}

fn remap(text: &str, mappings: &[Mapping], is_key: bool) -> Option<String> {
    if !is_absolute(text) {
        return None;
    }
    let value = parts(text);
    for mapping in mappings {
        let from = parts(&mapping.from);
        if value.len() < from.len() || !from.iter().zip(&value).all(|(a, b)| a.to_lowercase() == b.to_lowercase()) {
            continue;
        }
        let mut next = mapping.to.to_string_lossy().replace('/', "\\");
        for part in &value[from.len()..] {
            next = format!("{}\\{part}", next.trim_end_matches('\\'));
        }
        if text.ends_with(['\\', '/']) && !next.ends_with('\\') {
            next.push('\\');
        }
        if text.contains('/') && !text.contains('\\') {
            next = next.replace('\\', "/");
        }
        // Keys are compared in lower case.
        if is_key && text == text.to_lowercase() {
            next = next.to_lowercase();
        }
        return Some(next).filter(|next| next != text);
    }
    None
}

/// Adds what `moved` has and `existing` lacks. What both have stays as it is in `existing`.
fn merge(existing: &mut Value, moved: Value) {
    match (existing, moved) {
        (Value::Array(existing), Value::Array(moved)) => {
            let mut seen: HashSet<String> = existing.iter().map(js::stringify).collect();
            existing.extend(moved.into_iter().filter(|value| seen.insert(js::stringify(value))));
        }
        (Value::Object(existing), Value::Object(moved)) => {
            for (key, value) in moved {
                match existing.get_mut(&key) {
                    Some(current) => merge(current, value),
                    None => {
                        existing.insert(key, value);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Changes every moved path in `value`, also where it is the name of a field, and returns how
/// many there were.
pub fn remap_managed_paths(value: &mut Value, mappings: &[Mapping]) -> usize {
    if mappings.is_empty() {
        return 0;
    }
    match value {
        Value::String(text) => match remap(text, mappings, false) {
            Some(next) => {
                *text = next;
                1
            }
            None => 0,
        },
        Value::Array(items) => items.iter_mut().map(|item| remap_managed_paths(item, mappings)).sum(),
        Value::Object(fields) => remap_fields(fields, mappings),
        _ => 0,
    }
}

pub fn remap_fields(fields: &mut Map<String, Value>, mappings: &[Mapping]) -> usize {
    if mappings.is_empty() {
        return 0;
    }
    let mut changes = fields.values_mut().map(|value| remap_managed_paths(value, mappings)).sum();
    let moved: Vec<(String, String)> =
        fields.keys().filter_map(|key| remap(key, mappings, true).map(|next| (key.clone(), next))).collect();
    for (key, next) in moved {
        changes += 1;
        let Some(value) = fields.shift_remove(&key) else { continue };
        match fields.get_mut(&next) {
            Some(existing) => merge(existing, value),
            None => {
                fields.insert(next, value);
            }
        }
    }
    changes
}

fn runtime_files(profile: &Path, data_root: &Path) -> Vec<PathBuf> {
    fn settings(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            match entry.file_type() {
                // A link is neither a file nor a folder here, so it is not followed.
                Ok(kind) if kind.is_dir() && depth < 4 => settings(&entry.path(), depth + 1, files),
                Ok(kind) if kind.is_file() && entry.file_name().eq_ignore_ascii_case("settings.json") => files.push(entry.path()),
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(data_root.join("XXMI/Resources/Cache/Ini Optimizer")) {
        let json = |path: &PathBuf| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
        files.extend(entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file())).map(|entry| entry.path()).filter(json));
    }
    let fixers = profile.join("fix");
    if fs::symlink_metadata(&fixers).is_ok_and(|kind| kind.is_dir()) {
        settings(&fixers, 0, &mut files);
    }
    files
}

fn repair_file(file: &Path, mappings: &[Mapping], backup_root: Option<&Path>) -> Result<usize> {
    let original = fs::read(file)?;
    let text = std::str::from_utf8(&original)?;
    let mut value: Value = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))?;
    let changes = remap_managed_paths(&mut value, mappings);
    if changes == 0 {
        return Ok(0);
    }
    if let Some(folder) = backup_root {
        fs::create_dir_all(folder)?;
        let name = hash::sha256(paths::resolve(file).to_string_lossy().as_bytes());
        let backup = folder.join(format!("{}.json", &name[..16]));
        std::io::Write::write_all(&mut fs::File::create_new(&backup)?, &original)?;
        if fs::read(&backup)? != original {
            bail!("Runtime configuration backup verification failed");
        }
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".qaqr-migration-{}", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(temporary);
    let result = (|| {
        fs::write(&temporary, js::stringify_pretty(&value))?;
        if fs::read(file)? != original {
            bail!("Runtime configuration changed during migration");
        }
        Ok(fs::rename(&temporary, file)?)
    })();
    let _ = fs::remove_file(&temporary);
    result.map(|()| changes)
}

#[derive(Debug, Default)]
pub struct Repaired {
    pub updated: Vec<PathBuf>,
    pub errors: Vec<(PathBuf, String)>,
}

/// Brings the files of the repair programs and of the launcher's cache up to date.
pub fn repair_runtime_files(profile: &Path, data_root: &Path, mappings: &[Mapping], backup_root: Option<&Path>) -> Repaired {
    let mut repaired = Repaired::default();
    if mappings.is_empty() {
        return repaired;
    }
    for file in runtime_files(profile, data_root) {
        match repair_file(&file, mappings, backup_root) {
            Ok(0) => {}
            Ok(_) => repaired.updated.push(file),
            Err(error) => repaired.errors.push((file, format!("{error:#}"))),
        }
    }
    repaired
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn moved_roots_change_paths_and_path_keys_and_leave_other_folders_alone() {
        let mut config = json!({
            "games": [{ "modFolderPath": "D:\\XXMI\\WWMI\\Mods", "modLoaderPath": "d:/xxmi/Resources/Bin/XXMI Launcher.exe" }],
            "persistBridgeTracking": {
                "d:\\xxmi\\efmi": { "enabledStateFiles": ["old.ini"], "recentStateFiles": ["keep.ini"] },
                "d:\\qaq-revival\\data\\xxmi\\efmi": { "enabledStateFiles": ["new.ini"], "recentStateFiles": ["keep.ini"] }
            },
            "last_folder": "D:\\XXMI", "custom": "E:\\User Mods", "unrelated": "D:\\XXMI-other\\Mods", "outside": "D:\\XXMI\\..\\Another"
        });
        let mappings = [Mapping { from: "D:\\XXMI".into(), to: "D:\\QAQ-Revival\\data\\XXMI".into() }];
        assert!(remap_managed_paths(&mut config, &mappings) > 0);
        assert_eq!(
            config,
            json!({
                "games": [{ "modFolderPath": "D:\\QAQ-Revival\\data\\XXMI\\WWMI\\Mods", "modLoaderPath": "D:/QAQ-Revival/data/XXMI/Resources/Bin/XXMI Launcher.exe" }],
                "persistBridgeTracking": {
                    "d:\\qaq-revival\\data\\xxmi\\efmi": { "enabledStateFiles": ["new.ini", "old.ini"], "recentStateFiles": ["keep.ini"] }
                },
                "last_folder": "D:\\QAQ-Revival\\data\\XXMI", "custom": "E:\\User Mods", "unrelated": "D:\\XXMI-other\\Mods", "outside": "D:\\XXMI\\..\\Another"
            })
        );
        assert_eq!(remap_managed_paths(&mut config, &mappings), 0);
    }

    #[test]
    fn only_a_verified_installation_repairs_the_files_of_tools() {
        let root = tempfile::tempdir().unwrap();
        let (data, profile) = (root.path().join("data"), root.path().join("profile"));
        let write = |file: &Path, value: Value| {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, value.to_string()).unwrap();
        };
        write(&data.join("XXMI/.qaqr-managed.json"), json!({ "protocol": 1, "owner": "QAQ-Revival", "migratedFrom": "D:\\XXMI" }));
        assert!(read_mappings(&data).is_empty(), "a marker without the launcher is not enough");
        write(&data.join("XXMI/Resources/Bin/XXMI Launcher.exe"), json!("never executed"));
        let mappings = read_mappings(&data);
        let fixer = profile.join("fix/wuthering-waves/independent/settings.json");
        let cache = data.join("XXMI/Resources/Cache/Ini Optimizer/WWMI.json");
        let history = profile.join("persist-state-backups/example/entries.json");
        write(&fixer, json!({ "last_folder": "D:\\XXMI\\WWMI\\Mods", "otherPreference": true }));
        write(&cache, json!({ "D:\\XXMI\\WWMI\\Mods\\test.ini": 123 }));
        write(&history, json!({ "source": "D:\\XXMI\\WWMI\\Mods\\old.ini" }));
        let repaired = repair_runtime_files(&profile, &data, &mappings, Some(&root.path().join("backup")));
        assert!(repaired.errors.is_empty(), "{:?}", repaired.errors);
        assert_eq!(repaired.updated.len(), 2);
        let read = |file: &Path| serde_json::from_str::<Value>(&fs::read_to_string(file).unwrap()).unwrap();
        let moved = data.join("XXMI").to_string_lossy().replace('/', "\\");
        assert_eq!(read(&fixer)["last_folder"], json!(format!("{moved}\\WWMI\\Mods")));
        assert_eq!(read(&cache)[format!("{moved}\\WWMI\\Mods\\test.ini")], json!(123));
        assert_eq!(read(&history)["source"], json!("D:\\XXMI\\WWMI\\Mods\\old.ini"));
        assert!(repair_runtime_files(&profile, &data, &mappings, None).updated.is_empty());
    }
}
