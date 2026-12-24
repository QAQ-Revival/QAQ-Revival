//! Backups repair programs left beside the scripts of a Mod.
//!
//! They are copied to the store when they are listed. Restoring writes them to an archive and
//! shows it; the Mod itself is not changed.

use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Write as _},
    sync::OnceLock,
};

use indexmap::IndexMap;
use regex::Regex;
use zip::{ZipWriter, write::SimpleFileOptions};

use super::store;
use crate::{
    characters::directories,
    games::{definitions::WUTHERING_WAVES, settings},
    prelude::*,
    system::files,
};

/// The backups one repair made of a Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IniBackup {
    pub stamp: String,
    pub label: String,
    pub file_count: usize,
}

/// An archive that was written for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportedArchive {
    pub file: PathBuf,
    pub count: usize,
}

/// A file for [`export_archive`], by the hash the store returned for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub relative_path: String,
    pub hash: String,
}

/// Who made a backup, which decides what belongs to one stamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    /// Repair programs run by the manager: every file of one run has the run's stamp.
    Manager,
    /// The independent repair program for Wuthering Waves, which stamps each file by itself. Its
    /// files of one minute count as one run.
    Independent,
    /// The scripts as they were before the first managers changed them.
    Template,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BackupName {
    format: Format,
    stamp: String,
    /// Orders runs, the later one greater.
    sort_key: String,
    /// The minute of an independent repair and the time of the file.
    group: String,
    time: String,
    original_name: String,
}

fn pattern(cell: &'static OnceLock<Regex>, text: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(text).expect("valid pattern"))
}

/// Reads the name of a backup file. Those of the independent repair only count for its game.
fn parse_name(name: &str, with_independent: bool) -> Option<BackupName> {
    static MANAGER: OnceLock<Regex> = OnceLock::new();
    static INDEPENDENT: OnceLock<Regex> = OnceLock::new();
    if name.to_lowercase().ends_with(".qaqm-persistbak") {
        return Some(BackupName {
            format: Format::Template,
            stamp: "template".into(),
            sort_key: String::new(),
            group: String::new(),
            time: String::new(),
            original_name: name.to_owned(),
        });
    }
    let manager = pattern(&MANAGER, r"(?i)^(.*)\.qaqm-inibak-(\d{8}-\d{6}(?:-(?:\d{2}|\d{3}-[0-9a-f]{6}))?(?:-\d{2})?)$");
    if let Some(found) = manager.captures(name) {
        let stamp = found[2].to_owned();
        let (day, time) = (&stamp[..8], &stamp[9..15]);
        let sort_key = format!(
            "{}-{}-{} {}-{}-{}{}",
            &day[..4],
            &day[4..6],
            &day[6..],
            &time[..2],
            &time[2..4],
            &time[4..],
            &stamp[15..]
        );
        return Some(BackupName {
            format: Format::Manager,
            sort_key,
            group: stamp.clone(),
            time: stamp.clone(),
            stamp,
            original_name: found[1].to_owned(),
        });
    }
    let independent = pattern(&INDEPENDENT, r"(?i)^(.+)_(\d{4}-\d{2}-\d{2} \d{2}-\d{2}-\d{2}(?:\.\d{3})?)\.BAK$");
    let found = independent.captures(name).filter(|_| with_independent)?;
    let (time, group) = (found[2].to_owned(), found[2][..16].to_owned());
    Some(BackupName {
        format: Format::Independent,
        stamp: format!("wuwa-independent:{group}"),
        sort_key: time.clone(),
        group,
        time,
        original_name: found[1].to_owned(),
    })
}

fn label(backup: &BackupName) -> String {
    match backup.format {
        Format::Template => t!("backend.persistManager.templates"),
        Format::Independent => {
            let parts: Vec<&str> = backup.group.split(['-', ' ']).collect();
            let [year, month, day, hour, minute] = parts[..] else { return backup.stamp.clone() };
            t!(
                "backend.mods.backups.independentBackupLabel",
                datePart = year,
                datePart2 = month,
                datePart3 = day,
                datePart4 = hour,
                datePart5 = minute
            )
        }
        Format::Manager => manager_label(&backup.stamp),
    }
}

fn manager_label(stamp: &str) -> String {
    static STAMP: OnceLock<Regex> = OnceLock::new();
    let stamp_pattern = r"(?i)^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})(?:-(\d{2})|-(\d{3})-[0-9a-f]{6})?(?:-\d{2})?$";
    // A second version of the same file has more behind its stamp.
    let Some(found) = pattern(&STAMP, stamp_pattern).captures(stamp) else { return stamp.to_owned() };
    let base = format!("{}-{}-{} {}:{}:{}", &found[1], &found[2], &found[3], &found[4], &found[5], &found[6]);
    if let Some(milliseconds) = found.get(8) {
        return format!("{base}.{}", milliseconds.as_str());
    }
    match found.get(7).and_then(|number| number.as_str().parse::<u32>().ok()) {
        Some(number) => t!("backend.mods.backups.numberedBackup", base = base, count = number + 1),
        None => base,
    }
}

