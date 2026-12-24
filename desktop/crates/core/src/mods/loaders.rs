//! The Mod loaders `games::definitions` declares, at work: which are there and switched on, what
//! their Mods count to, and the service behind every loader that does not own the game's Mod
//! folder right now.
//!
//! A game may declare several primary loaders (Endfield: EFMR and EFMI). The game configuration's
//! `primaryLoader` names the *current* one: it owns the game's Mod folder
//! (`games::settings::mods_path` follows it), the game's own launch starts it and its switch is the
//! `disabledLoaders` entry. The others are *parked*: listed with their switch off, their Mods shown
//! on the Mods page like a companion loader's through a folder service made here, and left out of
//! launches. Switching a parked one on makes it the current one.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock, PoisonError, RwLock},
};

use super::{preview_gallery::PreviewOptions, store};
use crate::{
    characters::directories::{CharacterEntry, LoaderCounts, ModCounts},
    games::{
        definitions::{self, LoaderDefinition, ModState as ModConvention},
        settings,
    },
    prelude::*,
    system::files,
};

/// A Mod of a loader other than the current one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderMod {
    /// The folder's name without a prefix.
    pub folder: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub eff: Option<EffMod>,
}

/// What `mod.ini` of an EFF Mod says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffMod {
    pub id: Option<String>,
    pub format: Option<String>,
    pub keys: Vec<String>,
    pub key_switch: bool,
}

/// Files a loader keeps beside a Mod, by their path below it, as presets record them.
pub type ModState = BTreeMap<String, String>;

/// A Mod another loader took over from an import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdoptedMod {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestoredStates {
    pub restored: usize,
    /// Left alone because the game is running.
    pub skipped: usize,
}

/// Offered to loaders that can start the game themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartGame {
    /// The official launcher's `Games.exe`, which has to be the game's parent.
    pub launch_parent: PathBuf,
}

/// The service behind a loader. A *companion* (a loader that is not primary) implements all of it;
/// a primary one only [`activate`](Self::activate).
pub trait LoaderService: Send + Sync {
    /// Runs before a parked primary loader becomes the current one. EFMR installs itself here.
    fn activate(&self) -> Result<()> {
        Ok(())
    }
    fn installed(&self) -> bool {
        true
    }
    fn is_enabled(&self) -> bool {
        false
    }
    fn set_enabled(&self, _enabled: bool) -> Result<()> {
        Ok(())
    }
    /// Fails for a name this loader cannot hold.
    fn character_mods(&self, _character_name: &str) -> Result<Vec<LoaderMod>> {
        Ok(Vec::new())
    }
    /// The Mod of that name, which may end in `suffix` where another loader has one of the same name.
    fn resolve_character_mod(&self, _character_name: &str, _name: &str, _suffix: &str) -> Result<Option<LoaderMod>> {
        Ok(None)
    }
    fn set_character_mod_enabled(&self, _item: &LoaderMod, _enabled: bool) -> Result<()> {
        Ok(())
    }
    /// Moves the Mod to the recycle bin.
    fn remove_character_mod(&self, _item: &LoaderMod) -> Result<()> {
        Ok(())
    }
    /// Takes an imported Mod into this loader's own folder when it recognises it.
    fn adopt_imported(&self, _character_name: &str, _dir: &Path, _name: &str) -> Result<Option<AdoptedMod>> {
        Ok(None)
    }
    /// The state a preset records beside an enabled Mod; empty when there is none.
    fn read_mod_state(&self, _item: &LoaderMod) -> ModState {
        ModState::new()
    }
    fn restore_mod_states(&self, _states: &[(LoaderMod, ModState)]) -> Result<RestoredStates> {
        Ok(RestoredStates::default())
    }
    /// Gets ready for a launch; does nothing while it is off. True when it started the game itself,
    /// which it may do only when `start_game` is offered.
    fn prepare_launch(&self, _start_game: Option<&StartGame>) -> Result<bool> {
        Ok(false)
    }
    fn cancel_launch(&self) {}
}

