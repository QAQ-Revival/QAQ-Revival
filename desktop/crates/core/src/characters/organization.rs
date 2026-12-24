//! Libraries of older versions, with characters in a `characters` folder or under other names.
//! Nothing moves before the user saw the plan and agreed.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    sync::{LazyLock, Mutex, PoisonError},
};

use sha2::{Digest, Sha256};

use super::{
    catalog,
    inventory::{self, EntryKind},
    shelves,
};
use crate::{games::arknights, prelude::*, system::files};

/// Folders that used to hold the characters.
pub const LEGACY_CONTAINERS: [&str; 2] = ["character", "characters"];

/// A character folder that belongs elsewhere, with its Mods.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportCategory {
    pub display_name: String,
    pub source_name: String,
    pub source_root: PathBuf,
    /// Relative to the Mod folder, `.` for the folder itself.
    pub relative_root: String,
    pub source_path: PathBuf,
    /// Names of the Mod folders.
    pub mods: Vec<String>,
}

/// What [`scan_import_candidates`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportScan {
    /// Folders to move.
    pub categories: Vec<ImportCategory>,
    /// Characters already in place that have Mods.
    pub existing: Vec<ImportCategory>,
}

impl ImportScan {
    pub fn has_candidates(&self) -> bool {
        !self.categories.is_empty()
    }

    /// Mods to move.
    pub fn mod_count(&self) -> usize {
        self.categories.iter().map(|category| category.mods.len()).sum()
    }

    /// Where the folders are now, relative to the Mod folder.
    pub fn source_roots(&self) -> Vec<String> {
        distinct(self.categories.iter().map(|category| &category.relative_root))
    }

    /// The characters that get Mods.
    pub fn target_characters(&self) -> Vec<String> {
        distinct(self.categories.iter().map(|category| &category.display_name))
    }
}

fn distinct<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for value in values {
        if !found.contains(value) {
            found.push(value.clone());
        }
    }
    found
}

/// One Mod folder and where it goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportMove {
    pub character_name: String,
    pub mod_name: String,
    pub source_path: PathBuf,
    pub target_path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub migrated_category_count: usize,
    pub migrated_mod_count: usize,
    /// Mods whose name was taken; they stayed where they were.
    pub skipped_conflicts: Vec<ImportMove>,
    pub source_roots: Vec<String>,
    pub moved: Vec<ImportMove>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub has_candidates: bool,
    pub category_count: usize,
    pub mod_count: usize,
    pub source_roots: Vec<String>,
    pub target_characters: Vec<String>,
    /// The first eight moves.
    pub preview_moves: Vec<PreviewMove>,
    /// Hand it back to carry out exactly this plan.
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewMove {
    pub source_category_name: String,
    pub target_display_name: String,
    pub mod_name: String,
}

/// The character a folder name stands for, nothing when the game has none of that name.
pub fn known_character_name(name: &str, game_id: &str) -> Option<String> {
    let key = catalog::normalize_name(name);
    catalog::mapping_entry(name, game_id).map(|entry| entry.display_name).filter(|name| !name.is_empty()).or_else(
        || {
            let config = catalog::character_config(game_id);
            config
                .default_characters
                .iter()
                .find(|known| !key.is_empty() && catalog::normalize_name(known) == key)
                .cloned()
        },
    )
}

pub fn is_legacy_container(name: &str) -> bool {
    LEGACY_CONTAINERS.contains(&catalog::normalize_name(name).as_str())
}

fn folders_in(folder: &Path) -> impl Iterator<Item = inventory::Entry> {
    let entries = inventory::read_folder(folder).unwrap_or_default();
    entries.into_iter().filter(|entry| entry.kind == EntryKind::Folder && !entry.name.starts_with('.'))
}

pub fn scan_import_candidates(mods_path: &Path, game_id: &str) -> ImportScan {
    // Arknights files its library by itself, see `games::arknights::upkeep`. In a sorted one nothing is
    // left to file.
    if game_id == arknights::GAME || shelves::is_sorted(mods_path) {
        return ImportScan::default();
    }
    scan(mods_path, |name| known_character_name(name, game_id))
}

fn scan(mods_path: &Path, character: impl Fn(&str) -> Option<String>) -> ImportScan {
    let mut found = ImportScan::default();
    let containers = LEGACY_CONTAINERS.iter().map(|name| ((*name).to_owned(), mods_path.join(name)));
    for (relative_root, source_root) in std::iter::once((".".to_owned(), mods_path.to_path_buf())).chain(containers) {
        for folder in folders_in(&source_root) {
            let Some(display_name) = character(&folder.name) else { continue };
            let mods: Vec<String> = folders_in(&folder.path).map(|entry| entry.name).collect();
            if mods.is_empty() {
                continue;
            }
            let in_place =
                relative_root == "." && catalog::normalize_name(&folder.name) == catalog::normalize_name(&display_name);
            let category = ImportCategory {
                display_name,
                source_name: folder.name,
                source_root: source_root.clone(),
                relative_root: relative_root.clone(),
                source_path: folder.path,
                mods,
            };
            if in_place { &mut found.existing } else { &mut found.categories }.push(category);
        }
    }
    found
}

