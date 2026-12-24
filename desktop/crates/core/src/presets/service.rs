//! Saved sets of enabled Mods.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Mutex, MutexGuard, PoisonError},
};

use crate::{
    characters::{directories, hidden},
    desktop::notifications::{ALL_CHARACTERS, ChangeReason, ModsChanged, notify_mods_changed},
    games::{
        arknights::service as arknights,
        definitions::{self, ARKNIGHTS, DISABLED_PREFIX, ENDFIELD, LoaderDefinition},
        settings,
    },
    mods::{
        conflicts::clear_conflict_cache,
        loaders::{self, PresetLoader},
    },
    persist::{
        service::{self as persist, PrepareOptions},
        tracking::is_persist_bridge_enabled,
    },
    prelude::*,
    support::json_store,
    system::files,
};

/// The preset that switches every Mod off. It is not saved.
pub const NO_MOD_PRESET_ID: &str = "__builtin_no_mod__";
pub const NO_MOD_PRESET_NAME: &str = "无mod";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetMod {
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
    /// Fields of older versions, kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The primary loader whose Mods these are, in games with several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_loader: Option<String>,
    pub mods: Vec<PresetMod>,
    /// The Mods of the loaders beside the primary one, by loader id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaders: Option<BTreeMap<String, PresetLoader>>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_built_in: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The presets of one game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresetScope {
    pub presets: Vec<Preset>,
    pub active_preset_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetResults {
    pub enabled: usize,
    pub disabled: usize,
    /// Mods the preset names that are not installed any more.
    pub missing: usize,
    pub errors: Vec<String>,
    /// Mods whose own state could not be restored now, and the loaders they belong to.
    pub states_skipped: usize,
    pub states_skipped_loaders: Vec<String>,
    /// Label and number of Mods switched off, once a loader beside the primary one had some.
    pub disabled_by_loader: Vec<(String, usize)>,
}

/// Presets were added, changed, removed or used.
pub static PRESETS_CHANGED: Topic<()> = Topic::new();

/// The primary loader new presets belong to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetPrimary {
    pub id: String,
    pub label: String,
    pub game_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetList {
    /// Only for games with several primary loaders.
    pub primary: Option<PresetPrimary>,
    /// The built-in preset first.
    pub presets: Vec<Preset>,
    pub active_preset_id: Option<String>,
}

/// Uses or overwrites a preset. `bind` assigns a preset from before loaders were recorded, after
/// the user agreed to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetRequest {
    pub preset_id: String,
    pub bind: Option<PresetBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetBinding {
    pub game_id: String,
    pub primary_loader: String,
}

/// Changes to a preset. A missing field stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub mods: Option<Vec<PresetMod>>,
}

fn file() -> PathBuf {
    paths::profile_dir().join("presets.json")
}

/// The presets of every game as they are saved. One game's change leaves the others' text alone.
fn read_file() -> Map<String, Value> {
    let file = file();
    if !file.exists() {
        return Map::new();
    }
    match json_store::read::<Value>(&file) {
        Ok(Value::Object(mut fields)) => match fields.shift_remove("presetsByGame") {
            Some(Value::Object(games)) => games,
            // Before other games were known the file held those of Endfield alone.
            _ => Map::from_iter([(ENDFIELD.to_owned(), Value::Object(fields))]),
        },
        Ok(list) => Map::from_iter([(ENDFIELD.to_owned(), list)]),
        Err(error) => {
            warn!("presets: {error:#}");
            // The next save would write over what may still be repaired by hand.
            let _ = std::fs::copy(&file, file.with_file_name("presets.damaged.json"));
            Map::new()
        }
    }
}

/// Characters by the names presets use. Looking one up may search the library.
#[derive(Default)]
struct Names(HashMap<String, String>);

impl Names {
    fn canonical(&mut self, name: &str, game_id: &str) -> String {
        if let Some(known) = self.0.get(name) {
            return known.clone();
        }
        let canonical = directories::canonical_character_key(name, game_id);
        self.0.insert(name.to_owned(), canonical.clone());
        canonical
    }
}

