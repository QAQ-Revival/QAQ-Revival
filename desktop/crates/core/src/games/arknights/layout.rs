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
use super::files::{self, file_name, is_disabled, strip_disabled};
use crate::{
    characters::inventory::{self, Entry, EntryKind, Listings, TreeRoot},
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
pub fn depth_of(root: &Path) -> usize {
    let operator = root.parent().is_some_and(|parent| file_name(parent) == OPERATORS);
    let category = Category::of_folder(&file_name(root)).filter(|_| !operator);
    category.unwrap_or(Category::Operators).depth()
}

fn version(directory: &Path, levels: &[&str], folder: &str) -> Version {
    let separator = SEPARATOR.to_string();
    let mod_name: Vec<_> = levels.iter().copied().chain([strip_disabled(folder)]).collect();
    let (mod_name, enabled) = (mod_name.join(&separator), !is_disabled(folder));
    let name = if enabled { mod_name.clone() } else { format!("{PREFIX}{mod_name}") };
    Version { path: directory.join(folder), name, mod_name, enabled }
}

/// The versions in one character's folder, none when it does not exist.
pub fn versions(root: &Path) -> Result<Vec<Version>> {
    versions_below(root, depth_of(root))
}

fn versions_below(root: &Path, depth: usize) -> Result<Vec<Version>> {
    fn visit(directory: &Path, levels: &[&str], depth: usize, found: &mut Vec<Version>) -> Result<()> {
        for name in folders(directory)? {
            if levels.len() + 1 == depth {
                found.push(version(directory, levels, &name));
            } else {
                visit(&directory.join(&name), &[levels, &[&name]].concat(), depth, found)?;
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    visit(root, &[], depth, &mut found)?;
    Ok(found)
}

/// The names of the folders in a folder, apart from hidden ones and links. None when it is missing.
fn folders(directory: &Path) -> Result<Vec<String>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match files::read_folder(directory) {
        Ok(children) => {
            let shown = |child: &files::Child| child.kind == super::stat::Kind::Folder && !child.name.starts_with('.');
            Ok(children.into_iter().filter(shown).map(|child| child.name).collect())
        }
        Err(error) if matches!(error.kind(), NotFound | NotADirectory) => Ok(Vec::new()),
        Err(error) => Err(error).with_context(|| directory.display().to_string()),
    }
}

/// Every folder a character stands for: the operators, then the categories.
pub fn character_folders(library: &Path) -> Result<Vec<CharacterFolder>> {
    let folder = |base: &Path, name: String| CharacterFolder { root: base.join(&name), name };
    let base = operator_base(library);
    let own = folders(&base)?.into_iter().map(|name| folder(&base, name));
    let rest = folders(library)?.into_iter().filter(|name| is_category_folder(name)).map(|name| folder(library, name));
    Ok(own.chain(rest).collect())
}

/// Lists the whole library, each folder once.
pub fn inventory(library: &Path) -> Result<Inventory> {
    let characters = character_folders(library)?;
    let roots: Vec<_> = characters
        .iter()
        .map(|character| TreeRoot { path: character.root.clone(), depth: depth_of(&character.root) })
        .collect();
    let (mut listings, mut containers) = (Listings::new(), Vec::new());
    for ((character, root), entries) in characters.iter().zip(&roots).zip(inventory::scan_tree(&roots)) {
        let mut own = inventory::Listing::default();
        let container = |directory: PathBuf, level| Container {
            directory,
            name: character.name.clone(),
            level,
            children: Vec::new(),
        };
        // The container of each level the scan is in, by its place in `containers`, and its name.
        let mut open = vec![(containers.len(), String::new())];
        containers.push(container(character.root.clone(), 0));
        for found in entries {
            let (level, entry) = (found.level, found.entry);
            open.truncate(level);
            let Some((parent, _)) = open.last() else { continue };
            containers[*parent].children.push(entry.clone());
            match entry.kind {
                EntryKind::File if level == 1 => own.files.push(entry.name),
                EntryKind::Link if level == 1 => own.links += 1,
                EntryKind::Folder if !entry.name.starts_with('.') => {
                    if level == root.depth {
                        let levels: Vec<_> = open[1..].iter().map(|(_, name)| name.as_str()).collect();
                        own.mods.push(version(&containers[*parent].directory, &levels, &entry.name));
                    } else {
                        let directory = containers[*parent].directory.join(&entry.name);
                        open.push((containers.len(), entry.name));
                        containers.push(container(directory, level));
                    }
                }
                _ => {}
            }
        }
        listings.insert(character.root.clone(), own);
    }
    Ok(Inventory { characters, listings, containers })
}

pub fn all_versions(library: &Path) -> Result<Vec<Version>> {
    Ok(inventory(library)?.versions().cloned().collect())
}

/// The folder of a Mod name below its character's folder. The name may carry the prefix.
pub fn folder_path(root: &Path, name: &str) -> PathBuf {
    let mut levels: Vec<_> = strip_disabled(name).split(SEPARATOR).map(str::to_owned).collect();
    if is_disabled(name)
        && let Some(last) = levels.last_mut()
    {
        last.insert_str(0, PREFIX);
    }
    root.join(levels.iter().collect::<PathBuf>())
}

/// The folder of a version, switched on or off, when there is one.
pub fn resolve_mod(root: &Path, mod_name: &str) -> Option<Version> {
    [mod_name.to_owned(), format!("{PREFIX}{mod_name}")].into_iter().find_map(|name| {
        let path = folder_path(root, &name);
        let enabled = !is_disabled(&name);
        path.exists().then(|| Version { path, enabled, mod_name: mod_name.to_owned(), name })
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identified {
    pub name: ModName,
    pub enabled: bool,
}

/// The names of the levels from the library down to a folder, none for a place outside.
pub(super) fn levels(library: &Path, directory: &Path) -> Vec<String> {
    if !paths::is_inside(directory, library) {
        return Vec::new();
    }
    let below = directory.iter().skip(library.iter().count());
    below.map(|level| level.to_string_lossy().into_owned()).collect()
}

/// The character and Mod name of a version's folder, nothing for any other place.
pub fn identify(library: &Path, directory: &Path) -> Option<Identified> {
    let levels = levels(library, directory);
    let category = Category::of_folder(levels.first()?)?;
    let first = if category == Category::Operators { 1 } else { 0 };
    let (character_name, rest) = (levels.get(first)?, levels.get(first + 1..)?);
    let (folder, parts) = rest.split_last().filter(|_| rest.len() == category.depth())?;
    let parts: Vec<_> = parts.iter().map(String::as_str).collect();
    let version = version(Path::new(""), &parts, folder);
    Some(Identified { name: ModName::new(character_name, version.mod_name), enabled: version.enabled })
}

/// Every version of the item a version belongs to.
pub fn item_versions(library: &Path, directory: &Path) -> Result<Vec<Version>> {
    let levels = levels(library, directory);
    ensure!(levels.len() > 2, t!("arknights.errors.invalidPath"));
    versions_below(&library.join(&levels[0]).join(&levels[1]), levels.len() - 2)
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
pub fn prune(library: &Path, directory: &Path) {
    for folder in directory.ancestors() {
        let levels = levels(library, folder);
        let kept = match levels.first().map(|top| Category::of_folder(top)) {
            None => return,
            Some(Some(Category::Operators)) => 2,
            Some(Some(_)) => 1,
            // What is no category goes with its last package.
            Some(None) => 0,
        };
        if levels.len() <= kept || std::fs::remove_dir(folder).is_err() {
            return;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub version: u32,
    /// `filing` while an older library is being brought over, `settings` until the lists kept
    /// by name follow; see [`super::migration`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

pub fn state(library: &Path) -> Option<Mark> {
    serde_json::from_slice(&std::fs::read(library.join(MARKER)).ok()?).ok()
}

/// Whether the library is in this layout and settled.
pub fn is_current(library: &Path) -> bool {
    state(library).is_some_and(|mark| mark.version == VERSION && mark.state.is_none())
}

pub fn mark(library: &Path, state: Option<&str>) -> Result<()> {
    let mark = Mark { version: VERSION, state: state.map(str::to_owned) };
    write_new(&library.join(MARKER), &serde_json::to_string(&mark)?)
}

/// Writes a file beside its place and moves it there.
pub(super) fn write_new(file: &Path, text: &str) -> Result<()> {
    let mut beside = file.as_os_str().to_owned();
    beside.push(".new");
    std::fs::write(&beside, text).with_context(|| file.display().to_string())?;
    files::rename_directory(Path::new(&beside), file)
}