type Services = HashMap<(String, String), Arc<dyn LoaderService>>;
static SERVICES: LazyLock<RwLock<Services>> = LazyLock::new(Default::default);

/// Puts the service of a declared loader to work. Register at start-up; a second registration
/// replaces the first.
pub fn register(game_id: &str, loader_id: &str, service: impl LoaderService + 'static) -> Result<()> {
    ensure!(definitions::game_loader(game_id, loader_id).is_some(), "Undeclared Mod loader: {game_id}/{loader_id}");
    let key = (game_id.to_owned(), loader_id.to_owned());
    SERVICES.write().unwrap_or_else(PoisonError::into_inner).insert(key, Arc::new(service));
    Ok(())
}

fn service(game_id: &str, loader_id: &str) -> Option<Arc<dyn LoaderService>> {
    let key = (game_id.to_owned(), loader_id.to_owned());
    SERVICES.read().unwrap_or_else(PoisonError::into_inner).get(&key).cloned()
}

fn mods_root(game_id: &str, loader: &LoaderDefinition) -> PathBuf {
    match loader.data_root {
        Some(name) => paths::data_root().join(name).join("Mods"),
        None => settings::game_paths(game_id).folder_mods.unwrap_or_default(),
    }
}

/// Where a loader keeps its Mods, whether or not it is the current one. Empty when it is not set.
pub fn loader_mods_root(game_id: &str, loader_id: &str) -> PathBuf {
    definitions::game_loader(game_id, loader_id).map(|loader| mods_root(game_id, loader)).unwrap_or_default()
}

/// Whether a loader can hold a folder of this name.
fn is_segment(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|letter| letter < ' ' || r#"<>:"/\|?*"#.contains(letter))
}

/// Names of the folders in a folder, none when it cannot be read. Links and hidden ones are left out.
fn folders_in(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect()
}

/// The Mods of a parked primary loader, by its convention: `<root>/<character>/[DISABLED_]<Mod>`.
struct ParkedLoader {
    game_id: String,
    loader: &'static LoaderDefinition,
}

impl ParkedLoader {
    fn character_dir(&self, character_name: &str) -> Option<PathBuf> {
        let root = mods_root(&self.game_id, self.loader);
        (!root.as_os_str().is_empty() && is_segment(character_name)).then(|| root.join(character_name))
    }

    fn describe(&self, dir: &Path, folder: &str) -> LoaderMod {
        let name = folder.strip_prefix(self.loader.mod_state.prefix());
        LoaderMod {
            folder: name.unwrap_or(folder).to_owned(),
            path: dir.join(folder),
            enabled: name.is_none(),
            eff: None,
        }
    }

    /// Only an explicit choice installs into a parked loader; it never claims imports by itself.
    fn install(&self, character_name: &str, dir: &Path, name: &str) -> Result<AdoptedMod> {
        let target = self.character_dir(character_name).ok_or_else(unavailable)?;
        fs::create_dir_all(&target)?;
        let prefix = self.loader.mod_state.prefix();
        let own = dir.file_name().unwrap_or_default().to_string_lossy();
        let name = if name.is_empty() { &own } else { name };
        let base = match name.get(..prefix.len()) {
            Some(start) if start.eq_ignore_ascii_case(prefix) => &name[prefix.len()..],
            _ => name,
        };
        let taken = |folder: &str| target.join(folder).exists() || target.join(format!("{prefix}{folder}")).exists();
        let folder = std::iter::once(base.to_owned())
            .chain((2..).map(|index| format!("{base} ({index})")))
            .find(|folder| !taken(folder))
            .context("no free name")?;
        let path = target.join(&folder);
        files::move_directory_with_fallback(dir, &path)?;
        Ok(AdoptedMod { name: folder, path })
    }
}

impl LoaderService for ParkedLoader {
    fn character_mods(&self, character_name: &str) -> Result<Vec<LoaderMod>> {
        let Some(dir) = self.character_dir(character_name) else { return Ok(Vec::new()) };
        Ok(folders_in(&dir).iter().map(|folder| self.describe(&dir, folder)).collect())
    }

