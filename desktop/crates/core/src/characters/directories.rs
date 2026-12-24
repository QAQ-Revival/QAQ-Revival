//! Where a character's Mods are, and the list of characters.
//!
//! Several folders may stand for one character, named by any of its aliases. Where they lie in the
//! library is up to [`shelves`]; everything else goes by the name alone. Arknights keeps
//! its library by category, item, part and version: there a character is an operator or a
//! category, and a Mod is a version whose name is the path below the character.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs,
};

use super::{
    catalog, fallbacks, hidden,
    images::{CoverLookup, ImageSource},
    inventory::{self, DISABLED_PREFIX, Listing, Listings, ModFolder},
    libraries, organization,
    shelves::{self, Finder, LibraryShelves, Place},
    skins::{self, assert_safe_path_segment, is_safe_path_segment},
};
use crate::{
    games::{
        arknights::{self, layout},
        settings::{self, mods_path},
    },
    mods::loaders,
    prelude::*,
    support::collate,
    system::windows::probe_writable_directory,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModCounts {
    pub mod_count: usize,
    pub enabled_count: usize,
}

/// A character's Mods in one of the game's loaders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderCounts {
    pub loader: String,
    #[serde(flatten)]
    pub counts: ModCounts,
}

/// A character that has a folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterEntry {
    pub display_name: String,
    pub disk_name: String,
    pub canonical_en_name: Option<String>,
    /// The catalogue knows this character.
    pub mapped: bool,
    pub root: PathBuf,
    /// Nothing for Arknights and in a library that is not sorted into tabs yet.
    pub place: Option<Place>,
    /// Mods of all loaders together once `mods::loaders::with_counts` went over the list.
    pub counts: ModCounts,
    /// Everything in the folder, Mods included.
    pub file_count: usize,
    pub has_info_json: bool,
    /// Empty while the game has a single loader.
    pub loaders: Vec<LoaderCounts>,
}

/// The characters of a library with what lies in their folders.
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub entries: Vec<CharacterEntry>,
    pub listings: Listings,
    /// Every folder with the name the library knows it by.
    pub folders: Vec<(String, PathBuf)>,
    /// Arknights only: the folders above the versions, for `upkeep`.
    pub containers: Vec<layout::Container>,
}

/// A row of the character list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSummary {
    pub name: String,
    #[serde(flatten)]
    pub counts: ModCounts,
    pub cover: Option<ImageSource>,
    pub loaders: Vec<LoaderCounts>,
    /// Official outfits besides the default one.
    pub skin_count: usize,
    /// Every name the character is known by.
    pub search_terms: Vec<String>,
    /// Arknights operators only.
    pub parts: Option<CharacterParts>,
    /// Its tab, and the kind in a tab that has kinds. Nothing for Arknights.
    pub place: Option<Place>,
    /// A folder from before there were tabs, when everything of one kind lay in one.
    pub loose: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterParts {
    pub part_count: usize,
    pub enabled_part_count: usize,
    /// Keys of the parts the game itself has.
    pub original_parts: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CharacterList {
    pub characters: Vec<CharacterSummary>,
    /// Nothing for Arknights, which files its library by categories of its own.
    pub library: Option<LibraryShelves>,
    /// Every folder that was found, hidden characters included.
    pub entries: Vec<CharacterEntry>,
}

/// Where an import goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallTarget {
    pub character_name: String,
    /// Nothing while the game has no Mod folder.
    pub character_path: Option<PathBuf>,
}

/// An existing Mod found by its character and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMod {
    pub character_path: PathBuf,
    pub mod_path: PathBuf,
    pub folder_name: String,
    pub enabled: bool,
}

/// A character's value in one of the configuration's maps by character name.
#[derive(Clone, Debug, PartialEq)]
pub struct StoreEntry {
    /// The key it is saved under, or the canonical one when there is no value.
    pub key: String,
    pub value: Option<Value>,
    pub canonical_key: String,
}

/// Arknights keeps its library by part; see the head of this module.
pub(super) fn is_by_part(game_id: &str) -> bool {
    game_id == arknights::GAME
}

