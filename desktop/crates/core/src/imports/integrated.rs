//! Packages that hold a whole `Mods` folder.

use std::collections::{BTreeSet, HashSet, VecDeque};

use super::{
    ALL_CHARACTERS, INTEGRATED_NAME, ImportResult, IntegratedCounts,
    folder::Folder,
    stage::{self, CopyOptions},
    target,
};
use crate::{
    characters::{catalog::normalize_name, directories, hidden, library::library_of, organization, shelves},
    desktop::notifications,
    games::{arknights, definitions::ARKNIGHTS, settings},
    mods::{
        appearance::{self, AppearanceTarget},
        conflicts,
    },
    prelude::*,
    support::collate,
    system,
};

/// How deep a `Mods` folder is looked for in a package.
const SEARCH_DEPTH: usize = 3;

/// Whether the folder has folders of characters with Mods in them. With `known_characters` only
/// folders named after a character of the game count.
pub fn is_likely_mods_root(folder: &Path, known_characters: bool, game_id: &str) -> bool {
    is_mods_root(&Folder::new(folder), known_characters, game_id)
}

fn is_mods_root(folder: &Folder, known_characters: bool, game_id: &str) -> bool {
    let known = |name: &str| !known_characters || organization::known_character_name(name, game_id).is_some();
    items(folder).iter().any(|(item, character)| known(&item.name) && character.visible_folders().any(Folder::has_files))
}

/// The items of a package. One made from a library sorted into tabs brings their places along.
fn items(folder: &Folder) -> Vec<(shelves::Item, Folder)> {
    let items = shelves::package_items(&folder.path).unwrap_or_default().into_iter();
    items.map(|item| (Folder::new(&item.root), item)).map(|(folder, item)| (item, folder)).collect()
}

/// The library inside `source`: the folder itself, or a `Mods` folder up to `max_depth` below.
pub fn find_mods_folder(source: &Path, max_depth: usize) -> Option<PathBuf> {
    find(&Folder::new(source), max_depth, &settings::active_game_id()).map(|folder| folder.path.clone())
}

fn is_named_mods(folder: &Folder) -> bool {
    folder.name().eq_ignore_ascii_case("mods")
}

