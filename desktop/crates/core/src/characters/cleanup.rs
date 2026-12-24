//! Files and folders lying where no Mod can be, and Mods in another character's folder.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LooseReason {
    RootFile,
    RootFolder,
    LooseFile,
    ResourceDirectory,
    NonChineseFolder,
}

/// Something lying outside every Mod.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LooseItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub is_folder: bool,
    pub reason: LooseReason,
    /// The character a folder's name begins with.
    pub suggested_character_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LooseGroup {
    pub character_name: String,
    pub path: PathBuf,
    /// The character's folder name.
    pub relative_path: String,
    pub items: Vec<LooseItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LooseScan {
    pub root_folders: Vec<LooseItem>,
    pub root_files: Vec<LooseItem>,
    pub character_groups: Vec<LooseGroup>,
    /// Where root items are put, the game's category for everything else.
    pub target_character_name: String,
}

impl LooseScan {
    pub fn count(&self) -> usize {
        self.root_folders.len() + self.root_files.len() + self.character_item_count()
    }
    pub fn character_item_count(&self) -> usize {
        self.character_groups.iter().map(|group| group.items.len()).sum()
    }
}

/// A Mod in the folder of one character whose name begins with another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MisplacedItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// Below the Mod folder.
    pub relative_path: String,
    pub source_character_name: String,
    pub target_character_name: String,
    /// The name that was recognised.
    pub matched_alias: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MisplacedGroup {
    pub target_character_name: String,
    pub items: Vec<MisplacedItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MisplacedScan {
    pub groups: Vec<MisplacedGroup>,
}

impl MisplacedScan {
    pub fn count(&self) -> usize {
        self.groups.iter().map(|group| group.items.len()).sum()
    }
}

/// Where things were moved to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupTarget {
    pub label: String,
    pub character_name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupMove {
    pub name: String,
    pub character_name: String,
    pub source_path: PathBuf,
    pub target_path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub moved: Vec<CleanupMove>,
    pub requested_count: usize,
    pub targets: Vec<CleanupTarget>,
}

/// Whether a text has a Chinese character. The first tells names of characters from file names.
pub fn contains_chinese(value: &str) -> bool {
    value.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'))
}

pub fn scan_loose_folders(mods_path: &Path, game_id: &str) -> Result<LooseScan> {
    let _ = (mods_path, game_id);
    todo!()
}

pub fn scan_misplaced_mods(mods_path: &Path, game_id: &str) -> Result<MisplacedScan> {
    let _ = (mods_path, game_id);
    todo!()
}

/// Moves loose items into new `DISABLED_loose-…` folders, all or those with the given ids.
pub fn quarantine_loose_folders(game_id: &str, selected: Option<&[String]>) -> Result<CleanupResult> {
    let _ = (game_id, selected);
    todo!()
}

/// Moves misplaced Mods to their characters, all or those with the given ids.
pub fn move_misplaced_mods(game_id: &str, selected: Option<&[String]>) -> Result<CleanupResult> {
    let _ = (game_id, selected);
    todo!()
}