/// The Mods in a character's folder.
pub fn mod_folders(character_path: &Path, game_id: &str) -> Vec<ModFolder> {
    if is_by_part(game_id) {
        layout::versions(character_path).unwrap_or_default()
    } else {
        inventory::read_listing(character_path).unwrap_or_default().mods
    }
}

/// The folder of a Mod by its name, which may carry the `DISABLED_` prefix.
pub fn mod_folder_path(character_path: &Path, name: &str, game_id: &str) -> PathBuf {
    if is_by_part(game_id) { layout::folder_path(character_path, name) } else { character_path.join(name) }
}

impl CharacterEntry {
    fn new(name: &str, root: PathBuf, place: Option<Place>, game_id: &str) -> Self {
        let mapping = catalog::mapping_entry(name, game_id);
        Self {
            disk_name: name.to_owned(),
            mapped: mapping.is_some(),
            root,
            place,
            canonical_en_name: mapping.as_ref().map(|entry| entry.canonical_en_name.clone()),
            display_name: mapping.map_or_else(|| name.to_owned(), |entry| entry.display_name),
            ..Default::default()
        }
    }

    fn count(&mut self, listing: &Listing) {
        self.counts = listing.counts();
        self.file_count = listing.mods.len() + listing.files.len() + listing.links;
        self.has_info_json = listing.files.iter().any(|name| name.eq_ignore_ascii_case("info.json"));
    }

    fn count_from_disk(&mut self, game_id: &str) {
        let listing = if is_by_part(game_id) {
            Listing { mods: mod_folders(&self.root, game_id), ..Default::default() }
        } else {
            inventory::read_listing(&self.root).unwrap_or_default()
        };
        self.count(&listing);
    }
}

/// Orders two folders of one character. The greater one is the character's.
fn compare_folders(left: &CharacterEntry, right: &CharacterEntry) -> Ordering {
    let score = |entry: &CharacterEntry| {
        let bonus = |given: bool, points: usize| if given { points } else { 0 };
        bonus(entry.counts.mod_count > 0, 100_000)
            + bonus(entry.mapped, 1000)
            + bonus(entry.has_info_json, 100)
            + bonus(entry.file_count > 0, 10)
            + entry.counts.mod_count
    };
    let name = |entry: &CharacterEntry| catalog::normalize_name(&entry.disk_name);
    score(left)
        .cmp(&score(right))
        .then(left.counts.enabled_count.cmp(&right.counts.enabled_count))
        .then_with(|| collate::compare(&name(right), &name(left)))
}

/// Default characters of other games. Their empty folders came from a library that was set up
/// for the wrong game.
fn foreign_characters(game_id: &str) -> HashSet<String> {
    let own: HashSet<String> = catalog::default_characters(game_id).into_iter().collect();
    let others = fallbacks::GAMES.into_iter().filter(|other| *other != game_id);
    others.flat_map(catalog::default_characters).filter(|name| !own.contains(name)).collect()
}

/// One entry per character out of the folders found, in their order.
fn character_entries(
    folders: impl IntoIterator<Item = (String, PathBuf, Option<Place>)>,
    listings: &Listings,
    game_id: &str,
) -> Vec<CharacterEntry> {
    let foreign = foreign_characters(game_id);
    let mut entries: Vec<CharacterEntry> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (name, root, place) in folders {
        let mut entry = CharacterEntry::new(&name, root, place, game_id);
        if let Some(listing) = listings.get(&entry.root) {
            entry.count(listing);
        }
        if foreign.contains(&name) && entry.counts.mod_count == 0 && !entry.has_info_json {
            continue;
        }
        match places.get(&entry.display_name) {
            None => {
                places.insert(entry.display_name.clone(), entries.len());
                entries.push(entry);
            }
            Some(place) if compare_folders(&entry, &entries[*place]).is_gt() => entries[*place] = entry,
            Some(_) => {}
        }
    }
    entries
}