    fn resolve_character_mod(&self, character_name: &str, name: &str, suffix: &str) -> Result<Option<LoaderMod>> {
        let Some(dir) = self.character_dir(character_name) else { return Ok(None) };
        let prefix = self.loader.mod_state.prefix();
        let plain = name.strip_suffix(suffix).filter(|_| !suffix.is_empty());
        let mut folders = [Some(name), plain].into_iter().flatten().filter(|base| is_segment(base));
        Ok(folders.find_map(|base| {
            let folder = [base.to_owned(), format!("{prefix}{base}")].into_iter().find(|folder| dir.join(folder).is_dir());
            folder.map(|folder| self.describe(&dir, &folder))
        }))
    }

    fn set_character_mod_enabled(&self, item: &LoaderMod, enabled: bool) -> Result<()> {
        let prefix = if enabled { "" } else { self.loader.mod_state.prefix() };
        let target = item.path.with_file_name(format!("{prefix}{}", item.folder));
        if target == item.path {
            return Ok(());
        }
        ensure!(!target.exists(), t!("backend.games.launch.parkedModExists"));
        Ok(fs::rename(&item.path, target)?)
    }

    fn remove_character_mod(&self, item: &LoaderMod) -> Result<()> {
        files::move_path_to_recycle_bin(&item.path, "delete parked loader mod")
    }
}

fn unavailable() -> Error {
    Error::msg(t!("backend.games.launch.loaderUnavailable"))
}

/// A loader beside the current primary one, with the service that runs it.
struct Companion {
    loader: &'static LoaderDefinition,
    service: Arc<dyn LoaderService>,
}

fn companions(game_id: &str) -> Vec<Companion> {
    let current = settings::primary_loader(game_id).map(|loader| loader.id);
    definitions::game_loaders(game_id)
        .iter()
        .filter(|loader| Some(loader.id) != current)
        .filter_map(|loader| {
            let service = if loader.primary {
                Arc::new(ParkedLoader { game_id: game_id.to_owned(), loader })
            } else {
                service(game_id, loader.id)?
            };
            Some(Companion { loader, service })
        })
        .collect()
}

/// The companions that run beside the primary loader; parked ones do not.
fn installed_companions(game_id: &str) -> Vec<Companion> {
    let mut companions = companions(game_id);
    companions.retain(|companion| !companion.loader.primary && companion.service.installed());
    companions
}

/// The declared loaders that are there. Primary ones always are.
fn present(game_id: &str) -> Vec<&'static LoaderDefinition> {
    let there =
        |loader: &&LoaderDefinition| loader.primary || service(game_id, loader.id).is_some_and(|service| service.installed());
    definitions::game_loaders(game_id).iter().filter(there).collect()
}

/// Loaders are peers: each has a switch, and a launch loads those that are on. With a single
/// declared loader there is nothing to choose between, so it has none and is always on.
fn is_switchable(game_id: &str) -> bool {
    definitions::game_loaders(game_id).len() > 1
}

fn switched_off(game_id: &str) -> Vec<String> {
    settings::game(game_id).map(|game| game.get("disabledLoaders")).unwrap_or_default()
}

/// A loader as the interface lists it. One entry means there is nothing to tell apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoaderInfo {
    pub id: String,
    pub label: String,
    /// The current primary loader.
    pub primary: bool,
    pub switchable: bool,
    pub enabled: bool,
}

/// The loaders of a game that are there, in the order the interface lists them.
pub fn describe(game_id: &str) -> Vec<LoaderInfo> {
    let current = settings::primary_loader(game_id).map(|loader| loader.id);
    let switchable = is_switchable(game_id);
    present(game_id)
        .into_iter()
        .map(|loader| {
            let primary = Some(loader.id) == current;
            LoaderInfo {
                id: loader.id.to_owned(),
                label: loader.label.to_owned(),
                primary,
                switchable,
                enabled: if primary {
                    primary_enabled(game_id)
                } else {
                    !loader.primary && service(game_id, loader.id).is_some_and(|service| service.is_enabled())
                },
            }
        })
        .collect()
}