struct Backup {
    name: BackupName,
    hash: String,
    /// The script it is a backup of, below the Mod.
    relative_path: String,
}

fn mod_directory(character_name: &str, mod_name: &str) -> Result<(PathBuf, bool)> {
    let game_id = settings::active_game_id();
    ensure!(settings::mods_path(&game_id).is_some_and(|folder| folder.exists()), t!("backend.mods.backups.modsPathMissing"));
    let found = directories::resolve_existing_mod(character_name, mod_name, &game_id)?
        .filter(|found| found.mod_path.exists())
        .ok_or_else(|| Error::msg(t!("backend.mods.backups.modDirectoryMissing", modName = mod_name)))?;
    Ok((found.mod_path, game_id == WUTHERING_WAVES))
}

/// Copies the backups below a folder to the store. Folders that cannot be read are named in `errors`.
fn keep_backups(owner: &str, mod_dir: &Path, folder: &Path, independent: bool, errors: &mut Vec<String>) -> Result<()> {
    let relative = |path: &Path| path.strip_prefix(mod_dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let entries = match fs::read_dir(folder).and_then(Iterator::collect::<std::io::Result<Vec<_>>>) {
        Ok(entries) => entries,
        Err(error) => {
            let name = relative(folder);
            errors.push(format!("{}: {error}", if name.is_empty() { "." } else { &name }));
            return Ok(());
        }
    };
    for entry in entries {
        let (kind, path) = (entry.file_type()?, entry.path());
        if kind.is_dir() {
            keep_backups(owner, mod_dir, &path, independent, errors)?;
        } else if kind.is_file() && parse_name(&entry.file_name().to_string_lossy(), independent).is_some() {
            let hash = store::archive(owner, &relative(&path), &fs::read(&path)?)?;
            store::load_bytes(&hash)?;
        }
    }
    Ok(())
}

/// Every backup of a Mod, those older managers took out of its folder included. `failed` words
/// the error for folders that cannot be read.
fn collect(character_name: &str, mod_name: &str, failed: fn(String) -> String) -> Result<Vec<Backup>> {
    let (mod_dir, independent) = mod_directory(character_name, mod_name)?;
    let owner = store::owner(&mod_dir);
    let mut errors = Vec::new();
    store::transaction(|| keep_backups(&owner, &mod_dir, &mod_dir, independent, &mut errors))?;
    if !errors.is_empty() {
        errors.truncate(3);
        bail!(failed(errors.join("；")));
    }
    let rows: Vec<(String, String)> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT name,hash FROM archive WHERE owner=? ORDER BY created")?
            .query_map([&owner], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    let mut seen = HashSet::new();
    let mut backups = Vec::new();
    for (path, hash) in rows {
        let (folder, file_name) = path.rsplit_once('/').map_or((None, path.as_str()), |(folder, name)| (Some(folder), name));
        let Some(mut name) = parse_name(file_name, independent) else { continue };
        let original = &name.original_name;
        let relative_path = folder.map_or_else(|| original.clone(), |folder| format!("{folder}/{original}"));
        if !paths::is_inside(mod_dir.join(&relative_path), &mod_dir) {
            continue;
        }
        if !seen.insert(path) {
            name.stamp = format!("{}-{}", name.stamp, &hash[..12]);
        }
        backups.push(Backup { name, hash, relative_path });
    }
    Ok(backups)
}

/// The backups of a Mod of the current game, the newest first.
pub fn list_ini_backups(character_name: &str, mod_name: &str) -> Result<Vec<IniBackup>> {
    let backups = collect(character_name, mod_name, |path| t!("backend.mods.backups.backupDirectoryReadFailed", path = path))?;
    let mut groups: IndexMap<&str, (&str, IniBackup)> = IndexMap::new();
    for Backup { name, .. } in &backups {
        let group = groups.entry(&name.stamp).or_insert_with(|| {
            (name.sort_key.as_str(), IniBackup { stamp: name.stamp.clone(), label: label(name), file_count: 0 })
        });
        group.1.file_count += 1;
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by(|(a, _), (b, _)| b.cmp(a));
    Ok(groups.into_iter().map(|(_, backup)| backup).collect())
}

pub fn restore_ini_backup(character_name: &str, mod_name: &str, stamp: &str) -> Result<ExportedArchive> {
    let backups = collect(character_name, mod_name, |path| t!("backend.mods.backups.backupScanIncomplete", path = path))?;
    let chosen = files_of(&backups, stamp);
    ensure!(!chosen.is_empty(), t!("backend.mods.backups.backupDateMissing"));
    let entry = |backup: &Backup| ArchiveEntry { relative_path: backup.relative_path.clone(), hash: backup.hash.clone() };
    export_archive(&chosen.into_iter().map(entry).collect::<Vec<_>>())
}

/// The files as they were before a run. The independent repair only backs up what it changes, so
/// a script it left alone in this run is found in the next run that changed it.
fn files_of<'a>(backups: &'a [Backup], stamp: &str) -> Vec<&'a Backup> {
    let selected: Vec<&Backup> = backups.iter().filter(|backup| backup.name.stamp == stamp).collect();
    let Some(first) = selected.first().filter(|first| first.name.format == Format::Independent) else { return selected };
    let mut earliest: IndexMap<String, &Backup> = IndexMap::new();
    for backup in backups.iter().filter(|backup| backup.name.format == Format::Independent && backup.name.group >= first.name.group) {
        earliest
            .entry(backup.relative_path.to_lowercase())
            .and_modify(|known| {
                if backup.name.time < known.name.time {
                    *known = backup;
                }
            })
            .or_insert(backup);
    }
    earliest.into_values().collect()
}

/// Writes files kept in the store to `data\Manager\Recovery` and shows the archive in Explorer.
pub fn export_archive(entries: &[ArchiveEntry]) -> Result<ExportedArchive> {
    let bytes = build_archive(entries)?;
    let folder = store::directory().join("Recovery");
    fs::create_dir_all(&folder)?;
    let file = folder.join(format!("Mod-{}.zip", uuid::Uuid::new_v4()));
    fs::OpenOptions::new().write(true).create_new(true).open(&file)?.write_all(&bytes)?;
    ensure!(fs::read(&file)? == bytes, "Recovery ZIP verification failed");
    if let Err(error) = files::reveal(&file) {
        warn!("{}: {error:#}", file.display());
    }
    Ok(ExportedArchive { file, count: entries.len() })
}

fn build_archive(entries: &[ArchiveEntry]) -> Result<Vec<u8>> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let mut names = HashSet::new();
    for entry in entries {
        let name = entry.relative_path.replace('\\', "/");
        let is_plain = name.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains(':'));
        ensure!(is_plain, "Invalid archive path");
        // A second version of a file goes into a folder of its own.
        let name = if names.contains(&name.to_lowercase()) { format!("{}/{name}", entry.hash) } else { name };
        names.insert(name.to_lowercase());
        archive.start_file(name, SimpleFileOptions::default())?;
        archive.write_all(&store::load_bytes(&entry.hash)?)?;
    }
    Ok(archive.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    fn backup(file: &str) -> Backup {
        let name = parse_name(file, true).unwrap();
        Backup { relative_path: name.original_name.clone(), hash: file.to_owned(), name }
    }

    #[test]
    fn names_of_backups_are_told_apart() {
        let name = parse_name("mod.ini.qaqm-inibak-20260102-030405-06", false).unwrap();
        assert_eq!((name.original_name.as_str(), name.stamp.as_str()), ("mod.ini", "20260102-030405-06"));
        assert_eq!(name.sort_key, "2026-01-02 03-04-05-06");
        assert_eq!(manager_label("20260102-030405"), "2026-01-02 03:04:05");
        assert_eq!(manager_label("20260102-030405-123-0a1b2c"), "2026-01-02 03:04:05.123");
        assert!(manager_label("20260102-030405-06").contains('7'));
        assert_eq!(parse_name("mod.ini_2026-01-02 03-04-05.BAK", false), None);
        assert_eq!(parse_name("a.qaqm-persistbak", false).unwrap().format, Format::Template);
        assert_eq!(parse_name("mod.ini", true), None);
    }

    #[test]
    fn an_independent_repair_is_undone_with_the_first_backup_since() {
        let backups = [
            backup("a.ini_2026-01-02 03-04-05.BAK"),
            backup("a.ini_2026-01-02 03-04-01.BAK"),
            backup("b.ini_2026-01-03 01-00-00.BAK"),
            backup("a.ini_2026-01-03 01-00-00.BAK"),
            backup("c.ini_2026-01-01 00-00-00.BAK"),
            backup("d.ini.qaqm-inibak-20260104-000000"),
        ];
        let files = |stamp: &str| files_of(&backups, stamp).into_iter().map(|backup| backup.hash.as_str()).collect::<Vec<_>>();
        assert_eq!(files("wuwa-independent:2026-01-02 03-04"), ["a.ini_2026-01-02 03-04-01.BAK", "b.ini_2026-01-03 01-00-00.BAK"]);
        assert_eq!(files("20260104-000000"), ["d.ini.qaqm-inibak-20260104-000000"]);
        assert!(files("none").is_empty());
    }

    #[test]
    fn an_archive_keeps_both_versions_of_a_file() {
        let [one, two] = [&b"one"[..], b"two"].map(|bytes| store::save_bytes(bytes).unwrap());
        let entry = |path: &str, hash: &str| ArchiveEntry { relative_path: path.into(), hash: hash.into() };
        let bytes = build_archive(&[entry("子\\a.ini", &one), entry("子/A.ini", &two)]).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        archive.by_name(&format!("{two}/子/A.ini")).unwrap().read_to_string(&mut text).unwrap();
        archive.by_name("子/a.ini").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, "twoone");
        assert!(build_archive(&[entry("../a.ini", &one)]).is_err());
    }
}