/// The whole library as it is on disk now. A reading that another caller began is not shared: it
/// may be from before the folders changed.
pub fn read_character_inventory(mods_path: &Path, game_id: &str) -> Result<Inventory> {
    libraries::settled();
    if is_by_part(game_id) {
        let layout::Inventory { characters, listings, containers } = layout::inventory(mods_path)?;
        let folders = characters.iter().map(|folder| (folder.name.clone(), folder.root.clone())).collect();
        let found = characters.into_iter().map(|folder| (folder.name, folder.root, None));
        let entries = character_entries(found, &listings, game_id);
        return Ok(Inventory { entries, listings, folders, containers });
    }
    let mut items = shelves::items(mods_path).with_context(|| mods_path.display().to_string())?;
    items.retain(|item| !organization::is_legacy_container(&item.name));
    let roots: Vec<_> = items.iter().map(|item| item.root.clone()).collect();
    let listings = inventory::scan_folders(&roots);
    let folders = items.iter().map(|item| (item.name.clone(), item.root.clone())).collect();
    let found = items.into_iter().map(|item| (item.name, item.root, item.place));
    Ok(Inventory { entries: character_entries(found, &listings, game_id), listings, folders, containers: Vec::new() })
}

/// The entries of [`read_character_inventory`], none when the folder cannot be read.
pub fn list_character_directories(mods_path: &Path, game_id: &str) -> Vec<CharacterEntry> {
    read_character_inventory(mods_path, game_id).map(|found| found.entries).unwrap_or_default()
}

/// Reads the library and describes every visible character, in the order of the list.
pub fn read_character_list(mods_path: &Path, game_id: &str) -> Result<CharacterList> {
    let inventory = read_character_inventory(mods_path, game_id)?;
    let covers = CoverLookup::new(game_id, Some((&inventory.folders, &inventory.listings)));
    let parts = if is_by_part(game_id) {
        let roster = arknights::part_counts::Roster::new(mods_path, &inventory.listings)?;
        Some((roster, arknights::preview::operator_catalogue()))
    } else {
        None
    };
    let mut visible = sort_character_entries(loaders::with_counts(inventory.entries.clone(), game_id), game_id);
    let hidden = hidden::HiddenNames::of(game_id);
    visible.retain(|entry| !hidden.contains(&entry.display_name));
    let mut characters: Vec<_> = visible
        .into_iter()
        .map(|entry| {
            let search_terms = catalog::alias_candidates(&entry.display_name, game_id, Some(&entry));
            CharacterSummary {
                cover: covers.cover(&entry.display_name, &search_terms, || Some(entry.root.clone())),
                parts: parts.as_ref().and_then(|(roster, originals)| roster.parts(&entry, &search_terms, originals)),
                skin_count: skins::official_skin_count(&entry.display_name, game_id),
                search_terms,
                loose: entry.place.is_some() && shelves::is_loose(&entry.disk_name),
                place: entry.place,
                name: entry.display_name,
                counts: entry.counts,
                loaders: entry.loaders,
            }
        })
        .collect();
    let library = if is_by_part(game_id) { None } else { Some(shelve(mods_path, game_id, &mut characters)?) };
    Ok(CharacterList { characters, library, entries: inventory.entries })
}

/// The tabs of the library. While it is not sorted its rows get the places they will have, and the
/// empty folders that only stood for what is a tab now are left out.
fn shelve(mods_path: &Path, game_id: &str, rows: &mut Vec<CharacterSummary>) -> Result<LibraryShelves> {
    let roster = catalog::default_characters(game_id);
    let library = LibraryShelves::read(mods_path, &roster, rows.iter().map(|row| row.name.as_str()))?;
    if !library.sorted {
        for row in rows.iter_mut() {
            row.place = Some(library.default_place(&row.name));
            row.loose = shelves::is_loose(&row.name);
        }
        rows.retain(|row| !row.loose || row.counts.mod_count > 0);
    }
    Ok(library)
}