fn take_text(fields: &mut Map<String, Value>, name: &str) -> Option<String> {
    match fields.shift_remove(name) {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// Reads a Mod of any version of the file. Nothing without its two names.
fn normalize_mod(value: Value, game_id: &str, names: &mut Names) -> Option<PresetMod> {
    let Value::Object(mut fields) = value else { return None };
    let mut name = |new: &str, old: &str| {
        let text = take_text(&mut fields, new).filter(|text| !text.is_empty());
        text.or_else(|| fields.get(old).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned))
    };
    let (character_name, mod_name) = (name("characterName", "character")?, name("modName", "mod")?);
    Some(PresetMod {
        character_name: names.canonical(&character_name, game_id),
        mod_name,
        enabled: fields.shift_remove("enabled") != Some(Value::Bool(false)),
        other: fields,
    })
}

fn normalize_preset(value: Value, game_id: &str, names: &mut Names) -> Option<Preset> {
    let Value::Object(mut fields) = value else { return None };
    let mods = match fields.shift_remove("mods") {
        Some(Value::Array(mods)) => mods.into_iter().filter_map(|item| normalize_mod(item, game_id, names)).collect(),
        _ => Vec::new(),
    };
    let loaders = match fields.get("loaders").map(BTreeMap::<String, PresetLoader>::deserialize) {
        Some(Ok(loaders)) => {
            fields.shift_remove("loaders");
            Some(loaders)
        }
        // Of a shape only a later version knows; it stays among the other fields.
        Some(Err(_)) | None => None,
    };
    Some(Preset {
        id: take_text(&mut fields, "id").unwrap_or_default(),
        name: take_text(&mut fields, "name").unwrap_or_default(),
        description: take_text(&mut fields, "description").unwrap_or_default(),
        primary_loader: take_text(&mut fields, "primaryLoader"),
        mods,
        loaders,
        created_at: take_text(&mut fields, "createdAt"),
        updated_at: take_text(&mut fields, "updatedAt"),
        is_built_in: fields.shift_remove("isBuiltIn") == Some(Value::Bool(true)),
        other: fields,
    })
}

/// Reads one game's presets from any version of the file, for settings that are imported.
pub fn normalize_preset_scope(data: &Value, game_id: &str) -> PresetScope {
    let mut names = Names::default();
    let list = data.as_array().or_else(|| data["presets"].as_array());
    let presets = list.into_iter().flatten().filter_map(|preset| normalize_preset(preset.clone(), game_id, &mut names));
    PresetScope {
        presets: presets.collect(),
        active_preset_id: data["activePresetId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
    }
}

/// Presets once lay beside the Mod library.
fn legacy_scope(game_id: &str) -> Option<PresetScope> {
    let folder = config::read(|config| {
        let own = config.game(game_id).map(|game| game.text("modFolderPath")).filter(|path| !path.is_empty());
        own.or_else(|| (game_id == ENDFIELD).then(|| config.text("modsPath"))).filter(|path| !path.is_empty())
    })?;
    let old = Path::new(&folder).parent()?.join("presets.json");
    if paths::same(&old, file()) || !old.exists() {
        return None;
    }
    let scope = normalize_preset_scope(&json_store::read(&old).ok()?, game_id);
    (!scope.presets.is_empty() || scope.active_preset_id.is_some()).then_some(scope)
}

/// Changes of the file happen one after another.
static CHANGES: Mutex<()> = Mutex::new(());

fn read_scope(game_id: &str) -> PresetScope {
    let saved = read_file().get(game_id).map(|data| normalize_preset_scope(data, game_id)).unwrap_or_default();
    if saved.presets.is_empty()
        && saved.active_preset_id.is_none()
        && let Some(legacy) = legacy_scope(game_id)
    {
        if let Err(error) = write_scope(&legacy, game_id) {
            warn!("presets: {error:#}");
        }
        return legacy;
    }
    saved
}

fn write_scope(scope: &PresetScope, game_id: &str) -> Result<()> {
    let mut games = read_file();
    games.insert(game_id.to_owned(), serde_json::to_value(scope)?);
    json_store::write_pretty(&file(), &json!({ "presetsByGame": games }))
}

fn locked() -> MutexGuard<'static, ()> {
    CHANGES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn load_presets(game_id: &str) -> PresetScope {
    let _changes = locked();
    read_scope(game_id)
}

pub fn save_presets(scope: &PresetScope, game_id: &str) -> Result<()> {
    {
        let _changes = locked();
        write_scope(scope, game_id)?;
    }
    PRESETS_CHANGED.emit(());
    Ok(())
}

/// Changes the presets of a game as they are now. Nothing is saved when `change` fails.
fn update<R>(game_id: &str, change: impl FnOnce(&mut PresetScope) -> Result<R>) -> Result<R> {
    let result = {
        let _changes = locked();
        let mut scope = read_scope(game_id);
        let result = change(&mut scope)?;
        write_scope(&scope, game_id)?;
        result
    };
    PRESETS_CHANGED.emit(());
    Ok(result)
}

fn missing() -> Error {
    Error::msg(t!("backend.overlay.window.presetMissing"))
}

fn find_mut<'a>(scope: &'a mut PresetScope, id: &str) -> Result<&'a mut Preset> {
    scope.presets.iter_mut().find(|preset| preset.id == id).ok_or_else(missing)
}

