//! Moves marked Mods out of the library and back, checking every copied file.

use std::{fs, io};

use super::marked::MarkedMod;
use crate::{
    characters::directories,
    dialogs,
    prelude::*,
    support::{hash, json_store},
    system::files,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MovedMod {
    pub name: String,
    pub src: PathBuf,
    pub dst: PathBuf,
}

/// The last move, `marked-mods-move-record.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MoveRecord {
    pub moved_at: String,
    pub dest_folder: PathBuf,
    pub moves: Vec<MovedMod>,
}

#[derive(Clone, Debug)]
pub struct MoveOutcome {
    pub entry: MarkedMod,
    /// Where it was and where it is now, or why it did not move.
    pub result: Result<MovedMod, String>,
}

#[derive(Clone, Debug)]
pub struct RestoreOutcome {
    pub name: String,
    /// True when the Mod was in its place already.
    pub result: Result<bool, String>,
}

pub fn select_destination_folder() -> Option<PathBuf> {
    let title = t!("backend.developer.markedMove.chooseDestinationFolder");
    dialogs::pick_folder(&dialogs::PickOptions { title, ..Default::default() })
}

/// Where the Mod is now. It may have been switched on or off since it was marked.
fn current_folder(entry: &MarkedMod) -> Option<PathBuf> {
    let original_name = entry.original_name.as_deref().unwrap_or_default();
    let original_name = match original_name.get(..9) {
        Some(prefix) if prefix.eq_ignore_ascii_case("DISABLED_") => &original_name[9..],
        _ => original_name,
    };
    let known = Some(entry.path.clone()).filter(|path| !path.as_os_str().is_empty() && path.exists());
    known.or_else(|| {
        let names = [entry.name.as_str(), original_name].into_iter().filter(|name| !name.is_empty());
        let mut folders = names.filter_map(|name| {
            directories::resolve_character_mod_path(&entry.character_name, name, &entry.game_id).ok().flatten()
        });
        folders.find(|folder| !entry.character_name.is_empty() && folder.exists())
    })
}

fn target_folder(entry: &MarkedMod, destination: &Path, source: &Path) -> Option<PathBuf> {
    let name = source.file_name().filter(|_| !entry.character_name.is_empty())?;
    Some(destination.join(&entry.character_name).join(name))
}

fn move_marked(entry: &MarkedMod, destination: &Path) -> Result<MovedMod> {
    let Some(source) = current_folder(entry) else {
        let left = target_folder(entry, destination, &entry.path).filter(|target| target.exists());
        let Some(target) = left else { bail!(t!("backend.developer.markedMove.sourceFolderMissing")) };
        let target_text = target.display();
        if files::directory_has_any_file(&target) {
            bail!(t!("backend.developer.markedMove.missingSourceUnverifiedDestination", existingDst = target_text));
        }
        bail!(t!("backend.developer.markedMove.missingSourceEmptyDestination", existingDst = target_text));
    };
    let target = target_folder(entry, destination, &source)
        .with_context(|| t!("backend.developer.markedMove.unresolvedDestination"))?;
    check_paths(&source, &target)?;
    if target.exists() {
        // A move that was cut short after copying: finish it when the copy is whole.
        if !same_contents(&source, &target)? {
            bail!(t!("backend.developer.markedMove.destinationConflict", dst = target.display()));
        }
        remove_moved(&source, &target)?;
    } else {
        create_parent(&target)?;
        move_directory_with_integrity_check(&source, &target)?;
    }
    Ok(MovedMod { name: entry.name.clone(), src: source, dst: target })
}

fn record_file() -> PathBuf {
    paths::profile_dir().join("marked-mods-move-record.json")
}

/// Moves each Mod to `<destination>\<character>\<folder>` and saves the record.
pub fn move_mods(entries: Vec<MarkedMod>, destination: &Path) -> Result<Vec<MoveOutcome>> {
    let outcomes: Vec<_> = entries
        .into_iter()
        .map(|entry| MoveOutcome { result: move_marked(&entry, destination).map_err(|error| error.to_string()), entry })
        .collect();
    let moves = outcomes.iter().filter_map(|outcome| outcome.result.clone().ok()).collect();
    let record = MoveRecord { moved_at: super::now(), dest_folder: destination.into(), moves };
    json_store::write_pretty(&record_file(), &record)?;
    Ok(outcomes)
}

/// Puts one Mod back. True when it was there already.
fn restore(moved: &MovedMod) -> Result<bool> {
    if !moved.dst.exists() {
        ensure!(moved.src.exists(), t!("backend.developer.markedMove.bothFoldersMissing"));
        return Ok(true);
    }
    if moved.src.exists() {
        if !same_contents(&moved.dst, &moved.src)? {
            bail!(t!("backend.developer.markedMove.restoreDestinationConflict", src = moved.src.display()));
        }
        remove_moved(&moved.dst, &moved.src)?;
    } else {
        create_parent(&moved.src)?;
        move_directory_with_integrity_check(&moved.dst, &moved.src)?;
    }
    Ok(false)
}