/// The user's own order first, then by the number of Mods, then by name.
pub fn sort_character_entries(entries: Vec<CharacterEntry>, game_id: &str) -> Vec<CharacterEntry> {
    let ranks: HashMap<String, usize> = settings::character_order(game_id)
        .iter()
        .enumerate()
        .map(|(rank, name)| (catalog::normalize_name(&catalog::display_name(name, game_id)), rank))
        .collect();
    sort_by_ranks(entries, &ranks)
}

fn sort_by_ranks(mut entries: Vec<CharacterEntry>, ranks: &HashMap<String, usize>) -> Vec<CharacterEntry> {
    let rank = |entry: &CharacterEntry| {
        ranks.get(&catalog::normalize_name(&entry.display_name)).copied().unwrap_or(usize::MAX)
    };
    entries.sort_by(|left, right| {
        rank(left)
            .cmp(&rank(right))
            .then(right.counts.mod_count.cmp(&left.counts.mod_count))
            .then_with(|| collate::compare(&left.display_name, &right.display_name))
    });
    entries
}

/// The folder a character has under one of its names. When there are several it is the one the
/// character list shows.
fn resolve_directly(character_name: &str, mods_path: &Path, game_id: &str) -> Option<CharacterEntry> {
    let mapping = catalog::mapping_entry(character_name, game_id);
    let mut names = vec![character_name];
    if let Some(entry) = &mapping {
        names.extend([entry.display_name.as_str(), &entry.canonical_en_name]);
        names.extend(entry.jasm_name.iter().chain(&entry.aliases).map(String::as_str));
    }
    let finder = if is_by_part(game_id) { None } else { Some(Finder::new(mods_path).ok()?) };
    let folder_of = |name: &str| match &finder {
        Some(finder) => finder.find(name),
        None => Some(layout::character_root(mods_path, name)),
    };
    let mut seen = HashSet::new();
    let mut found = names
        .into_iter()
        .map(str::trim)
        .filter(|name| is_safe_path_segment(name) && seen.insert(catalog::normalize_name(name)))
        .filter_map(|name| Some((name, folder_of(name)?)))
        .filter(|(_, root)| root.is_dir())
        .map(|(name, root)| {
            let mut entry = CharacterEntry::new(name, root, None, game_id);
            if let Some(mapping) = mapping.as_ref().filter(|_| !entry.mapped) {
                entry.display_name.clone_from(&mapping.display_name);
                entry.canonical_en_name = Some(mapping.canonical_en_name.clone());
                entry.mapped = true;
            }
            entry
        });
    let mut best = found.next()?;
    let mut others = found.peekable();
    if others.peek().is_some() {
        best.count_from_disk(game_id);
    }
    for mut entry in others {
        entry.count_from_disk(game_id);
        if compare_folders(&entry, &best).is_gt() {
            best = entry;
        }
    }
    Some(best)
}

/// Finds a character's folder by any of its names.
pub fn resolve_character_entry(character_name: &str, game_id: &str) -> Option<CharacterEntry> {
    let mut entry = resolve_character_folder(character_name, game_id)?;
    entry.count_from_disk(game_id);
    Some(entry)
}

/// Like [`resolve_character_entry`] without counting the Mods.
pub fn resolve_character_folder(character_name: &str, game_id: &str) -> Option<CharacterEntry> {
    if !is_safe_path_segment(character_name) {
        return None;
    }
    libraries::settled();
    let mods_path = mods_path(game_id).filter(|folder| folder.exists())?;
    if is_by_part(game_id)
        && let Err(error) = arknights::service::validate_library(&mods_path, None)
    {
        warn!("Arknights library: {error:#}");
        return None;
    }
    resolve_directly(character_name, &mods_path, game_id).or_else(|| {
        let names: HashSet<String> = catalog::alias_candidates(character_name, game_id, None)
            .iter()
            .map(|name| catalog::normalize_name(name))
            .collect();
        let is_named = |name: &str| names.contains(&catalog::normalize_name(name));
        list_character_directories(&mods_path, game_id)
            .into_iter()
            .find(|entry| is_named(&entry.display_name) || is_named(&entry.disk_name))
    })
}

