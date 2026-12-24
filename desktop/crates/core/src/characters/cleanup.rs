//! Files and folders lying where no Mod can be, and Mods in another character's folder.

use std::{
    collections::{HashMap, HashSet},
    fs,
};

use icu_normalizer::ComposingNormalizerBorrowed;

use super::{
    catalog,
    directories::{canonical_character_key, resolve_install_target},
    inventory::{Entry, EntryKind, read_folder, without_disabled_prefix},
    organization::{is_legacy_container, known_character_name},
    shelves,
};
use crate::{
    desktop::notifications::{ALL_CHARACTERS, notify_all_mods_changed},
    games::{arknights, settings},
    mods::conflicts::clear_conflict_cache,
    prelude::*,
    system::files::{directory_has_any_file, move_directory_with_fallback},
};

/// The category for everything that is of no character.
const OTHER: &str = "其他";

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

/// Folders right in the Mod folder that belong there without being a character's.
fn belongs_to_root(name: &str) -> bool {
    const NAMES: [&str; 27] = [
        "character",
        "characters",
        "shaderfixes",
        "shaderfix",
        "buffer",
        "buffers",
        "resources",
        "resource",
        "qaqm",
        "mods",
        "npc",
        "ui",
        "功能",
        "大世界",
        "world",
        "openworld",
        "overworld",
        "weapon",
        "weapons",
        "武器",
        "vehicle",
        "vehicles",
        "载具",
        "lightcone",
        "lightcones",
        "光椎",
        "光锥",
    ];
    let key = catalog::normalize_name(name);
    key.is_empty() || NAMES.contains(&key.as_str())
}

/// A folder that is a part of a Mod and no Mod of its own.
fn is_resource_folder(name: &str) -> bool {
    const NAMES: [&str; 15] = [
        "mesh",
        "meshes",
        "texture",
        "textures",
        "resource",
        "resources",
        "shader",
        "shaders",
        "shaderfix",
        "shaderfixes",
        "buffer",
        "buffers",
        "buf",
        "paks",
        "pak",
    ];
    NAMES.contains(&catalog::normalize_name(without_disabled_prefix(name)).as_str())
}

/// A file that belongs inside a Mod.
fn is_loose_file(name: &str) -> bool {
    const KINDS: [&str; 11] = ["ini", "dds", "buf", "ib", "vb", "png", "jpg", "jpeg", "webp", "bmp", "gif"];
    let name = name.trim().to_lowercase();
    // Covers belong to the character, and Explorer keeps files of its own.
    let is_cover = name.strip_prefix("_cover.").is_some_and(|kind| KINDS[5..].contains(&kind));
    if name.is_empty() || name.starts_with('.') || is_cover || name == "desktop.ini" || name == "thumbs.db" {
        return false;
    }
    let is_ini_backup = name.ends_with(".bak") && name.contains(".ini_");
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    is_ini_backup || KINDS.contains(&kind) || ["tags.json", "meta.json", "mod.json"].contains(&name.as_str())
}

/// One of the folders [`quarantine_loose_folders`] makes.
fn is_quarantine_folder(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with("disabled_loose-root-") || name.starts_with("disabled_loose-files-")
}

/// Marks that part the words of a folder name.
fn is_separator(c: char) -> bool {
    c.is_whitespace() || "_-.'\"`·•()[]{}【】（）<>《》:：|\\/".contains(c)
}

/// A name for comparing folder names with those of characters.
fn plain(name: &str) -> String {
    ComposingNormalizerBorrowed::new_nfkc().normalize(without_disabled_prefix(name)).trim().to_lowercase()
}

fn compact(name: &str) -> String {
    plain(name).chars().filter(|c| !is_separator(*c)).collect()
}

/// Every name of the characters of a game, the longest first.
struct Aliases(Vec<Alias>);

struct Alias {
    character_name: String,
    alias: String,
    compact: String,
    /// The whole first word has to be this name.
    whole: bool,
}

impl Aliases {
    fn of(game_id: &str) -> Self {
        let mut aliases = Vec::new();
        for name in catalog::default_characters(game_id) {
            let character_name = catalog::display_name(&name, game_id);
            if character_name.is_empty() || character_name == OTHER {
                continue;
            }
            for alias in catalog::alias_candidates(&name, game_id, None) {
                aliases.push((character_name.clone(), alias));
            }
        }
        Self::new(aliases)
    }