/// Whether a launch loads the current primary loader.
pub fn primary_enabled(game_id: &str) -> bool {
    match settings::primary_loader(game_id) {
        Some(loader) if is_switchable(game_id) => !switched_off(game_id).iter().any(|id| id == loader.id),
        _ => true,
    }
}

/// Switches a loader. A parked primary one that is switched on takes over from the current one.
pub fn set_enabled(game_id: &str, loader_id: &str, enabled: bool) -> Result<()> {
    let loader = definitions::game_loader(game_id, loader_id).filter(|_| is_switchable(game_id)).ok_or_else(unavailable)?;
    let service = service(game_id, loader_id);
    if !loader.primary {
        return service.filter(|service| service.installed()).ok_or_else(unavailable)?.set_enabled(enabled);
    }
    let mut disabled = switched_off(game_id);
    disabled.retain(|id| id != loader_id);
    if settings::primary_loader(game_id).is_some_and(|current| current.id == loader_id) {
        if !enabled {
            disabled.push(loader_id.to_owned());
        }
        settings::update_game(game_id, |game| game.set("disabledLoaders", disabled))?;
    } else if enabled {
        if let Some(service) = service {
            service.activate()?;
        }
        settings::update_game(game_id, |game| {
            game.set("primaryLoader", loader_id);
            game.set("loaderPicked", true);
            game.set("disabledLoaders", disabled);
        })?;
    }
    Ok(())
}

/// The marks of the current primary loader's Mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrimaryFields {
    /// Id and label, `None` while it is the only loader.
    pub loader: Option<(String, String)>,
    /// Its Mods are Unreal packages, which have no scripts.
    pub pak: bool,
}

pub fn primary_fields(game_id: &str) -> PrimaryFields {
    let current = settings::primary_loader(game_id);
    PrimaryFields {
        loader: current
            .filter(|_| present(game_id).len() > 1)
            .map(|loader| (loader.id.to_owned(), loader.label.to_owned())),
        pak: current.is_some_and(|loader| loader.id == "pak"),
    }
}

/// Counts by the declared convention alone: a list of characters never reads the Mods themselves.
fn count_mods(dir: &Path, convention: ModConvention) -> ModCounts {
    let mut counts = ModCounts::default();
    for name in folders_in(dir) {
        let enabled = match convention {
            ModConvention::FolderPrefix { prefix } => !name.starts_with(prefix),
            ModConvention::MarkerFile { file, disabled_suffixes } => {
                let folder = dir.join(&name);
                let enabled = folder.join(file).is_file();
                if !enabled && !is_switched_off(&folder, file, disabled_suffixes) {
                    continue;
                }
                enabled
            }
        };
        counts.mod_count += 1;
        counts.enabled_count += usize::from(enabled);
    }
    counts
}

fn is_switched_off(folder: &Path, file: &str, suffixes: &[&str]) -> bool {
    folder.join(format!("DISABLED_{file}")).is_file()
        || suffixes.iter().any(|suffix| folder.join(format!("{file}{suffix}")).is_file())
}

/// Counts the characters of one list. It looks at each loader's folder once, so make a new one
/// for every list.
#[derive(Clone, Debug, Default)]
pub struct CountPlan(Vec<PlannedLoader>);

#[derive(Clone, Debug)]
struct PlannedLoader {
    loader: &'static LoaderDefinition,
    current: bool,
    root: PathBuf,
    /// The characters this loader has a folder for, in lower case. A sparse library need not open
    /// a missing folder for every character.
    folders: Option<HashSet<String>>,
}

