//! Where the files of each loader are below `data`, whatever drive the games are on.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail, ensure};
use walkdir::WalkDir;

use crate::{
    games::definitions::{self, ARKNIGHTS, AZUR_PROMILIA, NEVERNESS, SILVER_PALACE},
    support::{hash, paths},
};

/// The folder of a loader: `EFMR`, or `Components/Official` for one inside another. Characters that
/// could lead out of the data folder are replaced; names may come from the configuration.
pub fn loader_data_root(name: &str) -> PathBuf {
    let is_safe = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_');
    let part = |part: &str| part.replace(|letter| !is_safe(letter), "_");
    name.split('/').fold(paths::data_root().to_path_buf(), |folder, name| folder.join(part(name)))
}

/// The folder of a game's own loader.
fn game_folder(game_id: &str) -> String {
    match game_id {
        ARKNIGHTS => "Arknights".into(),
        NEVERNESS => "NTE".into(),
        SILVER_PALACE => "SilverPalace".into(),
        AZUR_PROMILIA => "APMI".into(),
        _ => match definitions::importer(game_id) {
            Some(importer) => format!("XXMI/{importer}"),
            None => game_id.into(),
        },
    }
}

/// Where a game's Mods are unless the user chose another folder.
pub fn default_mods_path(game_id: &str) -> PathBuf {
    loader_data_root(&game_folder(game_id)).join("Mods")
}

/// Whether this is the default folder and nothing is in it yet. It is filled in and made before anyone chooses it,
/// so only its contents can show that the user adopted it; empty character folders are made automatically.
pub fn is_unused_default_mods_path(folder: &Path, game_id: &str) -> bool {
    paths::same(folder, default_mods_path(game_id)) && folder.is_dir() && holds_only_folders(folder)
}

fn holds_only_folders(folder: &Path) -> bool {
    WalkDir::new(folder).into_iter().all(|entry| entry.is_ok_and(|entry| entry.file_type().is_dir()))
}

/// The digests of the files below a folder, by relative path.
fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, String>> {
    let mut files = BTreeMap::new();
    for entry in WalkDir::new(root).min_depth(1) {
        let entry = entry?;
        ensure!(!entry.path_is_symlink(), "Linked legacy game data: {}", entry.path().display());
        if entry.file_type().is_file() {
            files.insert(entry.path().strip_prefix(root)?.to_path_buf(), hash::sha256_file(entry.path())?);
        }
    }
    Ok(files)
}

/// Copies the data of an earlier version to its folder below `data`. The original stays until the user has verified
/// the new place. Fails without changing anything when both have a file of the same name with other contents.
pub fn migrate_legacy_directory(legacy: &Path, destination: &Path) -> Result<()> {
    if !legacy.exists() || paths::same(legacy, destination) {
        return Ok(());
    }
    ensure!(!fs::symlink_metadata(legacy)?.is_symlink(), "Linked legacy game data: {}", legacy.display());
    let source = inventory(legacy)?;
    let present = if destination.exists() { inventory(destination)? } else { BTreeMap::new() };
    if source.iter().any(|(name, digest)| present.get(name).is_some_and(|other| other != digest)) {
        bail!("Legacy game data conflicts with the data directory");
    }
    let mut copied = Vec::new();
    let result = (|| {
        for entry in WalkDir::new(legacy) {
            let entry = entry?;
            let name = entry.path().strip_prefix(legacy)?;
            let target = destination.join(name);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target)?;
            } else if !present.contains_key(name) {
                // Under another name first: a file that is there under its own is complete.
                let partial = destination.join(format!(".game-migration-{}", uuid::Uuid::new_v4()));
                let copy = fs::copy(entry.path(), &partial).map_err(anyhow::Error::from).and_then(|_| {
                    let intact = Some(&hash::sha256_file(&partial)?) == source.get(name);
                    ensure!(intact, "Legacy game data verification failed: {}", name.display());
                    Ok(fs::rename(&partial, &target)?)
                });
                if copy.is_err() {
                    let _ = fs::remove_file(&partial);
                }
                copy?;
                copied.push(target);
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for target in copied {
            let _ = fs::remove_file(target);
        }
    }
    result
}

pub fn migrate_legacy_arknights(legacy: &Path) -> Result<()> {
    migrate_legacy_directory(legacy, &loader_data_root("Arknights"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{definitions::GENSHIN_IMPACT, test_files::write};

    #[test]
    fn each_loader_has_its_folder() {
        let relative = |game: &str| {
            let folder = default_mods_path(game);
            folder.strip_prefix(paths::data_root()).unwrap().to_string_lossy().replace('\\', "/")
        };
        assert_eq!(relative("endfield"), "XXMI/EFMI/Mods");
        assert_eq!(relative("arknights"), "Arknights/Mods");
        assert_eq!(relative("neverness-to-everness"), "NTE/Mods");
        assert_eq!(relative("azur-promilia"), "APMI/Mods");
        assert_eq!(relative("custom"), "custom/Mods");
        for name in ["../game", "D:\\game", ".."] {
            assert!(paths::is_inside(loader_data_root(name), paths::data_root()), "{name}");
        }
    }

    #[test]
    fn only_the_default_folder_without_files_counts_as_unused() {
        let mods = default_mods_path(GENSHIN_IMPACT);
        fs::create_dir_all(mods.join("神里绫华")).unwrap();
        assert!(is_unused_default_mods_path(&mods, GENSHIN_IMPACT));
        assert!(is_unused_default_mods_path(Path::new(&mods.to_string_lossy().to_uppercase()), GENSHIN_IMPACT));
        assert!(!is_unused_default_mods_path(&mods, "zzz"));
        write(&mods, "神里绫华/mod.ini", "[Constants]");
        assert!(!is_unused_default_mods_path(&mods, GENSHIN_IMPACT));
        fs::remove_dir_all(&mods).unwrap();
        assert!(!is_unused_default_mods_path(&mods, GENSHIN_IMPACT));
    }

    #[test]
    fn earlier_data_moves_over_and_never_replaces_other_contents() {
        let folder = tempfile::tempdir().unwrap();
        let (legacy, new) = (folder.path().join("old"), folder.path().join(r"data\Arknights"));
        for name in ["Mods/角色/模组/image.png", "Resources/illust.png"] {
            write(&legacy, name, name);
        }
        fs::create_dir_all(new.join("Mods")).unwrap();
        for _ in 0..2 {
            migrate_legacy_directory(&legacy, &new).unwrap();
            assert_eq!(fs::read_to_string(new.join("Mods/角色/模组/image.png")).unwrap(), "Mods/角色/模组/image.png");
        }
        assert!(legacy.join("Resources/illust.png").exists());
        write(&new, "Resources/illust.png", "new enabled content");
        write(&legacy, "Resources/later.png", "");
        assert!(migrate_legacy_directory(&legacy, &new).is_err());
        assert_eq!(fs::read_to_string(new.join("Resources/illust.png")).unwrap(), "new enabled content");
        assert!(!new.join("Resources/later.png").exists());
    }
}