fn no_mod_preset() -> Preset {
    Preset {
        id: NO_MOD_PRESET_ID.to_owned(),
        name: NO_MOD_PRESET_NAME.to_owned(),
        description: t!("backend.presets.service.disableAllDescription"),
        is_built_in: true,
        ..Default::default()
    }
}

pub fn with_builtin_presets(presets: Vec<Preset>) -> Vec<Preset> {
    let is_own = |preset: &Preset| preset.id != NO_MOD_PRESET_ID && preset.name != NO_MOD_PRESET_NAME;
    std::iter::once(no_mod_preset()).chain(presets.into_iter().filter(is_own)).collect()
}

fn find_preset(scope: &PresetScope, id: &str) -> Option<Preset> {
    if id == NO_MOD_PRESET_ID {
        return Some(no_mod_preset());
    }
    scope.presets.iter().find(|preset| preset.id == id).cloned()
}

/// The in-game window knows presets by name.
pub fn find_preset_by_name(scope: &PresetScope, name: &str) -> Option<Preset> {
    if name == NO_MOD_PRESET_NAME {
        return Some(no_mod_preset());
    }
    scope.presets.iter().find(|preset| preset.name == name).cloned()
}

/// The primary loader presets are bound to. Two primary loaders of a game may hold a Mod of the
/// same character and name; a game with a single one needs no binding.
fn primary_for(game_id: &str) -> Option<&'static LoaderDefinition> {
    settings::primary_loader(game_id).filter(|_| definitions::primary_loaders(game_id).count() > 1)
}

/// Why a preset cannot be used now: it belongs to another loader, or to nobody knows which.
fn check_loader(preset: &Preset, game_id: &str) -> Result<()> {
    let Some(current) = primary_for(game_id).filter(|_| preset.id != NO_MOD_PRESET_ID) else { return Ok(()) };
    if preset.primary_loader.as_deref() == Some(current.id) {
        return Ok(());
    }
    let owner = definitions::primary_loaders(game_id).find(|loader| preset.primary_loader.as_deref() == Some(loader.id));
    bail!(match owner {
        Some(owner) => t!("mods.presets.wrongLoader", owner = owner.label, current = current.label),
        None => t!("mods.presets.unbound"),
    })
}

fn changed_loader() -> Error {
    Error::msg(t!("mods.presets.changedLoader"))
}

/// The preset of a request, bound to the current loader when it asks for that. Only a preset
/// without a loader can be bound, and only to the one the user saw when asked.
fn preset_for(scope: &PresetScope, request: &PresetRequest, game_id: &str) -> Result<Preset> {
    let mut preset = find_preset(scope, &request.preset_id).ok_or_else(missing)?;
    if let Some(bind) = &request.bind {
        let is_current = primary_for(game_id).is_some_and(|loader| loader.id == bind.primary_loader);
        let is_free = preset.id != NO_MOD_PRESET_ID && preset.primary_loader.is_none();
        ensure!(is_free && is_current && bind.game_id == game_id, changed_loader());
        preset.primary_loader = Some(bind.primary_loader.clone());
    }
    check_loader(&preset, game_id)?;
    Ok(preset)
}