/// Moves every Mod of the scan to its character and removes the folders left empty. A Mod whose
/// name is taken there stays.
pub fn execute_import(scan: &ImportScan, mods_path: &Path) -> Result<ImportSummary> {
    let mut summary = ImportSummary { source_roots: scan.source_roots(), ..Default::default() };
    for category in &scan.categories {
        let target = mods_path.join(&category.display_name);
        for name in &category.mods {
            let step = ImportMove {
                character_name: category.display_name.clone(),
                mod_name: name.clone(),
                source_path: category.source_path.join(name),
                target_path: target.join(name),
            };
            if !step.source_path.exists() {
                continue;
            }
            if step.target_path.exists() {
                summary.skipped_conflicts.push(step);
                continue;
            }
            fs::create_dir_all(&target).with_context(|| target.display().to_string())?;
            files::move_directory_with_fallback(&step.source_path, &step.target_path)?;
            summary.moved.push(step);
        }
    }
    let containers = scan.categories.iter().map(|category| &category.source_root).filter(|root| *root != mods_path);
    for folder in scan.categories.iter().map(|category| &category.source_path).chain(containers) {
        files::remove_directory_if_empty(folder);
    }
    summary.migrated_mod_count = summary.moved.len();
    summary.migrated_category_count =
        summary.moved.iter().map(|step| step.character_name.as_str()).collect::<BTreeSet<_>>().len();
    info!(
        "[ModsImport] categories={}, planned={}, moved={}, conflicts={}",
        scan.categories.len(),
        scan.mod_count(),
        summary.migrated_mod_count,
        summary.skipped_conflicts.len()
    );
    Ok(summary)
}

/// The token of the last plan each game's page showed.
static TOKENS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

fn token(scan: &ImportScan, mods_path: &Path, game_id: &str) -> String {
    let plan = serde_json::to_vec(&(mods_path, game_id, &scan.categories)).unwrap_or_default();
    Sha256::digest(plan).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn describe(scan: &ImportScan, token: String) -> ImportPreview {
    let moves = scan.categories.iter().flat_map(|category| {
        category.mods.iter().map(|name| PreviewMove {
            source_category_name: category.source_name.clone(),
            target_display_name: category.display_name.clone(),
            mod_name: name.clone(),
        })
    });
    ImportPreview {
        has_candidates: scan.has_candidates(),
        category_count: scan.categories.len(),
        mod_count: scan.mod_count(),
        source_roots: scan.source_roots(),
        target_characters: scan.target_characters(),
        preview_moves: moves.take(8).collect(),
        token,
    }
}

/// Scans and remembers the plan for [`migrate`].
pub fn preview_organization(mods_path: &Path, game_id: &str) -> ImportPreview {
    let scan = scan_import_candidates(mods_path, game_id);
    let token = token(&scan, mods_path, game_id);
    TOKENS.lock().unwrap_or_else(PoisonError::into_inner).insert(game_id.to_owned(), token.clone());
    describe(&scan, token)
}

/// Carries out a previewed plan. Fails when the folders changed since the preview.
pub fn migrate(mods_path: &Path, game_id: &str, token: &str) -> Result<ImportSummary> {
    let scan = scan_import_candidates(mods_path, game_id);
    {
        let mut tokens = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
        let current =
            tokens.get(game_id).is_some_and(|last| last == token) && self::token(&scan, mods_path, game_id) == token;
        ensure!(current, t!("backend.ipc.organization.scanExpired"));
        tokens.remove(game_id);
    }
    execute_import(&scan, mods_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_in_containers_and_under_other_names_are_found_and_moved() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for path in ["安可/A", "Encore/A", "Encore/B", "characters/安可/C", "characters/未知/D", "jinhsi", ".git/x"]
        {
            fs::create_dir_all(root.join(path)).unwrap();
            fs::write(root.join(path).join("mod.ini"), path).unwrap();
        }
        let character =
            |name: &str| ["安可", "encore"].contains(&name.to_lowercase().as_str()).then(|| "安可".to_owned());
        let found = scan(root, character);
        assert_eq!((found.categories.len(), found.existing.len(), found.mod_count()), (2, 1, 3));
        assert_eq!(found.source_roots(), [".", "characters"]);

        let summary = execute_import(&found, root).unwrap();
        assert_eq!((summary.migrated_mod_count, summary.migrated_category_count), (2, 1));
        assert_eq!(summary.skipped_conflicts[0].mod_name, "A");
        assert_eq!(fs::read_to_string(root.join("安可/A/mod.ini")).unwrap(), "安可/A");
        assert!(root.join("安可/B").exists() && root.join("安可/C").exists());
        // What still holds something stays: the conflict, and a folder of no known character.
        assert!(root.join("Encore/A").exists() && root.join("characters/未知/D").exists());
    }
}