impl CountPlan {
    pub fn new(game_id: &str) -> Self {
        let current = settings::primary_loader(game_id).map(|loader| loader.id);
        let loaders = present(game_id);
        if loaders.len() < 2 {
            return Self::default();
        }
        let plan = |loader: &'static LoaderDefinition| {
            let current = Some(loader.id) == current;
            let root = if current { PathBuf::new() } else { mods_root(game_id, loader) };
            let folders = fs::read_dir(&root).ok().map(|entries| {
                entries.flatten().map(|entry| entry.file_name().to_string_lossy().to_lowercase()).collect()
            });
            PlannedLoader { loader, current, root, folders }
        };
        Self(loaders.into_iter().map(plan).collect())
    }

    /// A character's counts in total and per loader, from the current primary loader's `own`.
    /// The list is empty while the game has a single loader.
    pub fn counts(&self, character_name: &str, own: ModCounts) -> (ModCounts, Vec<LoaderCounts>) {
        let mut total = if self.0.is_empty() { own } else { ModCounts::default() };
        let loaders = self.0.iter().map(|planned| {
            let counts = if planned.current { own } else { planned.count(character_name) };
            total.mod_count += counts.mod_count;
            total.enabled_count += counts.enabled_count;
            LoaderCounts { loader: planned.loader.id.to_owned(), counts }
        });
        let loaders = loaders.collect();
        (total, loaders)
    }
}

impl PlannedLoader {
    fn count(&self, character_name: &str) -> ModCounts {
        let known = self.folders.as_ref().is_none_or(|folders| folders.contains(&character_name.to_lowercase()));
        let plain = Path::new(character_name).file_name().is_some_and(|name| name == character_name);
        if self.root.as_os_str().is_empty() || !known || !plain {
            return ModCounts::default();
        }
        count_mods(&self.root.join(character_name), self.loader.mod_state)
    }
}

/// The entries of a character list with the counts of all loaders, the form lists show and sort by.
pub fn with_counts(mut entries: Vec<CharacterEntry>, game_id: &str) -> Vec<CharacterEntry> {
    let plan = CountPlan::new(game_id);
    for entry in &mut entries {
        (entry.counts, entry.loaders) = plan.counts(&entry.display_name, entry.counts);
    }
    entries
}

/// A Mod of another loader that an action on the Mods page addresses.
#[derive(Clone)]
pub struct Route {
    pub loader_id: String,
    pub loader_label: String,
    pub service: Arc<dyn LoaderService>,
    pub item: LoaderMod,
}

/// What follows a Mod's name where another loader has one of the same name.
fn name_suffix(loader: &LoaderDefinition) -> String {
    format!(" ({})", loader.label)
}

fn primary_has(game_id: &str, character_dir: Option<&Path>, name: &str) -> bool {
    let Some(dir) = character_dir else { return false };
    let prefix = settings::primary_loader(game_id).map_or("", |loader| loader.mod_state.prefix());
    dir.join(name).exists() || dir.join(format!("{prefix}{name}")).exists()
}

/// The other loader's Mod a name means. A Mod of the current loader with that name wins.
/// `primary_character_dir` is the character's folder in the current library.
pub fn route(
    game_id: &str,
    character_name: &str,
    mod_name: &str,
    primary_character_dir: Option<&Path>,
) -> Option<Route> {
    let companions = companions(game_id);
    if companions.is_empty() || primary_has(game_id, primary_character_dir, mod_name) {
        return None;
    }
    companions.into_iter().find_map(|Companion { loader, service }| {
        // An error is a name that loader cannot hold.
        let item = service.resolve_character_mod(character_name, mod_name, &name_suffix(loader)).ok()??;
        Some(Route { loader_id: loader.id.to_owned(), loader_label: loader.label.to_owned(), service, item })
    })
}

/// A Mod of another loader with the name it is listed under. One named like a Mod already listed
/// carries its loader's name as a suffix.
#[derive(Clone, Debug, PartialEq)]
pub struct CompanionMod {
    pub name: String,
    pub loader_id: String,
    pub loader_label: String,
    /// The loader is a parked primary one.
    pub parked: bool,
    pub item: LoaderMod,
}