pub fn restore_mods(moves: &[MovedMod]) -> Vec<RestoreOutcome> {
    let restore = |moved: &MovedMod| RestoreOutcome {
        name: moved.name.clone(),
        result: restore(moved).map_err(|error| error.to_string()),
    };
    moves.iter().map(restore).collect()
}

pub fn move_record() -> Result<Option<MoveRecord>> {
    let file = record_file();
    if file.exists() { json_store::read(&file).map(Some) } else { Ok(None) }
}

/// The SHA-256 of a file in lower-case hexadecimal.
pub fn hash_file_for_integrity(file: &Path) -> Result<String> {
    hash::sha256_file(file).with_context(|| file.display().to_string())
}

fn create_parent(path: &Path) -> Result<()> {
    Ok(path.parent().map_or(Ok(()), fs::create_dir_all)?)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    Folder,
    File { size: u64 },
    /// A symbolic link or a junction, with what it points at.
    Link(PathBuf),
}

/// Everything in a folder by its relative path, each subfolder read once.
fn contents(root: &Path) -> io::Result<Vec<(String, PathBuf, Found)>> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            let (path, kind) = (entry.path(), entry.file_type()?);
            let state = if kind.is_symlink() {
                Found::Link(fs::read_link(&path)?)
            } else if kind.is_dir() {
                folders.push(path.clone());
                Found::Folder
            } else {
                Found::File { size: entry.metadata()?.len() }
            };
            let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().into_owned();
            found.push((relative, path, state));
        }
    }
    found.sort();
    Ok(found)
}