pub fn resolve_character_path(character_name: &str, game_id: &str) -> Option<PathBuf> {
    resolve_character_folder(character_name, game_id).map(|entry| entry.root)
}

/// The folder an import of this character goes to, created when missing. Fails for a hidden
/// character. An Arknights package goes beside the library; what it holds decides its place.
pub fn resolve_install_target(character_name: &str, game_id: &str) -> Result<InstallTarget> {
    let name = assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    hidden::assert_character_visible(&name, game_id)?;
    if let Some(mods_path) = mods_path(game_id) {
        fs::create_dir_all(&mods_path).with_context(|| mods_path.display().to_string())?;
    }
    let target = preview_install_target(&name, game_id)?;
    if let Some(folder) = &target.character_path {
        let label = t!("backend.validation.characterDirectory", canonicalCharacterName = target.character_name);
        probe_writable_directory(folder, &label)?;
    }
    Ok(target)
}

/// [`resolve_install_target`] without creating anything, also for hidden characters.
pub fn preview_install_target(character_name: &str, game_id: &str) -> Result<InstallTarget> {
    let name = assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    libraries::settled();
    let canonical = canonical_character_key(&name, game_id);
    let canonical = assert_safe_path_segment(&canonical, &t!("backend.validation.canonicalCharacterName"))?;
    let Some(mods_path) = mods_path(game_id) else {
        return Ok(InstallTarget { character_name: canonical, character_path: None });
    };
    let folder = if is_by_part(game_id) {
        arknights::service::validate_library(&mods_path, None)?;
        mods_path.join(layout::INCOMING).join(&canonical)
    } else {
        // Collections use aliases for their folders. An import joins the Mods that are there.
        match resolve_character_path(&name, game_id) {
            Some(folder) => folder,
            None => shelves::new_root(&mods_path, &canonical, None)?,
        }
    };
    ensure!(paths::is_inside(&folder, &mods_path), t!("backend.characters.directories.invalidCharacterPath"));
    Ok(InstallTarget { character_name: canonical, character_path: Some(folder) })
}

/// The folder of a Mod, or the one it would have when enabled if there is none.
pub fn resolve_character_mod_path(character_name: &str, mod_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    let name = assert_safe_path_segment(mod_name, &t!("backend.validation.modName"))?;
    let Some(folder) = resolve_character_path(character_name, game_id) else { return Ok(None) };
    let found = find_mod(&folder, &name, game_id).map(|found| found.mod_path);
    Ok(Some(found.unwrap_or_else(|| mod_folder_path(&folder, &name, game_id))))
}

/// An existing Mod of the primary loader, enabled or not.
pub fn resolve_existing_mod(character_name: &str, mod_name: &str, game_id: &str) -> Result<Option<ResolvedMod>> {
    let name = assert_safe_path_segment(mod_name, &t!("backend.validation.modName"))?;
    Ok(resolve_character_path(character_name, game_id).and_then(|folder| find_mod(&folder, &name, game_id)))
}

fn find_mod(character_path: &Path, mod_name: &str, game_id: &str) -> Option<ResolvedMod> {
    let found = |mod_path: PathBuf, enabled: bool| ResolvedMod {
        character_path: character_path.to_path_buf(),
        folder_name: mod_path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        mod_path,
        enabled,
    };
    if is_by_part(game_id) {
        return layout::resolve_mod(character_path, mod_name).map(|version| found(version.path, version.enabled));
    }
    [(mod_name.to_owned(), true), (format!("{DISABLED_PREFIX}{mod_name}"), false)]
        .into_iter()
        .map(|(folder, enabled)| found(character_path.join(folder), enabled))
        .find(|found| found.mod_path.exists())
}

/// The name a character is saved under in the configuration.
pub fn canonical_character_key(character_name: &str, game_id: &str) -> String {
    catalog::mapping_entry(character_name, game_id)
        .map(|entry| entry.display_name)
        .or_else(|| resolve_character_folder(character_name, game_id).map(|entry| entry.display_name))
        .unwrap_or_else(|| character_name.to_owned())
}