    fn new(names: Vec<(String, String)>) -> Self {
        let mut seen = HashSet::new();
        let mut aliases: Vec<Alias> = names
            .into_iter()
            .filter_map(|(character_name, alias)| {
                let compact = compact(&alias);
                let length = compact.chars().count();
                // Two Latin letters begin too many words.
                if length == 0 || !contains_chinese(&alias) && length < 3 {
                    return None;
                }
                let whole = length == 1;
                seen.insert((character_name.clone(), compact.clone())).then_some(Alias {
                    character_name,
                    alias,
                    compact,
                    whole,
                })
            })
            .collect();
        aliases.sort_by_key(|alias| std::cmp::Reverse(alias.compact.chars().count()));
        Self(aliases)
    }

    /// The character a folder's name begins with, unless it is the one the folder lies with.
    fn misplaced(&self, folder: &str, source: &str) -> Option<&Alias> {
        let source = catalog::normalize_name(source);
        let first = plain(folder).split(is_separator).next().map(compact).unwrap_or_default();
        let words = [compact(folder), first];
        let begins = |alias: &&Alias| {
            words.iter().any(|word| if alias.whole { *word == alias.compact } else { word.starts_with(&alias.compact) })
        };
        self.0.iter().filter(begins).find(|alias| catalog::normalize_name(&alias.character_name) != source)
    }
}

/// The character whose name a folder's begins with, for the Mods lying right in the Mod folder.
fn suggested_character(folder: &str, game_id: &str) -> Option<String> {
    let name = catalog::normalize_name(without_disabled_prefix(folder));
    let begins = |alias: &String| {
        let alias = catalog::normalize_name(alias);
        !alias.is_empty() && name != alias && name.starts_with(&alias)
    };
    let mut characters = catalog::default_characters(game_id).into_iter();
    let found = characters.find(|character| catalog::alias_candidates(character, game_id, None).iter().any(begins))?;
    Some(canonical_character_key(&found, game_id))
}

fn loose_item(entry: Entry, scope: &str, reason: LooseReason) -> LooseItem {
    let is_folder = entry.kind == EntryKind::Folder;
    let kind = if is_folder { "directory" } else { "file" };
    LooseItem {
        id: format!("{scope}:{kind}:{}", entry.name),
        name: entry.name,
        path: entry.path,
        is_folder,
        reason,
        suggested_character_name: None,
    }
}

/// Loose items in one character's folder.
fn scan_character(folder: &Path, character_name: &str, aliases: &Aliases) -> Vec<LooseItem> {
    let scope = if character_name.is_empty() { "character".to_owned() } else { format!("character:{character_name}") };
    let entries = read_folder(folder).unwrap_or_default();
    entries
        .into_iter()
        .filter(|entry| !entry.name.starts_with('.'))
        .filter_map(|entry| {
            let reason = match entry.kind {
                EntryKind::File if is_loose_file(&entry.name) => LooseReason::LooseFile,
                EntryKind::Folder if !is_quarantine_folder(&entry.name) && directory_has_any_file(&entry.path) => {
                    if is_resource_folder(&entry.name) {
                        LooseReason::ResourceDirectory
                    } else if contains_chinese(&entry.name) || aliases.misplaced(&entry.name, character_name).is_some()
                    {
                        // The other page offers to move those of another character.
                        return None;
                    } else {
                        LooseReason::NonChineseFolder
                    }
                }
                _ => return None,
            };
            Some(loose_item(entry, &scope, reason))
        })
        .collect()
}

/// The items of the library as folders, none when it is not there. Their paths say where they lie.
fn items(mods_path: &Path) -> Result<Vec<Entry>> {
    let items = shelves::items(mods_path).with_context(|| mods_path.display().to_string())?;
    let folder = |item: shelves::Item| Entry { kind: EntryKind::Folder, name: item.name, path: item.root };
    Ok(items.into_iter().map(folder).collect())
}

fn relative(mods_path: &Path, path: &Path) -> String {
    path.strip_prefix(mods_path).unwrap_or(path).display().to_string()
}

