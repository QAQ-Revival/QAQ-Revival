//! The Arknights library on disk: 干员/<operator>/<part>/<version>, and for everything else
//! <category>/<item>[/<part>]/<version>. Only a version's folder can carry the DISABLED_ prefix,
//! so several versions contributing different resources can be enabled together.
//!
//! The rest of the manager addresses a Mod by a character and a Mod name. Here the character is an
//! operator or the folder of another category, and the Mod name is the path below it, its levels
//! joined by a mark no folder may contain, so that it stays a single path segment to everyone else.

pub use super::library::{Category, SEPARATOR, is_category_folder};
/// One version of a part, listed the way a Mod folder is.
pub use crate::characters::inventory::ModFolder as Version;
use crate::{
    characters::inventory::{Entry, Listings},
    prelude::*,
};

pub const MARKER: &str = ".qaqr-layout.json";
pub const VERSION: u32 = 2;
/// Imports are unpacked here before they are filed; see [`super::filing`].
pub const INCOMING: &str = ".qaqr-incoming";
/// Folders of the older layout wait here while they are filed; see [`super::migration`].
pub const PENDING: &str = ".qaqr-legacy";
pub const PREFIX: &str = "DISABLED_";
/// The folder that holds the operators.
pub const OPERATORS: &str = Category::Operators.folder();

/// How the rest of the manager names a version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModName {
    pub character_name: String,
    pub mod_name: String,
}

impl ModName {
    pub fn new(character_name: impl Into<String>, mod_name: impl Into<String>) -> Self {
        Self { character_name: character_name.into(), mod_name: mod_name.into() }
    }

    /// `character/Mod`, the form lists and presets use.
    pub fn id(&self) -> String {
        format!("{}/{}", self.character_name, self.mod_name)
    }
}

/// A folder that stands for a character: an operator's own, or a category's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterFolder {
    pub name: String,
    pub root: PathBuf,
}

/// A folder above the versions, for [`super::upkeep`].
#[derive(Clone, Debug)]
pub struct Container {
    pub directory: PathBuf,
    /// The character it belongs to.
    pub name: String,
    /// 0 for the character's own folder.
    pub level: usize,
    pub children: Vec<Entry>,
}

/// Every version in the library, by character.
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub characters: Vec<CharacterFolder>,
    pub listings: Listings,
    pub containers: Vec<Container>,
}

impl Inventory {
    /// The versions of all characters, in the order of the library.
    pub fn versions(&self) -> impl Iterator<Item = &Version> {
        self.characters.iter().filter_map(|character| self.listings.get(&character.root)).flat_map(|own| &own.mods)
    }
}

pub fn operator_base(library: &Path) -> PathBuf {
    library.join(OPERATORS)
}

/// The folder that stands for a character.
pub fn character_root(library: &Path, name: &str) -> PathBuf {
    if is_category_folder(name) { library.join(name) } else { operator_base(library).join(name) }
}

/// The levels between a character's folder and its versions, the version included.
pub fn depth_of(_root: &Path) -> usize {
    todo!()
}

/// The versions in one character's folder, none when it does not exist.
pub fn versions(_root: &Path) -> Result<Vec<Version>> {
    todo!()
}

pub fn character_folders(_library: &Path) -> Result<Vec<CharacterFolder>> {
    todo!()
}

/// Lists the whole library, each folder once.
pub fn inventory(_library: &Path) -> Result<Inventory> {
    todo!()
}

pub fn all_versions(library: &Path) -> Result<Vec<Version>> {
    Ok(inventory(library)?.versions().cloned().collect())
}

/// The folder of a Mod name below its character's folder. The name may carry the prefix.
pub fn folder_path(_root: &Path, _name: &str) -> PathBuf {
    todo!()
}

/// The folder of a version, switched on or off, when there is one.
pub fn resolve_mod(_root: &Path, _mod_name: &str) -> Option<Version> {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identified {
    pub name: ModName,
    pub enabled: bool,
}

/// The character and Mod name of a version's folder, nothing for any other place.
pub fn identify(_library: &Path, _directory: &Path) -> Option<Identified> {
    todo!()
}

/// What a version is called beside the others of its part.
pub fn version_label(mod_name: &str) -> &str {
    mod_name.rsplit(SEPARATOR).next().unwrap_or_default()
}

/// The part a version is of.
pub fn part_label(mod_name: &str) -> String {
    let levels: Vec<_> = mod_name.split(SEPARATOR).collect();
    levels[..levels.len() - 1].join(" · ")
}

/// Removes a folder nothing is left in, and the ones above it. An operator's own folder and a
/// category's stay.
pub fn prune(_library: &Path, _directory: &Path) {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub version: u32,
    /// `filing` while an older library is being brought over, `settings` until the lists kept
    /// by name follow; see [`super::migration`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

pub fn state(_library: &Path) -> Option<Mark> {
    todo!()
}

/// Whether the library is in this layout and settled.
pub fn is_current(library: &Path) -> bool {
    state(library).is_some_and(|mark| mark.version == VERSION && mark.state.is_none())
}

pub fn mark(_library: &Path, _state: Option<&str>) -> Result<()> {
    todo!()
}