/// Finds a character in a map by character name, under any of its names.
pub fn store_entry(store: &Value, character_name: &str, game_id: &str) -> StoreEntry {
    let folder = resolve_character_folder(character_name, game_id);
    let canonical_key = match &folder {
        Some(entry) => entry.display_name.clone(),
        None => catalog::display_name(character_name, game_id),
    };
    let names = catalog::alias_candidates(character_name, game_id, folder.as_ref());
    find_in_store(store, &names, canonical_key)
}

pub(super) fn find_in_store(store: &Value, names: &[String], canonical_key: String) -> StoreEntry {
    let found = store.as_object().and_then(|store| {
        names.iter().find_map(|name| store.get_key_value(name)).or_else(|| {
            let names: HashSet<String> = names.iter().map(|name| catalog::normalize_name(name)).collect();
            store.iter().find(|(key, _)| names.contains(&catalog::normalize_name(key)))
        })
    });
    match found {
        Some((key, value)) => StoreEntry { key: key.clone(), value: Some(value.clone()), canonical_key },
        None => StoreEntry { key: canonical_key.clone(), value: None, canonical_key },
    }
}

/// A character's value in the configuration map `field`, such as `pinnedMods` or `modOrders`,
/// with the key to save it under. A value saved under another name moves to the canonical one.
pub fn config_value(field: &str, character_name: &str, game_id: &str) -> Result<(String, Option<Value>)> {
    config_value_at(&[field], character_name, game_id)
}

/// The value at a path of fields, null when there is none.
pub(super) fn value_at<'a>(config: &'a Config, path: &[&str]) -> &'a Value {
    let mut fields = path.iter();
    let Some(first) = fields.next() else { return &Value::Null };
    fields.fold(config.value(first), |value, field| &value[*field])
}

/// The map at a path of fields, made where it is missing.
pub fn map_at<'a>(config: &'a mut Config, path: &[&str]) -> &'a mut Map<String, Value> {
    let mut map = config.fields_mut();
    for field in path {
        let value = map.entry(*field).or_insert(Value::Null);
        if !value.is_object() {
            *value = Value::Object(Map::new());
        }
        let Value::Object(inner) = value else { unreachable!("made an object above") };
        map = inner;
    }
    map
}

/// [`config_value`] in a map further down.
pub(super) fn config_value_at(path: &[&str], character_name: &str, game_id: &str) -> Result<(String, Option<Value>)> {
    let entry = config::read(|config| store_entry(value_at(config, path), character_name, game_id));
    if entry.key != entry.canonical_key && entry.value.is_some() {
        config::update(|config| {
            let map = map_at(config, path);
            if let Some(value) = map.shift_remove(&entry.key) {
                map.insert(entry.canonical_key.clone(), value);
            }
            Ok(())
        })?;
    }
    Ok((entry.canonical_key, entry.value))
}

/// Keys of a Mod in caches by `character/Mod`, one for each name of the character.
pub fn character_mod_cache_keys(character_name: &str, mod_name: &str, game_id: &str) -> Vec<String> {
    // Genshin shares names of Mods with the older caches of other games.
    let prefix = if game_id == "genshin-impact" { "genshin-impact/" } else { "" };
    let folder = resolve_character_folder(character_name, game_id);
    let names = catalog::alias_candidates(character_name, game_id, folder.as_ref());
    names.iter().map(|name| format!("{prefix}{name}/{mod_name}")).collect()
}

/// Remembers when a character was last used and returns its canonical name.
pub fn track_character_usage(character_name: &str, game_id: &str) -> Result<String> {
    let name = canonical_character_key(character_name, game_id);
    config::update(|config| {
        map_at(config, &["characterUsage"]).insert(name.clone(), chrono::Utc::now().timestamp_millis().into());
        Ok(())
    })?;
    Ok(name)
}