/// The enabled Mods of the current loader.
fn enabled_mods(game_id: &str) -> Result<Vec<PresetMod>> {
    let preset_mod =
        |character_name: String, mod_name: String| PresetMod { character_name, mod_name, enabled: true, ..Default::default() };
    if game_id == ARKNIGHTS {
        let entries = arknights::enabled_entries()?;
        let names = entries.iter().filter_map(|entry| entry.name.split_once('/'));
        return Ok(names.map(|(character, name)| preset_mod(character.to_owned(), name.to_owned())).collect());
    }
    let Some(library) = settings::mods_path(game_id).filter(|folder| folder.exists()) else { return Ok(Vec::new()) };
    let mut mods = Vec::new();
    for entry in directories::list_character_directories(&library, game_id) {
        for folder in directories::mod_folders(&entry.root, game_id).into_iter().filter(|folder| folder.enabled) {
            mods.push(preset_mod(entry.display_name.clone(), folder.mod_name));
        }
    }
    Ok(mods)
}

/// The enabled Mods of the loaders that run beside the primary one.
fn enabled_loaders(game_id: &str) -> Option<BTreeMap<String, PresetLoader>> {
    Some(loaders::snapshot_preset_loaders(game_id)).filter(|loaders| !loaders.is_empty())
}

fn existing_library(game_id: &str) -> Result<PathBuf> {
    settings::mods_path(game_id)
        .filter(|folder| folder.exists())
        .ok_or_else(|| Error::msg(t!("backend.presets.service.modsDirectoryMissing")))
}

/// Switches the Mods of a game to those of a preset.
pub fn apply_preset(preset: &Preset, game_id: &str) -> Result<PresetResults> {
    // Before anything is saved, renamed or restored.
    check_loader(preset, game_id)?;
    let hidden: HashSet<String> = hidden::hidden_characters(game_id).into_iter().collect();
    let is_hidden = |name: &str| hidden.contains(name) || hidden::is_character_hidden(name, game_id);
    let wanted: Vec<&PresetMod> =
        preset.mods.iter().filter(|item| item.enabled && !is_hidden(&item.character_name)).collect();
    if game_id == ARKNIGHTS {
        return apply_arknights(&wanted);
    }
    let owner = primary_for(game_id).map(|loader| loader.id);
    let check_owner = || match owner {
        Some(owner) if primary_for(game_id).is_none_or(|loader| loader.id != owner) => Err(changed_loader()),
        _ => Ok(()),
    };
    let library = existing_library(game_id)?;
    let record = is_persist_bridge_enabled(game_id);
    if record {
        persist::prepare(game_id, PrepareOptions { publish: false, ..Default::default() })?;
    }
    check_owner()?;
    let mut results = PresetResults::default();
    let enabled: HashSet<(&str, &str)> =
        wanted.iter().map(|item| (item.character_name.as_str(), item.mod_name.as_str())).collect();
    for entry in directories::list_character_directories(&library, game_id) {
        for folder in directories::mod_folders(&entry.root, game_id) {
            let enable = enabled.contains(&(entry.display_name.as_str(), folder.mod_name.as_str()));
            if enable == folder.enabled {
                continue;
            }
            check_owner()?;
            let name = if enable { folder.mod_name.clone() } else { format!("{DISABLED_PREFIX}{}", folder.mod_name) };
            match files::rename_mod_directory_with_retry(&folder.path, &entry.root.join(name)) {
                Ok(()) if enable => results.enabled += 1,
                Ok(()) => results.disabled += 1,
                Err(error) => results.errors.push(format!("{}/{}: {error}", entry.display_name, folder.mod_name)),
            }
        }
    }
    check_owner()?;
    if record {
        persist::prepare(game_id, PrepareOptions::default())?;
    }
    check_owner()?;
    clear_conflict_cache(None, game_id);
    // Of the loaders beside the primary one only those the preset recorded. The built-in preset
    // switches off the Mods of all of them. A parked loader is never loaded and stays as it is.
    let disable_all = preset.id == NO_MOD_PRESET_ID;
    let beside = loaders::apply_preset_loaders(game_id, preset.loaders.as_ref(), &is_hidden, disable_all)?;
    check_owner()?;
    if !beside.disabled_by_loader.is_empty() {
        let own = loaders::primary_fields(game_id).loader.filter(|_| results.disabled > 0);
        results.disabled_by_loader =
            own.map(|(_, label)| (label, results.disabled)).into_iter().chain(beside.disabled_by_loader).collect();
    }
    results.enabled += beside.enabled;
    results.disabled += beside.disabled;
    results.missing += beside.missing;
    results.errors.extend(beside.errors);
    results.states_skipped = beside.states_skipped;
    results.states_skipped_loaders = beside.skipped_loaders;
    let mut folders: HashMap<&str, Option<PathBuf>> = HashMap::new();
    for item in preset.mods.iter().filter(|item| item.enabled) {
        let folder = folders
            .entry(&item.character_name)
            .or_insert_with(|| directories::resolve_character_path(&item.character_name, game_id));
        let names = [item.mod_name.clone(), format!("{DISABLED_PREFIX}{}", item.mod_name)];
        let is_there = folder.as_ref().is_some_and(|folder| names.iter().any(|name| folder.join(name).exists()));
        results.missing += usize::from(!is_there);
    }
    Ok(results)
}