/// A character's Mods of the other loaders. `taken` are the names already listed.
pub fn companion_mods(
    game_id: &str,
    character_name: &str,
    primary_character_dir: Option<&Path>,
    taken: impl IntoIterator<Item = String>,
) -> Vec<CompanionMod> {
    let mut names: HashSet<String> = taken.into_iter().collect();
    let mut listed = Vec::new();
    for Companion { loader, service } in companions(game_id) {
        // An error is a name that loader cannot hold.
        for item in service.character_mods(character_name).unwrap_or_default() {
            let twin = names.contains(&item.folder) || primary_has(game_id, primary_character_dir, &item.folder);
            let name = if twin { format!("{}{}", item.folder, name_suffix(loader)) } else { item.folder.clone() };
            names.insert(name.clone());
            listed.push(CompanionMod {
                name,
                loader_id: loader.id.to_owned(),
                loader_label: loader.label.to_owned(),
                parked: loader.primary,
                item,
            });
        }
    }
    listed
}

/// A companion may check the files beside a Mod, so the choice of a picture is kept outside it.
pub fn preview_options(loader_id: &str, mod_dir: &Path) -> PreviewOptions {
    let key = store::digest(paths::comparable(mod_dir).as_bytes());
    let folder = paths::profile_dir().join("mod-previews").join(loader_id);
    PreviewOptions { state_file: Some(folder.join(format!("{key}.json"))) }
}

/// An import that went to another loader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdoptedImport {
    pub loader_id: String,
    pub loader_label: String,
    pub name: String,
    pub path: PathBuf,
}

/// Gives an imported Mod to the first companion that recognises it, or to the loader the user
/// picked, which must take it. `None` when the current loader keeps it.
pub fn adopt_imported(
    game_id: &str,
    character_name: &str,
    dir: &Path,
    name: &str,
    loader_id: Option<&str>,
) -> Result<Option<AdoptedImport>> {
    let adopted = |loader: &LoaderDefinition, item: AdoptedMod| AdoptedImport {
        loader_id: loader.id.to_owned(),
        loader_label: loader.label.to_owned(),
        name: item.name,
        path: item.path,
    };
    let Some(loader_id) = loader_id.filter(|id| !id.is_empty()) else {
        for Companion { loader, service } in companions(game_id) {
            if let Some(item) = service.adopt_imported(character_name, dir, name)? {
                return Ok(Some(adopted(loader, item)));
            }
        }
        return Ok(None);
    };
    if settings::primary_loader(game_id).is_some_and(|current| current.id == loader_id) {
        return Ok(None);
    }
    let Companion { loader, service } =
        companions(game_id).into_iter().find(|companion| companion.loader.id == loader_id).ok_or_else(unavailable)?;
    if loader.primary {
        let parked = ParkedLoader { game_id: game_id.to_owned(), loader };
        return Ok(Some(adopted(loader, parked.install(character_name, dir, name)?)));
    }
    ensure!(service.installed(), unavailable());
    let item = service
        .adopt_imported(character_name, dir, name)?
        .ok_or_else(|| Error::msg(t!("backend.imports.batch.loaderRejected", loader = loader.label)))?;
    Ok(Some(adopted(loader, item)))
}

/// Gets every other loader that is on ready for a launch; when one fails none of them waits for
/// the game. `start_game` is offered until a loader started the game itself, and the answer says
/// whether one did.
pub fn prepare_launch(game_id: &str, start_game: Option<&StartGame>) -> Result<bool> {
    let mut prepared: Vec<Arc<dyn LoaderService>> = Vec::new();
    let mut started = false;
    for Companion { service, .. } in companions(game_id) {
        match service.prepare_launch(start_game.filter(|_| !started)) {
            Ok(result) => started |= result,
            Err(error) => {
                prepared.iter().for_each(|service| service.cancel_launch());
                return Err(error);
            }
        }
        prepared.push(service);
    }
    Ok(started)
}

pub fn cancel_launch(game_id: &str) {
    companions(game_id).iter().for_each(|companion| companion.service.cancel_launch());
}

/// What a preset records of one loader beside the primary one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetLoader {
    pub label: String,
    pub mods: Vec<PresetLoaderMod>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetLoaderMod {
    pub character_name: String,
    pub mod_name: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub state: ModState,
}