pub fn scan_loose_folders(mods_path: &Path, game_id: &str) -> Result<LooseScan> {
    let mut found = LooseScan { target_character_name: canonical_character_key(OTHER, game_id), ..Default::default() };
    // Arknights files its library by itself, see `games::arknights::upkeep`.
    if game_id == arknights::GAME || !mods_path.exists() {
        return Ok(found);
    }
    let mut entries = read_folder(mods_path).with_context(|| mods_path.display().to_string())?;
    entries.retain(|entry| !entry.name.starts_with('.'));
    // In a sorted library only a Mod can be loose at the top; everything else there is a tab.
    let sorted = shelves::is_sorted(mods_path);
    let top = if sorted {
        entries.retain(|entry| entry.kind == EntryKind::File);
        entries.extend(shelves::strays(mods_path)?);
        entries.len()
    } else {
        0
    };
    if sorted {
        entries.extend(items(mods_path)?);
    }
    let aliases = if entries.is_empty() { Aliases(Vec::new()) } else { Aliases::of(game_id) };
    for (index, entry) in entries.into_iter().enumerate() {
        let is_item = sorted && index >= top;
        match entry.kind {
            EntryKind::File if is_loose_file(&entry.name) => {
                found.root_files.push(loose_item(entry, "root", LooseReason::RootFile));
            }
            EntryKind::Folder if !belongs_to_root(&entry.name) => {
                let known = if is_item { Some(entry.name.clone()) } else { known_character_name(&entry.name, game_id) };
                if let Some(character_name) = known {
                    let items = scan_character(&entry.path, &character_name, &aliases);
                    if !items.is_empty() {
                        found.character_groups.push(LooseGroup {
                            character_name,
                            relative_path: relative(mods_path, &entry.path),
                            path: entry.path,
                            items,
                        });
                    }
                } else if directory_has_any_file(&entry.path) {
                    let suggested_character_name = suggested_character(&entry.name, game_id);
                    let item = loose_item(entry, "root", LooseReason::RootFolder);
                    found.root_folders.push(LooseItem { suggested_character_name, ..item });
                }
            }
            _ => {}
        }
    }
    Ok(found)
}

pub fn scan_misplaced_mods(mods_path: &Path, game_id: &str) -> Result<MisplacedScan> {
    let entries = if game_id == arknights::GAME { Vec::new() } else { items(mods_path)? };
    if entries.is_empty() {
        return Ok(MisplacedScan::default());
    }
    let aliases = Aliases::of(game_id);
    let characters = entries.into_iter().filter(|entry| {
        entry.kind == EntryKind::Folder
            && !is_quarantine_folder(&entry.name)
            && !belongs_to_root(&entry.name)
            && !is_legacy_container(&entry.name)
    });
    let characters = characters.filter_map(|entry| Some((known_character_name(&entry.name, game_id)?, entry)));
    Ok(group_misplaced(mods_path, characters, &aliases))
}

fn group_misplaced(
    mods_path: &Path,
    characters: impl Iterator<Item = (String, Entry)>,
    aliases: &Aliases,
) -> MisplacedScan {
    let mut groups: Vec<MisplacedGroup> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (source, folder) in characters {
        for entry in read_folder(&folder.path).unwrap_or_default() {
            let skipped = entry.kind != EntryKind::Folder
                || entry.name.starts_with('.')
                || is_quarantine_folder(&entry.name)
                || is_resource_folder(&entry.name);
            if skipped {
                continue;
            }
            let Some(alias) = aliases.misplaced(&entry.name, &source) else { continue };
            if !directory_has_any_file(&entry.path) {
                continue;
            }
            let target = &alias.character_name;
            let place = *places.entry(target.clone()).or_insert_with(|| {
                groups.push(MisplacedGroup { target_character_name: target.clone(), items: Vec::new() });
                groups.len() - 1
            });
            groups[place].items.push(MisplacedItem {
                id: format!("misplaced:{source}>{target}:directory:{}", entry.name),
                relative_path: relative(mods_path, &entry.path),
                name: entry.name,
                path: entry.path,
                source_character_name: source.clone(),
                target_character_name: target.clone(),
                matched_alias: alias.alias.clone(),
            });
        }
    }
    MisplacedScan { groups }
}

/// A path in the folder nothing has yet, numbered when the name is taken.
fn available_path(folder: &Path, name: &str) -> Result<PathBuf> {
    let numbered = (1..1000).map(|number| format!("{name} ({number})"));
    std::iter::once(name.to_owned())
        .chain(numbered)
        .map(|name| folder.join(name))
        .find(|path| !path.exists())
        .with_context(|| t!("backend.characters.cleanup.tooManyDuplicateFoldersFor", baseName = name))
}