/// The Arknights service checks the final selection as a whole, also when nothing is renamed, and
/// puts everything back when it cannot be deployed.
fn apply_arknights(wanted: &[&PresetMod]) -> Result<PresetResults> {
    let library = existing_library(ARKNIGHTS)?;
    arknights::ready()?;
    let mut wanted: HashSet<(String, String)> =
        wanted.iter().map(|item| (item.character_name.clone(), item.mod_name.clone())).collect();
    let mut results = PresetResults::default();
    let mut requests = Vec::new();
    for entry in directories::list_character_directories(&library, ARKNIGHTS) {
        for folder in directories::mod_folders(&entry.root, ARKNIGHTS) {
            let enable = wanted.remove(&(entry.display_name.clone(), folder.mod_name.clone()));
            if enable == folder.enabled {
                continue;
            }
            *(if enable { &mut results.enabled } else { &mut results.disabled }) += 1;
            requests.push(arknights::ToggleRequest {
                character_name: entry.display_name.clone(),
                mod_name: folder.mod_name,
                enable,
                auto_reload: false,
            });
        }
    }
    results.missing = wanted.len();
    arknights::apply_preset_toggles(requests)?;
    clear_conflict_cache(None, ARKNIGHTS);
    Ok(results)
}

pub fn notify_preset_applied(game_id: &str) {
    notify_mods_changed(ModsChanged {
        reason: ChangeReason::PresetApplied,
        full_refresh: true,
        // An Arknights preset was deployed as it was applied.
        resources_unchanged: game_id == ARKNIGHTS,
        ..ModsChanged::of(game_id, ALL_CHARACTERS)
    });
    PRESETS_CHANGED.emit(());
}

pub fn preset_list() -> Result<PresetList> {
    let game_id = settings::active_game_id();
    let scope = load_presets(&game_id);
    let active = scope.active_preset_id.as_deref().and_then(|id| find_preset(&scope, id));
    Ok(PresetList {
        primary: primary_for(&game_id).map(|loader| PresetPrimary {
            id: loader.id.to_owned(),
            label: loader.label.to_owned(),
            game_id: game_id.clone(),
        }),
        active_preset_id: active.filter(|preset| check_loader(preset, &game_id).is_ok()).map(|preset| preset.id),
        presets: with_builtin_presets(scope.presets),
    })
}