fn find<'a>(source: &'a Folder, max_depth: usize, game_id: &str) -> Option<&'a Folder> {
    if is_mods_root(source, true, game_id) {
        return Some(source);
    }
    let mut queue = VecDeque::from([(source, 0)]);
    while let Some((folder, depth)) = queue.pop_front() {
        if is_named_mods(folder) && is_mods_root(folder, false, game_id) {
            return Some(folder);
        }
        if depth < max_depth {
            let mut children: Vec<_> = folder.visible_folders().collect();
            children.sort_by(|left, right| {
                is_named_mods(right).cmp(&is_named_mods(left)).then_with(|| collate::compare(&left.name(), &right.name()))
            });
            queue.extend(children.into_iter().map(|child| (child, depth + 1)));
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntegratedPackage {
    pub mods_folder: PathBuf,
    pub counts: IntegratedCounts,
    pub characters: Vec<String>,
}

/// What an integrated pack holds, or nothing when `source` is none.
pub fn inspect(source: &Path) -> Option<IntegratedPackage> {
    inspect_folder(&Folder::new(source), &settings::active_game_id())
}

pub(super) fn find_in(source: &Folder, game_id: &str) -> Option<PathBuf> {
    find(source, SEARCH_DEPTH, game_id).map(|folder| folder.path.clone())
}

pub(super) fn inspect_folder(source: &Folder, game_id: &str) -> Option<IntegratedPackage> {
    let library = find(source, SEARCH_DEPTH, game_id)?;
    let mut package = IntegratedPackage { mods_folder: library.path.clone(), ..Default::default() };
    for (item, character) in items(library) {
        let mods = character.visible_folders().filter(|folder| folder.has_files()).count();
        let files = character.files().iter().filter(|name| !name.starts_with('.')).count();
        package.counts.mods += mods;
        package.counts.items += mods + files;
        if mods + files > 0 {
            package.characters.push(item.name);
        }
    }
    package.counts.characters = package.characters.len();
    Some(package)
}

#[derive(Clone, Debug, Default)]
pub struct IntegratedProgress {
    pub current: usize,
    pub total: usize,
    pub mod_name: String,
}

#[derive(Clone, Default)]
pub struct IntegratedOptions {
    pub game_id: String,
    pub loader: String,
    /// The chosen appearance applies to the Mods of this character only.
    pub character_name: String,
    pub appearance: AppearanceTarget,
    pub cancel: task::CancelToken,
}

/// A Mod or a loose file of a pack and where it goes.
struct Entry {
    character: String,
    name: String,
    label: String,
    source: PathBuf,
    target: PathBuf,
    is_mod: bool,
}

fn strip_disabled(name: &str) -> &str {
    super::strip_prefix(name, &["DISABLED_"])
}

fn plan(library: &Path, mods: &Path, game_id: &str) -> Result<Vec<Entry>> {
    let library = Folder::new(library);
    let mut entries = Vec::new();
    for (item, folder) in items(&library) {
        let given = item.name;
        let character = directories::canonical_character_key(&given, game_id);
        let home = library_of(game_id);
        let target = match home.incoming_root(mods, &character) {
            Some(folder) => folder,
            None => home.new_root(mods, &character, item.place.as_ref())?,
        };
        let shown = if character == given { character.clone() } else { format!("{given} -> {character}") };
        // Mods of a hidden character stay off. In the other library their state is the author's.
        let disable = game_id == ARKNIGHTS || hidden::is_character_hidden(&character, game_id);
        let mut add = |name: String, is_mod: bool| {
            let disabled = strip_disabled(&name) != name;
            let target_name = if is_mod && disable && !disabled {
                format!("DISABLED_{}", super::strip_prefix(&name, &["DISABLE_"]))
            } else {
                name.clone()
            };
            entries.push(Entry {
                character: character.clone(),
                label: format!("{shown} / {name}"),
                source: folder.path.join(&name),
                target: target.join(target_name),
                name,
                is_mod,
            });
        };
        for child in folder.visible_folders().filter(|child| child.has_files()) {
            add(child.name(), true);
        }
        for file in folder.files().iter().filter(|file| !file.starts_with('.')) {
            add(file.clone(), false);
        }
    }
    Ok(entries)
}

/// Installs the library inside `source` into the current one. Nothing when there is none. Every
/// destination is checked before the first Mod is copied.
pub fn install(
    source: &Path,
    options: &IntegratedOptions,
    progress: &dyn Fn(IntegratedProgress),
) -> Result<Option<ImportResult>> {
    let game_id = if options.game_id.is_empty() { settings::active_game_id() } else { options.game_id.clone() };
    let game_id = game_id.as_str();
    let Some(library) = find_in(&Folder::new(source), game_id) else { return Ok(None) };
    let route = target::resolve(game_id, &options.loader)?;
    ensure!(!route.root.as_os_str().is_empty(), t!("backend.imports.integrated.modsPathMissing"));
    let mut result = ImportResult {
        success: true,
        integrated_package: true,
        mod_mode: "integrated".into(),
        mod_name: INTEGRATED_NAME.into(),
        character_name: ALL_CHARACTERS.into(),
        ..Default::default()
    };
    if paths::same(&library, &route.root) {
        return Ok(Some(result));
    }
    if !route.other {
        system::windows::probe_writable_directory(&route.root, &t!("backend.paths.modsDirectory"))?;
    }
    let entries = plan(&library, &route.root, game_id)?;
    // Every destination is checked before the first Mod is installed. Interrupted replacements
    // of older versions can hold the only copy of edited scripts, so nothing is ever replaced.
    route.check_members(entries.iter().map(|entry| entry.source.as_path()))?;
    let mut taken = HashSet::new();
    for entry in &entries {
        stage::check_destination(&entry.target)?;
        let name = entry.target.file_name().unwrap_or_default().to_string_lossy();
        let free = taken.insert(paths::comparable(entry.target.with_file_name(strip_disabled(&name))));
        ensure!(free, t!("backend.ipc.mods.targetNameExists", newName = entry.name));
    }

    let total = entries.len().max(1);
    let report = |current: usize, label: &str| {
        progress(IntegratedProgress { current, total, mod_name: label.into() });
    };
    report(0, &t!("backend.imports.integrated.preparingPackage"));
    let chosen = normalize_name(&directories::canonical_character_key(&options.character_name, game_id));
    let publish = |entry: &Entry| {
        stage::copy_package(
            &entry.source,
            &entry.target,
            &route.root,
            stage::PublishOptions { game_id, character_name: &entry.character, loader: &options.loader },
            &mut CopyOptions { cancel: options.cancel.clone(), progress: None },
        )
    };
    for (index, entry) in entries.iter().enumerate() {
        options.cancel.check()?;
        report(index, &entry.label);
        let adopted = publish(entry)?;
        if !entry.is_mod {
            continue;
        }
        if let Some(adopted) = adopted {
            result.installed_mod_dirs.push(adopted.target_path);
        } else {
            let requested = !options.character_name.is_empty() && normalize_name(&entry.character) == chosen;
            let assigned = appearance::assign_installed_mod(&appearance::InstalledMod {
                game_id,
                character_name: &entry.character,
                mod_name: strip_disabled(&entry.name),
                mod_dir: &entry.target,
                requested: requested.then_some(&options.appearance),
                source: if requested { "explicit-integrated" } else { "integrated-import" },
                ignore_stored: false,
            });
            if let Err(error) = assigned {
                warn!("{} has no appearance: {error:#}", entry.label);
            }
            result.installed_mod_dirs.push(entry.target.clone());
            result.primary_mod_dirs.push(entry.target.clone());
        }
        report(index + 1, &entry.label);
    }
    ensure!(!result.installed_mod_dirs.is_empty(), t!("backend.imports.integrated.integratedContentEmpty"));
    let characters: BTreeSet<_> = entries.iter().map(|entry| entry.character.clone()).collect();
    result.character_count = characters.len();
    result.affected_characters = characters.into_iter().collect();
    if game_id == ARKNIGHTS {
        file_arknights(&mut result)?;
    }
    result.mod_count = result.installed_mod_dirs.len();
    conflicts::clear_conflict_cache(None, game_id);
    notifications::notify_all_mods_changed(ALL_CHARACTERS, game_id);
    info!("Installed {} Mods of {} characters from {}", result.mod_count, result.character_count, library.display());
    Ok(Some(result))
}

fn file_arknights(result: &mut ImportResult) -> Result<()> {
    let mut filed = arknights::service::Imported::default();
    for folder in &result.primary_mod_dirs {
        let imported = arknights::service::prepare_imported_mod(folder, true)?;
        filed.installed.extend(imported.installed);
        filed.unavailable.extend(imported.unavailable);
        filed.skipped.extend(imported.skipped);
    }
    result.skipped = filed.installed.is_empty();
    result.versions = arknights::service::describe_versions(&filed.installed);
    result.unavailable_versions = arknights::service::describe_versions(&filed.unavailable);
    result.skipped_versions = filed.skipped;
    result.primary_mod_dirs = filed.installed.clone();
    result.installed_mod_dirs = filed.installed;
    Ok(())
}
