//! Libraries of older versions, with characters in a `characters` folder or under other names.
//! Nothing moves before the user saw the plan and agreed.

use crate::prelude::*;

/// Folders that used to hold the characters.
pub const LEGACY_CONTAINERS: [&str; 2] = ["character", "characters"];

/// A character folder that belongs elsewhere, with its Mods.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    let _ = (name, game_id);
    todo!()
}

pub fn is_legacy_container(name: &str) -> bool {
    LEGACY_CONTAINERS.contains(&super::catalog::normalize_name(name).as_str())
}

pub fn scan_import_candidates(mods_path: &Path, game_id: &str) -> ImportScan {
    let _ = (mods_path, game_id);
    todo!()
}

/// Moves every Mod of the scan to its character and removes the folders left empty.
pub fn execute_import(scan: &ImportScan, mods_path: &Path) -> Result<ImportSummary> {
    let _ = (scan, mods_path);
    todo!()
}

/// Scans and remembers the plan for [`migrate`].
pub fn preview_organization(mods_path: &Path, game_id: &str) -> ImportPreview {
    let _ = (mods_path, game_id);
    todo!()
}

/// Carries out a previewed plan. Fails when the folders changed since the preview.
pub fn migrate(mods_path: &Path, game_id: &str, token: &str) -> Result<ImportSummary> {
    let _ = (mods_path, game_id, token);
    todo!()
}