fn new_quarantine(folder: &Path, kind: &str) -> Result<PathBuf> {
    let name = format!("DISABLED_loose-{kind}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let folder = available_path(folder, &name)?;
    fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
    Ok(folder)
}

impl CleanupResult {
    fn take(&mut self, items: &[&LooseItem], character_name: &str, folder: &Path) -> Result<()> {
        for item in items.iter().filter(|item| item.path.exists()) {
            let target_path = available_path(folder, &item.name)?;
            move_directory_with_fallback(&item.path, &target_path)?;
            self.moved.push(CleanupMove {
                name: item.name.clone(),
                character_name: character_name.to_owned(),
                source_path: item.path.clone(),
                target_path,
            });
        }
        Ok(())
    }

    fn announce(&self, game_id: &str) {
        clear_conflict_cache(None, game_id);
        notify_all_mods_changed(ALL_CHARACTERS, game_id);
        let targets: Vec<_> = self.targets.iter().map(|target| target.path.display().to_string()).collect();
        info!("[Cleanup] moved={}, targets={}", self.moved.len(), targets.join("; "));
    }
}

/// Moves loose items into new `DISABLED_loose-…` folders, all or those with the given ids.
pub fn quarantine_loose_folders(game_id: &str, selected: Option<&[String]>) -> Result<CleanupResult> {
    let mods_path = settings::configured_mods_path(game_id)?;
    let found = scan_loose_folders(&mods_path, game_id)?;
    let mut result = CleanupResult::default();
    if found.count() == 0 {
        return Ok(result);
    }
    result.requested_count = selected.map_or(found.count(), <[String]>::len);
    let is_wanted = |item: &&LooseItem| selected.is_none_or(|ids| ids.contains(&item.id));
    let mut tidy = || -> Result<()> {
        let root: Vec<_> = found.root_folders.iter().chain(&found.root_files).filter(is_wanted).collect();
        if !root.is_empty() {
            let target = resolve_install_target(&found.target_character_name, game_id)?;
            let folder = target
                .character_path
                .with_context(|| t!("backend.characters.cleanup.unableToResolveQuarantineCharacterFolder"))?;
            let path = new_quarantine(&folder, "root")?;
            result.targets.push(CleanupTarget {
                label: t!("backend.characters.cleanup.rootLooseItems"),
                character_name: target.character_name.clone(),
                path: path.clone(),
            });
            result.take(&root, &target.character_name, &path)?;
        }
        for group in &found.character_groups {
            let items: Vec<_> = group.items.iter().filter(is_wanted).collect();
            if items.is_empty() || !group.path.exists() {
                continue;
            }
            let path = new_quarantine(&group.path, "files")?;
            result.targets.push(CleanupTarget {
                label: t!("backend.characters.cleanup.characterLooseFiles", characterName = group.character_name),
                character_name: group.character_name.clone(),
                path: path.clone(),
            });
            result.take(&items, &group.character_name, &path)?;
        }
        Ok(())
    };
    let outcome = tidy();
    // Also after a failure: what was moved until then is somewhere else now.
    result.announce(game_id);
    outcome.map(|()| result)
}

/// Moves misplaced Mods to their characters, all or those with the given ids.
pub fn move_misplaced_mods(game_id: &str, selected: Option<&[String]>) -> Result<CleanupResult> {
    let mods_path = settings::configured_mods_path(game_id)?;
    let found = scan_misplaced_mods(&mods_path, game_id)?;
    let mut result = CleanupResult::default();
    if found.groups.is_empty() {
        return Ok(result);
    }
    result.requested_count = selected.map_or(found.count(), <[String]>::len);
    let mut tidy = || -> Result<()> {
        for group in &found.groups {
            let items: Vec<_> =
                group.items.iter().filter(|item| selected.is_none_or(|ids| ids.contains(&item.id))).collect();
            if items.is_empty() {
                continue;
            }
            let target = resolve_install_target(&group.target_character_name, game_id)?;
            let folder = target.character_path.with_context(|| {
                let name = &group.target_character_name;
                t!("backend.characters.cleanup.unableToResolveTargetCharacterFolder", targetCharacterName = name)
            })?;
            for item in items.into_iter().filter(|item| item.path.exists()) {
                let target_path = available_path(&folder, &item.name)?;
                move_directory_with_fallback(&item.path, &target_path)?;
                result.moved.push(CleanupMove {
                    name: item.name.clone(),
                    character_name: target.character_name.clone(),
                    source_path: item.path.clone(),
                    target_path,
                });
            }
            result.targets.push(CleanupTarget {
                label: target.character_name.clone(),
                character_name: target.character_name,
                path: folder,
            });
        }
        Ok(())
    };
    let outcome = tidy();
    result.announce(game_id);
    outcome.map(|()| result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases() -> Aliases {
        let names = [
            ("安可", "安可"),
            ("安可", "Encore"),
            ("椿", "椿"),
            ("椿", "Camellya"),
            ("秧秧", "秧秧"),
            ("秧秧·玄翎", "秧秧·玄翎"),
            ("简", "Jane"),
            ("X", "Yi"),
        ];
        Aliases::new(names.map(|(name, alias)| (name.to_owned(), alias.to_owned())).to_vec())
    }

    #[test]
    fn a_folder_belongs_to_the_character_its_name_begins_with() {
        let aliases = aliases();
        let target =
            |folder: &str, source: &str| aliases.misplaced(folder, source).map(|alias| alias.character_name.as_str());
        assert_eq!(target("DISABLED_Encore Swimsuit", "椿"), Some("安可"));
        assert_eq!(target("ＥＮＣＯＲＥ-v2", "椿"), Some("安可"));
        assert_eq!(target("安可泳装", "安可"), None);
        // A name of one character has to stand alone, and two Latin letters are no name.
        assert_eq!(target("椿 红裙", "安可"), Some("椿"));
        assert_eq!(target("椿树", "安可"), None);
        assert_eq!(target("Yin", "安可"), None);
        // The longer of two names that fit counts.
        assert_eq!(target("秧秧·玄翎 礼服", "安可"), Some("秧秧·玄翎"));
    }

    #[test]
    fn loose_files_are_those_of_a_mod_without_its_folder() {
        for name in ["mod.ini", "a.INI_2026.bak", "body.ib", "preview.png", "tags.json"] {
            assert!(is_loose_file(name), "{name}");
        }
        for name in [".qaqm-x.json", "_cover.png", "desktop.ini", "Thumbs.db", "readme.txt", "info.json"] {
            assert!(!is_loose_file(name), "{name}");
        }
        assert!(is_resource_folder("DISABLED_Textures") && !is_resource_folder("Textures 2"));
    }

    #[test]
    fn a_character_folder_gives_up_loose_parts_but_no_mods() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("安可");
        for name in
            ["泳装", "Textures", "Encore Dress", "Camellya Dress", "empty", "DISABLED_loose-files-20260101-000000"]
        {
            fs::create_dir_all(folder.join(name)).unwrap();
            if name != "empty" {
                fs::write(folder.join(name).join("a.dds"), "").unwrap();
            }
        }
        fs::write(folder.join("mod.ini"), "").unwrap();
        let mut found: Vec<_> =
            scan_character(&folder, "安可", &aliases()).into_iter().map(|item| (item.id, item.reason)).collect();
        found.sort_by(|left, right| left.0.cmp(&right.0));
        let expected = [
            ("character:安可:directory:Encore Dress", LooseReason::NonChineseFolder),
            ("character:安可:directory:Textures", LooseReason::ResourceDirectory),
            ("character:安可:file:mod.ini", LooseReason::LooseFile),
        ];
        assert_eq!(found, expected.map(|(id, reason)| (id.to_owned(), reason)));

        let entry = Entry { kind: EntryKind::Folder, name: "安可".into(), path: folder.clone() };
        let misplaced = group_misplaced(root.path(), [("安可".to_owned(), entry)].into_iter(), &aliases());
        assert_eq!(misplaced.groups[0].items[0].relative_path, r"安可\Camellya Dress");
        assert_eq!((misplaced.count(), misplaced.groups[0].target_character_name.as_str()), (1, "椿"));
        assert_eq!(misplaced.groups[0].items[0].matched_alias, "Camellya");
        assert_eq!(available_path(root.path(), "安可").unwrap(), root.path().join("安可 (1)"));
    }
}