/// The trimmed name when a preset may have it. `own` is the preset that is renamed.
fn check_name(scope: &PresetScope, name: &str, own: Option<&str>) -> Result<String> {
    let name = name.trim();
    ensure!(!name.is_empty(), t!("backend.presets.service.presetNameEmpty"));
    ensure!(name != NO_MOD_PRESET_NAME, t!("backend.presets.service.reservedPresetName"));
    let is_taken = scope.presets.iter().any(|preset| preset.name == name && Some(preset.id.as_str()) != own);
    ensure!(!is_taken, t!("backend.presets.service.presetNameExists"));
    Ok(name.to_owned())
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn canonical_mods(mut mods: Vec<PresetMod>, game_id: &str) -> Vec<PresetMod> {
    let mut names = Names::default();
    mods.retain(|item| !item.character_name.is_empty() && !item.mod_name.is_empty());
    for item in &mut mods {
        item.character_name = names.canonical(&item.character_name, game_id);
    }
    mods
}

/// What [`preset_create`] would save now, without a name and not saved.
pub fn preset_current() -> Result<Preset> {
    let game_id = settings::active_game_id();
    Ok(Preset {
        primary_loader: primary_for(&game_id).map(|loader| loader.id.to_owned()),
        mods: enabled_mods(&game_id)?,
        loaders: enabled_loaders(&game_id),
        ..Default::default()
    })
}

/// Saves the Mods that are enabled now, or `mods` when given.
pub fn preset_create(name: &str, description: &str, mods: Option<Vec<PresetMod>>) -> Result<Preset> {
    let game_id = settings::active_game_id();
    check_name(&load_presets(&game_id), name, None)?;
    let contents = match mods {
        Some(mods) => Preset {
            primary_loader: primary_for(&game_id).map(|loader| loader.id.to_owned()),
            mods: canonical_mods(mods, &game_id),
            ..Default::default()
        },
        None => preset_current()?,
    };
    let time = now();
    let mut preset = Preset {
        id: uuid::Uuid::new_v4().to_string(),
        description: description.to_owned(),
        created_at: Some(time.clone()),
        updated_at: Some(time),
        ..contents
    };
    update(&game_id, |scope| {
        preset.name = check_name(scope, name, None)?;
        scope.presets.push(preset.clone());
        Ok(())
    })?;
    Ok(preset)
}

pub fn preset_delete(preset_id: &str) -> Result<()> {
    ensure!(preset_id != NO_MOD_PRESET_ID, t!("backend.presets.service.builtInPresetCannotDelete"));
    update(&settings::active_game_id(), |scope| {
        find_mut(scope, preset_id)?;
        scope.presets.retain(|preset| preset.id != preset_id);
        if scope.active_preset_id.as_deref() == Some(preset_id) {
            scope.active_preset_id = None;
        }
        Ok(())
    })
}

pub fn preset_update(preset_id: &str, change: PresetUpdate) -> Result<Preset> {
    ensure!(preset_id != NO_MOD_PRESET_ID, t!("backend.presets.service.builtInPresetReadOnly"));
    let game_id = settings::active_game_id();
    let PresetUpdate { name, description, mods } = change;
    let mods = mods.map(|mods| canonical_mods(mods, &game_id));
    update(&game_id, |scope| {
        if mods.is_some() {
            check_loader(find_mut(scope, preset_id)?, &game_id)?;
        }
        let name = name.map(|name| check_name(scope, &name, Some(preset_id))).transpose()?;
        let preset = find_mut(scope, preset_id)?;
        if let Some(name) = name {
            preset.name = name;
        }
        if let Some(description) = description {
            preset.description = description;
        }
        if let Some(mods) = mods {
            preset.mods = mods;
        }
        preset.updated_at = Some(now());
        Ok(preset.clone())
    })
}

pub fn preset_activate(request: &PresetRequest) -> Result<PresetResults> {
    let game_id = settings::active_game_id();
    let preset = preset_for(&load_presets(&game_id), request, &game_id)?;
    let results = apply_preset(&preset, &game_id)?;
    update(&game_id, |scope| {
        if let Ok(saved) = find_mut(scope, &preset.id) {
            saved.primary_loader = preset.primary_loader.clone();
        }
        scope.active_preset_id = Some(preset.id.clone());
        Ok(())
    })?;
    info!(
        "[Preset] Activated \"{}\": enabled={}, disabled={}, missing={}",
        preset.name, results.enabled, results.disabled, results.missing
    );
    notify_preset_applied(&game_id);
    Ok(results)
}

pub fn preset_deactivate() -> Result<()> {
    update(&settings::active_game_id(), |scope| {
        scope.active_preset_id = None;
        Ok(())
    })
}

/// Replaces the Mods of a preset with those enabled now.
pub fn preset_snapshot(request: &PresetRequest) -> Result<Preset> {
    let game_id = settings::active_game_id();
    let preset = preset_for(&load_presets(&game_id), request, &game_id)?;
    ensure!(preset.id != NO_MOD_PRESET_ID, t!("backend.presets.service.builtInSnapshotReadOnly"));
    ensure!(
        settings::mods_path(&game_id).is_some_and(|folder| folder.exists()),
        t!("backend.presets.service.modsDirectoryNotConfigured")
    );
    let contents = preset_current()?;
    update(&game_id, |scope| {
        let saved = find_mut(scope, &preset.id)?;
        saved.primary_loader = preset.primary_loader.clone();
        saved.mods = contents.mods;
        saved.loaders = contents.loaders;
        saved.updated_at = Some(now());
        Ok(saved.clone())
    })
}

/// Puts the saved presets of the current game into this order. Presets it does not name follow.
pub fn preset_reorder(preset_ids: &[String]) -> Result<()> {
    update(&settings::active_game_id(), |scope| {
        let place = |preset: &Preset| preset_ids.iter().position(|id| *id == preset.id).unwrap_or(usize::MAX);
        scope.presets.sort_by_key(place);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;
    use std::fs;

    struct Fixture {
        folder: tempfile::TempDir,
        _exclusive: MutexGuard<'static, ()>,
    }

    /// Endfield with a Mod `skin` of the character `测试角色` in both primary loaders: enabled in
    /// EFMR, which is current, and disabled in EFMI.
    fn fixture() -> Fixture {
        let exclusive = testing::exclusive();
        let folder = tempfile::tempdir().unwrap();
        let _ = fs::remove_file(file());
        let _ = fs::remove_dir_all(paths::data_root().join("EFF"));
        let _ = fs::remove_dir_all(paths::data_root().join("EFMR").join("Mods"));
        let f = Fixture { folder, _exclusive: exclusive };
        config::update(|config| {
            config.set("activeGameId", ENDFIELD);
            config.set("persistBridgeByGame", json!({}));
            config.set("games", json!([{ "id": ENDFIELD, "name": "Endfield", "modFolderPath": f.dir("efmi").parent(), "primaryLoader": "efmr" }]));
            Ok(())
        })
        .unwrap();
        fs::create_dir_all(f.dir("efmr").join("skin")).unwrap();
        fs::create_dir_all(f.dir("efmi").join("DISABLED_skin")).unwrap();
        f
    }

    impl Fixture {
        fn dir(&self, loader: &str) -> PathBuf {
            let root = if loader == "efmr" { paths::data_root().join("EFMR/Mods") } else { self.folder.path().join(loader) };
            root.join("测试角色")
        }
        fn mods(&self, loader: &str) -> Vec<String> {
            fs::read_dir(self.dir(loader)).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
        }
        fn use_loader(&self, loader: &str) {
            config::update(|config| {
                config.update_game(ENDFIELD, |game| game.set("primaryLoader", loader));
                Ok(())
            })
            .unwrap();
        }
    }

    fn request(id: &str) -> PresetRequest {
        PresetRequest { preset_id: id.to_owned(), bind: None }
    }

    #[test]
    fn a_preset_never_touches_the_mods_of_another_primary_loader() {
        let f = fixture();
        let preset = preset_create(" A ", "", None).unwrap();
        assert_eq!((preset.name.as_str(), preset.primary_loader.as_deref(), preset.mods.len()), ("A", Some("efmr"), 1));
        assert!(preset_create("A", "", None).is_err() && preset_create("无mod", "", None).is_err());
        preset_activate(&request(&preset.id)).unwrap();
        let before = fs::read_to_string(file()).unwrap();

        f.use_loader("efmi");
        assert_eq!(preset_list().unwrap().active_preset_id, None);
        let foreign = preset_activate(&request(&preset.id)).unwrap_err().to_string();
        assert!(foreign.contains("EFMR") && foreign.contains("EFMI"), "{foreign}");
        assert!(preset_snapshot(&request(&preset.id)).is_err());
        assert!(preset_update(&preset.id, PresetUpdate { mods: Some(Vec::new()), ..Default::default() }).is_err());
        assert!(apply_preset(&find_preset_by_name(&load_presets(ENDFIELD), "A").unwrap(), ENDFIELD).is_err());
        assert_eq!((f.mods("efmi"), f.mods("efmr")), (vec!["DISABLED_skin".to_owned()], vec!["skin".to_owned()]));
        assert_eq!(fs::read_to_string(file()).unwrap(), before);
        preset_update(&preset.id, PresetUpdate { name: Some("renamed".into()), ..Default::default() }).unwrap();

        f.use_loader("efmr");
        assert_eq!(preset_list().unwrap().active_preset_id, Some(preset.id));
        let results = preset_activate(&request(NO_MOD_PRESET_ID)).unwrap();
        assert_eq!((results.disabled, f.mods("efmr")), (1, vec!["DISABLED_skin".to_owned()]));
        assert_eq!(f.mods("efmi"), ["DISABLED_skin"]);
    }

    #[test]
    fn an_old_preset_is_bound_only_to_the_loader_the_user_saw() {
        let f = fixture();
        let old = r#"[{"id":"old","name":"old","mods":[{"character":"测试角色","mod":"skin"},{"modName":"nobody"}],"later":1}]"#;
        fs::write(file(), old).unwrap();
        let list = preset_list().unwrap();
        assert_eq!((list.presets.len(), list.presets[1].primary_loader.as_deref()), (2, None));
        assert!(preset_activate(&request("old")).is_err() && preset_snapshot(&request("old")).is_err());
        let bind = PresetBinding { game_id: ENDFIELD.into(), primary_loader: list.primary.unwrap().id };
        let mut request = PresetRequest { preset_id: "old".into(), bind: Some(bind) };
        f.use_loader("efmi");
        assert!(preset_activate(&request).is_err(), "the loader changed while the user was asked");
        assert_eq!(fs::read_to_string(file()).unwrap(), old);
        request.bind.as_mut().unwrap().primary_loader = "efmi".into();
        let results = preset_activate(&request).unwrap();
        assert_eq!((results.enabled, results.missing, f.mods("efmi")), (1, 0, vec!["skin".to_owned()]));
        let saved = load_presets(ENDFIELD).presets.remove(0);
        assert_eq!((saved.primary_loader.as_deref(), saved.mods.len(), &saved.other["later"]), (Some("efmi"), 1, &json!(1)));
    }

    #[test]
    fn saving_one_game_keeps_the_others_and_the_order_can_change() {
        let _f = fixture();
        let others = json!({ "presetsByGame": { "future-game": { "presets": "?", "x": 1 }, "endfield": { "presets": [
            { "id": "a", "name": "a" }, { "id": "b", "name": "b" }, { "id": "c", "name": "c" },
        ] } } });
        fs::write(file(), others.to_string()).unwrap();
        preset_reorder(&["c".into(), "gone".into(), "a".into()]).unwrap();
        let ids: Vec<String> = load_presets(ENDFIELD).presets.into_iter().map(|preset| preset.id).collect();
        assert_eq!(ids, ["c", "a", "b"]);
        preset_delete("a").unwrap();
        assert!(preset_delete("a").is_err() && preset_delete(NO_MOD_PRESET_ID).is_err());
        let saved: Value = json_store::read(&file()).unwrap();
        assert_eq!(saved["presetsByGame"]["future-game"], others["presetsByGame"]["future-game"]);
        fs::write(file(), "{ broken").unwrap();
        assert_eq!(load_presets(ENDFIELD), PresetScope::default());
        assert_eq!(fs::read_to_string(file().with_file_name("presets.damaged.json")).unwrap(), "{ broken");
    }
}