/// The characters of a companion's library. A folder at its top that is itself a Mod is none.
fn preset_characters(game_id: &str, loader: &LoaderDefinition) -> Vec<String> {
    let root = mods_root(game_id, loader);
    let is_mod = |folder: &Path| match loader.mod_state {
        ModConvention::FolderPrefix { .. } => false,
        ModConvention::MarkerFile { file, disabled_suffixes } => {
            folder.join(file).is_file() || is_switched_off(folder, file, disabled_suffixes)
        }
    };
    let mut characters = folders_in(&root);
    characters.retain(|name| is_segment(name) && !is_mod(&root.join(name)));
    characters
}

/// The enabled Mods and their state of every installed companion, by loader id.
pub fn snapshot_preset_loaders(game_id: &str) -> BTreeMap<String, PresetLoader> {
    let record = |Companion { loader, service }: Companion| {
        let mut mods = Vec::new();
        for character_name in preset_characters(game_id, loader) {
            for item in service.character_mods(&character_name).unwrap_or_default() {
                if item.enabled {
                    let state = service.read_mod_state(&item);
                    mods.push(PresetLoaderMod { character_name: character_name.clone(), mod_name: item.folder, state });
                }
            }
        }
        (loader.id.to_owned(), PresetLoader { label: loader.label.to_owned(), mods })
    };
    installed_companions(game_id).into_iter().map(record).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetLoaderResults {
    pub enabled: usize,
    pub disabled: usize,
    pub missing: usize,
    pub errors: Vec<String>,
    pub states_restored: usize,
    pub states_skipped: usize,
    /// Labels of the loaders whose state could not be restored now.
    pub skipped_loaders: Vec<String>,
    /// Label and count of the loaders that had Mods switched off.
    pub disabled_by_loader: Vec<(String, usize)>,
}

/// Puts each recorded companion's Mods back as recorded. Mods of a character for which `skip`
/// holds are switched off. `None` leaves every loader as it is; with `disable_all` every Mod of
/// every companion goes off and the state beside it stays.
pub fn apply_preset_loaders(
    game_id: &str,
    recorded: Option<&BTreeMap<String, PresetLoader>>,
    skip: &dyn Fn(&str) -> bool,
    disable_all: bool,
) -> Result<PresetLoaderResults> {
    let mut results = PresetLoaderResults::default();
    for Companion { loader, service } in installed_companions(game_id) {
        let mods = match recorded.and_then(|recorded| recorded.get(loader.id)) {
            _ if disable_all => &[][..],
            Some(entry) => &entry.mods,
            None => continue,
        };
        let mut wanted: HashMap<(String, String), &PresetLoaderMod> = mods
            .iter()
            .filter(|item| !skip(&item.character_name))
            .map(|item| ((item.character_name.clone(), item.mod_name.clone()), item))
            .collect();
        let disabled_before = results.disabled;
        let mut states = Vec::new();
        for character_name in preset_characters(game_id, loader) {
            for item in service.character_mods(&character_name).unwrap_or_default() {
                let want = wanted.remove(&(character_name.clone(), item.folder.clone()));
                if want.is_some() != item.enabled {
                    match service.set_character_mod_enabled(&item, want.is_some()) {
                        Ok(()) if want.is_some() => results.enabled += 1,
                        Ok(()) => results.disabled += 1,
                        Err(error) => {
                            results.errors.push(format!("{} {character_name}/{}: {error}", loader.label, item.folder));
                        }
                    }
                }
                if let Some(want) = want.filter(|want| !want.state.is_empty()) {
                    states.push((item, want.state.clone()));
                }
            }
        }
        results.missing += wanted.len();
        if results.disabled > disabled_before {
            results.disabled_by_loader.push((loader.label.to_owned(), results.disabled - disabled_before));
        }
        if !states.is_empty() {
            let restored = service.restore_mod_states(&states)?;
            results.states_restored += restored.restored;
            results.states_skipped += restored.skipped;
            if restored.skipped > 0 {
                results.skipped_loaders.push(loader.label.to_owned());
            }
        }
    }
    Ok(results)
}