/// Creates a folder for every character of the game that has none and is not hidden. Returns
/// how many were created.
pub fn ensure_default_character_folders(mods_path: &Path, game_id: &str) -> Result<usize> {
    if is_by_part(game_id) {
        arknights::service::validate_library(mods_path, None)?;
    }
    fs::create_dir_all(mods_path).with_context(|| mods_path.display().to_string())?;
    let mut present = HashSet::new();
    for entry in list_character_directories(mods_path, game_id) {
        let names = catalog::alias_candidates(&entry.display_name, game_id, Some(&entry));
        present.extend(names.iter().chain([&entry.disk_name]).map(|name| catalog::normalize_name(name)));
    }
    let hidden = hidden::HiddenNames::of(game_id);
    let sorted = !is_by_part(game_id) && shelves::is_sorted(mods_path);
    let finder = Finder::new(mods_path)?;
    let mut created = 0;
    for name in catalog::default_characters(game_id) {
        // The roster also names the older folders for what is no character. Those have tabs now, or
        // categories in an Arknights library.
        let obsolete = match game_id {
            arknights::GAME => name == "UI" || layout::is_category_folder(&name),
            _ => sorted && shelves::is_loose(&name),
        };
        if obsolete || present.contains(&catalog::normalize_name(&name)) || hidden.contains(&name) {
            continue;
        }
        let folder = if is_by_part(game_id) {
            layout::character_root(mods_path, &name)
        } else if finder.find(&name).is_some() {
            continue;
        } else {
            shelves::new_root(mods_path, &name, None)?
        };
        if !folder.exists() {
            fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
            created += 1;
        }
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, mod_count: usize) -> CharacterEntry {
        CharacterEntry {
            display_name: name.into(),
            disk_name: name.into(),
            counts: ModCounts { mod_count, enabled_count: 0 },
            ..Default::default()
        }
    }

    fn names(entries: &[CharacterEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.display_name.as_str()).collect()
    }

    #[test]
    fn the_list_follows_the_users_order_then_the_number_of_mods_then_pinyin() {
        let entries = || vec![entry("NPC", 0), entry("洛茜", 0), entry("安可", 0), entry("今汐", 3), entry("Anby", 5)];
        assert_eq!(names(&sort_by_ranks(entries(), &HashMap::new())), ["Anby", "今汐", "安可", "洛茜", "NPC"]);
        let ranks = [("npc".to_owned(), 0), ("安可".to_owned(), 1)].into();
        assert_eq!(names(&sort_by_ranks(entries(), &ranks)), ["NPC", "安可", "Anby", "今汐", "洛茜"]);
    }

    #[test]
    fn of_two_folders_of_a_character_the_one_with_mods_counts() {
        let mapped = CharacterEntry { mapped: true, has_info_json: true, file_count: 1, ..entry("安可", 0) };
        assert!(compare_folders(&entry("Encore", 1), &mapped).is_gt());
        assert!(compare_folders(&mapped, &entry("Encore", 0)).is_gt());
        // Alike in everything, the first by name wins.
        assert!(compare_folders(&entry("a", 1), &entry("b", 1)).is_gt());
    }

    #[test]
    fn a_saved_value_is_found_under_an_alias_and_in_another_case() {
        let store = json!({ "Encore": ["a"], "JINHSI": ["b"] });
        let find = |names: &[&str]| {
            find_in_store(&store, &names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>(), "正名".into())
        };
        assert_eq!(find(&["安可", "Encore"]).key, "Encore");
        assert_eq!(find(&["jinhsi"]).value, Some(json!(["b"])));
        assert_eq!(find(&["其他"]), StoreEntry { key: "正名".into(), value: None, canonical_key: "正名".into() });
        assert_eq!(find_in_store(&Value::Null, &["a".into()], "a".into()).value, None);
    }

    #[test]
    fn maps_of_the_configuration_are_made_where_they_are_missing() {
        let mut config = Config::default();
        config.set("characterSectionsByGame", "damaged");
        map_at(&mut config, &["characterSectionsByGame", "zzz"]).insert("安比".into(), json!([]));
        assert_eq!(value_at(&config, &["characterSectionsByGame", "zzz", "安比"]), &json!([]));
        assert_eq!(value_at(&config, &["characterSectionsByGame", "endfield", "安比"]), &Value::Null);
    }
}