/// True when both folders hold the same files with the same bytes. Files are only read when
/// their names and sizes agree.
fn same_contents(left: &Path, right: &Path) -> Result<bool> {
    let (left, right) = (contents(left)?, contents(right)?);
    let same_shape = left.len() == right.len()
        && left.iter().zip(&right).all(|(left, right)| left.0 == right.0 && left.2 == right.2);
    if !same_shape {
        return Ok(false);
    }
    let pairs = left.iter().zip(&right).filter(|(left, _)| matches!(left.2, Found::File { .. }));
    let work: Vec<_> = pairs
        .map(|(left, right)| {
            move || -> Result<bool> { Ok(hash_file_for_integrity(&left.1)? == hash_file_for_integrity(&right.1)?) }
        })
        .collect();
    for same in task::parallel(work, 4) {
        if !same? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn check_paths(source: &Path, target: &Path) -> Result<()> {
    let empty = paths::comparable(source).is_empty() || paths::comparable(target).is_empty();
    ensure!(!empty, t!("backend.developer.markedMove.unresolvedMovePaths"));
    ensure!(!paths::same(source, target), t!("backend.developer.markedMove.sameMoveDestination"));
    ensure!(!paths::is_inside(target, source), t!("backend.developer.markedMove.destinationInsideSource"));
    ensure!(!paths::is_inside(source, target), t!("backend.developer.markedMove.sourceInsideDestination"));
    Ok(())
}

/// Sends the source to the recycle bin once the target is known to hold the same files.
fn remove_moved(source: &Path, target: &Path) -> Result<()> {
    check_paths(source, target)?;
    ensure!(same_contents(source, target)?, t!("backend.developer.markedMove.destinationIntegrityFailed"));
    files::move_path_to_recycle_bin(source, "remove moved source after verified move")?;
    ensure!(!source.exists(), t!("backend.developer.markedMove.sourceRemovalFailed"));
    Ok(())
}

fn copy_folder(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for (relative, path, found) in contents(source)? {
        let target = target.join(relative);
        match found {
            Found::Folder => fs::create_dir_all(target)?,
            Found::File { .. } => {
                fs::create_dir_all(target.parent().unwrap_or(&target))?;
                fs::copy(path, target)?;
            }
            Found::Link(to) if path.is_dir() => std::os::windows::fs::symlink_dir(to, target)?,
            Found::Link(to) => std::os::windows::fs::symlink_file(to, target)?,
        }
    }
    Ok(())
}

/// Windows refuses to rename to another volume, and some file systems refuse it within one.
fn needs_copy(error: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const NOT_SAME_DEVICE: i32 = 17;
    const PRIVILEGE_NOT_HELD: i32 = 1314;
    matches!(error.raw_os_error(), Some(ACCESS_DENIED | NOT_SAME_DEVICE | PRIVILEGE_NOT_HELD))
}

/// Moves a folder. Across volumes it is copied, compared file by file, and the source goes to
/// the recycle bin only when the copy is identical.
pub fn move_directory_with_integrity_check(source: &Path, target: &Path) -> Result<()> {
    check_paths(source, target)?;
    match fs::rename(source, target) {
        Err(error) if needs_copy(&error) => {}
        result => return Ok(result?),
    }
    copy_and_remove(source, target)
}

fn copy_and_remove(source: &Path, target: &Path) -> Result<()> {
    // The copy grows beside the library, two levels up from the character's folder, where no
    // loader looks for Mods.
    let outside = target.ancestors().skip(1).take(3).last().unwrap_or(target);
    let temporary = outside.join(format!(".qaqr-moving-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        copy_folder(source, &temporary)?;
        ensure!(same_contents(source, &temporary)?, t!("backend.developer.markedMove.temporaryIntegrityFailed"));
        fs::rename(&temporary, target)?;
        remove_moved(source, target)
    })();
    if result.is_err() && temporary.exists() {
        let _ = fs::remove_dir_all(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, name: &str, text: &str) {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn folders_are_the_same_only_with_equal_names_and_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let (left, right) = (folder.path().join("a"), folder.path().join("b"));
        for root in [&left, &right] {
            write(root, "mod.ini", "[A]");
            write(root, "textures/中.dds", "123");
        }
        assert!(same_contents(&left, &right).unwrap());
        write(&right, "textures/中.dds", "124");
        assert!(!same_contents(&left, &right).unwrap());
        write(&right, "textures/中.dds", "123");
        fs::create_dir(right.join("empty")).unwrap();
        assert!(!same_contents(&left, &right).unwrap(), "an empty folder counts");
    }

    #[test]
    fn a_move_never_nests_a_folder_in_itself() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("Mods/A/B");
        write(&source, "mod.ini", "1");
        for target in [source.clone(), source.join("C"), folder.path().join("Mods/A")] {
            assert!(move_directory_with_integrity_check(&source, &target).is_err());
        }
        let target = folder.path().join("Mods/C/B");
        create_parent(&target).unwrap();
        move_directory_with_integrity_check(&source, &target).unwrap();
        assert!(!source.exists() && target.join("mod.ini").exists());
    }

    #[test]
    fn a_copy_to_another_volume_is_complete_and_leaves_nothing_behind_when_it_fails() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("Mods/A/B");
        write(&source, "deep/mod.ini", "1");
        fs::create_dir_all(source.join("empty")).unwrap();
        let copy = folder.path().join("copy");
        copy_folder(&source, &copy).unwrap();
        assert!(same_contents(&source, &copy).unwrap());

        // The character's folder is missing, so the copy cannot take its place.
        assert!(copy_and_remove(&source, &folder.path().join("Mods/C/B")).is_err());
        assert!(source.join("deep/mod.ini").exists());
        let left: Vec<_> = fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
    }

    #[test]
    fn marked_mods_move_by_character_and_come_back_by_the_record() {
        let _exclusive = crate::support::testing::exclusive();
        let folder = tempfile::tempdir().unwrap();
        let (library, outside) = (folder.path().join("Mods"), folder.path().join("out/deep"));
        write(&library, "Amy/DISABLED_a/mod.ini", "1");
        write(&library, "Amy/b/mod.ini", "2");
        write(&outside, "Amy/b/mod.ini", "another");
        let entry = |name: &str, folder: &str| MarkedMod {
            name: name.into(),
            character_name: "Amy".into(),
            path: library.join("Amy").join(folder),
            ..Default::default()
        };
        let entries = vec![entry("a", "DISABLED_a"), entry("b", "b"), entry("", "gone")];
        let outcomes = move_mods(entries, &outside).unwrap();
        assert_eq!(outcomes.iter().map(|outcome| outcome.result.is_ok()).collect::<Vec<_>>(), [true, false, false]);
        assert!(outside.join("Amy/DISABLED_a/mod.ini").exists() && !library.join("Amy/DISABLED_a").exists());
        assert_eq!(fs::read_to_string(outside.join("Amy/b/mod.ini")).unwrap(), "another");
        assert!(library.join("Amy/b/mod.ini").exists(), "a different Mod in the way keeps both");

        let record = move_record().unwrap().unwrap();
        assert_eq!((record.dest_folder.as_path(), record.moves.len()), (outside.as_path(), 1));
        let restored = |already: bool| {
            let outcomes = restore_mods(&record.moves);
            assert_eq!(outcomes[0].result, Ok(already));
        };
        restored(false);
        assert!(library.join("Amy/DISABLED_a/mod.ini").exists());
        restored(true);
    }
}
