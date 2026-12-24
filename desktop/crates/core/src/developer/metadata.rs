//! Tags, notes and key names of a Mod, and copying them with its cover to another Mod.

use std::collections::BTreeMap;

use crate::prelude::*;

#[derive(Clone, Debug, Default)]
pub struct CopyModInfo {
    pub mod_path: PathBuf,
    pub mod_name: String,
    pub character_name: String,
    pub game_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopiedModInfo {
    pub source_mod_name: String,
    pub tags: Vec<String>,
    pub has_preview: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedModInfo {
    pub source_mod_name: String,
    pub tags: Vec<String>,
    /// True when the cover was copied too.
    pub copied_image: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModMeta {
    pub tags: Vec<String>,
    pub notes: String,
    /// Names for keys, by ini section.
    pub hotkey_aliases: BTreeMap<String, String>,
}

/// Changes to a Mod's metadata. A missing field stays as it is.
#[derive(Clone, Debug, Default)]
pub struct ModMetaPatch {
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
    /// Changed names only; an empty name removes one.
    pub hotkey_aliases: Option<BTreeMap<String, String>>,
}

/// Keeps the tags and cover of a Mod for [`import_mod_info`] and puts a summary on the clipboard.
pub fn copy_mod_info(_source: &CopyModInfo) -> Result<CopiedModInfo> {
    todo!()
}

pub fn import_mod_info(_mod_path: &Path) -> Result<ImportedModInfo> {
    todo!()
}

pub fn mod_meta(_mod_path: &Path) -> Result<ModMeta> {
    todo!()
}

pub fn set_mod_meta(_mod_path: &Path, _patch: ModMetaPatch) -> Result<()> {
    todo!()
}
