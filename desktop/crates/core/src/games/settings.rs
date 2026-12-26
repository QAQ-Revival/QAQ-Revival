//! The configured games: which one is active, where each one's Mods and program are, and changing that.

use std::{
    collections::BTreeMap,
    fs,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

pub use crate::mods::loaders::LoaderInfo as ModLoaderInfo;

use super::{
    arknights,
    definitions::{self, ARKNIGHTS, ENDFIELD, GameDefinition, LaunchMode, LoaderDefinition, NEVERNESS},
    importers,
};
use crate::{
    desktop::window_state,
    install::mi_forks::{self, RuntimeBackend},
    mods::loaders,
    persist,
    prelude::*,
    runtime::data_paths,
};

/// Sent after any change to the games or the selection.
pub static GAMES_CHANGED: Topic<GamesChanged> = Topic::new();

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesChanged {
    pub active_game_id: Option<String>,
    pub active_game: Option<GameInfo>,
    pub games: Vec<GameInfo>,
}

/// A game as the pages show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub description: String,
    /// The program that starts the game.
    pub game_path: String,
    pub official_launcher_path: String,
    /// The Pak loader the user picked, empty for the one that was found.
    pub pak_loader_path: String,
    /// The folder the settings page edits. The Mods in use may be elsewhere, see [`mods_path`].
    pub mod_folder_path: String,
    pub launch_mode: LaunchMode,
    pub launch_args: String,
    pub market_game_id: String,
    pub is_built_in: bool,
    pub hidden: bool,
    /// Set the game's own settings Mods depend on before a start.
    pub adjust_game_settings: bool,
    pub wuwa_dx12_enabled: bool,
    pub genshin_preflight_enabled: bool,
    pub primary_loader: Option<String>,
    pub mod_loaders: Vec<ModLoaderInfo>,
    pub mod_loader_label: String,
    pub executable_hint: String,
    /// Endfield's runtime in the EFMI folder.
    pub efmi_backend: Option<RuntimeBackend>,
    /// A picture on this PC the user chose, or a name without meaning.
    pub icon: String,
    /// The icon and the pictures that stand in for it, all on the network.
    pub icon_urls: Vec<String>,
}

/// Where a game is. Empty fields of the configuration are `None`.
#[derive(Clone, Debug, Default)]
pub struct GamePaths {
    /// The Mods of the current primary loader. Every Mod feature follows this.
    pub mods: Option<PathBuf>,
    /// The folder of the primary loader without a `data_root`, which the settings page edits.
    pub folder_mods: Option<PathBuf>,
    pub game: Option<PathBuf>,
}

/// The Mods folder found for a folder the user picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModsFolder {
    pub path: PathBuf,
    pub original_path: PathBuf,
    /// It is another folder than the one picked.
    pub adjusted: bool,
    pub label: String,
}

/// Completes the configuration of the games at start and selects one.
pub fn initialize() -> Result<()> {
    // A switch is saved at once, also before a forced exit. If an older or recovered configuration lost that choice,
    // the last window's game stands in for it. A hidden game is never opened again.
    let chosen = config::read(|config| config.active_game().is_some_and(|game| !game.flag("hidden", false)));
    if !chosen {
        if let Some(last) = window_state::last_game() {
            config::update(|config| {
                config.set("activeGameId", last);
                Ok(())
            })?;
        }
    }
    ensure_built_in_games_configured()
}

/// Adds built-in games that are missing and repairs the fields of the others.
pub fn ensure_built_in_games_configured() -> Result<()> {
    // Only the startup repair runs once. The list still reads the current games and their loaders,
    // and a failed startup repair is retried when the list is requested.
    static READY: AtomicBool = AtomicBool::new(false);
    if READY.load(Ordering::Acquire) {
        return Ok(());
    }
    move_legacy_arknights()?;
    let folders = config::update(|config| {
        let folders = configure(config);
        persist::settings::migrate_persist_settings(config);
        Ok(folders)
    })?;
    for folder in folders {
        fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
    }
    READY.store(true, Ordering::Release);
    Ok(())
}

/// The first versions kept the whole Arknights library in the profile folder.
fn move_legacy_arknights() -> Result<()> {
    const ROOT: &str = "arknightsLegacyDataRoot";
    const ERROR: &str = "arknightsMigrationError";
    static ATTEMPTED: AtomicBool = AtomicBool::new(false);
    let legacy = paths::profile_dir().join("arknights");
    if ATTEMPTED.load(Ordering::SeqCst) || !legacy.exists() {
        return Ok(());
    }
    let legacy_mods = legacy.join("Mods");
    let folder_is = |config: &Config, folder: &Path| {
        config.game(ARKNIGHTS).is_none_or(|game| paths::same(game.text("modFolderPath"), folder))
    };
    let in_use = config::read(|config| folder_is(config, &legacy_mods));
    if !in_use && data_paths::loader_data_root("Arknights").exists() {
        return Ok(());
    }
    ATTEMPTED.store(true, Ordering::SeqCst);
    let default = data_paths::default_mods_path(ARKNIGHTS);
    let result = data_paths::migrate_legacy_arknights(&legacy);
    if let Err(error) = &result {
        warn!("Arknights stays in {} for now: {error:#}", legacy.display());
    }
    config::update(|config| {
        let (from, to) = match &result {
            Ok(()) => {
                config.unset(ROOT);
                config.unset(ERROR);
                (&legacy_mods, &default)
            }
            Err(error) => {
                config.set(ROOT, &legacy);
                config.set(ERROR, format!("{error:#}"));
                (&default, &legacy_mods)
            }
        };
        if folder_is(config, from) {
            config.update_game(ARKNIGHTS, |game| game.set("modFolderPath", to));
        }
        Ok(())
    })
}

/// The fields a game has when nothing is known of it.
fn new_game(config: &Config, definition: &GameDefinition) -> GameConfig {
    let mods = match config.text("arknightsLegacyDataRoot") {
        root if definition.id == ARKNIGHTS && !root.is_empty() => PathBuf::from(root).join("Mods"),
        _ => data_paths::default_mods_path(definition.id),
    };
    let mut game = GameConfig::default();
    game.set("id", definition.id);
    game.set("name", definition.name);
    game.set("shortName", definition.short_name);
    game.set("description", definition.description());
    game.set("gamePath", "");
    game.set("officialLauncherPath", "");
    game.set("pakLoaderPath", "");
    game.set("modFolderPath", mods);
    game.set("launchMode", definition.default_launch_mode);
    game.set("supportedLaunchModes", [definition.default_launch_mode]);
    game.set("launchArgs", "");
    game.set("icon", definition.image_file);
    game.set("marketGameId", definition.market_game_id);
    game.set("isBuiltIn", true);
    game
}

/// Completes the configuration and returns the folders that have to exist.
fn configure(config: &mut Config) -> Vec<PathBuf> {
    if !config.value("games").is_array() {
        config.set("games", Vec::<Value>::new());
    }
    importers::migration::migrate_launcher_settings(config);
    let mut folders = Vec::new();
    let mut games = config.games();
    for definition in &definitions::BUILTIN_GAMES {
        let position = games.iter().position(|game| game.id() == definition.id || game.text("name") == definition.name);
        let index = position.unwrap_or_else(|| {
            let mut game = new_game(config, definition);
            if definition.id == ENDFIELD {
                game.set("modFolderPath", "");
            }
            // A new configuration runs the first primary loader declared.
            let mut primaries = definitions::primary_loaders(definition.id);
            if let (Some(first), true) = (primaries.next(), primaries.next().is_some()) {
                game.set("primaryLoader", first.id);
            }
            games.push(game);
            games.len() - 1
        });
        configure_game(config, definition, &mut games[index], &mut folders);
    }
    // An accessible game always stays, also with an older backup.
    if games.iter().all(|game| game.flag("hidden", false)) {
        games[0].set("hidden", false);
    }
    let visible = |id: &str| games.iter().any(|game| game.id() == id && !game.flag("hidden", false));
    if !config.active_game_id().is_some_and(|id| visible(&id)) {
        let first = games.iter().find(|game| !game.flag("hidden", false)).map(GameConfig::id);
        config.set("activeGameId", if visible(ENDFIELD) { Some(ENDFIELD.to_owned()) } else { first });
    }
    config.set("games", games.into_iter().map(|game| game.0).collect::<Vec<_>>());
    folders
}

fn configure_game(config: &Config, definition: &GameDefinition, game: &mut GameConfig, folders: &mut Vec<PathBuf>) {
    let default = data_paths::default_mods_path(definition.id);
    // An existing one keeps running the loader of its own Mod folder.
    let picked = game.text("primaryLoader");
    if definitions::primary_loaders(definition.id).count() > 1
        && !definitions::primary_loaders(definition.id).any(|loader| loader.id == picked)
        && let Some(loader) = definitions::primary_loader_named(definition.id, "")
    {
        game.set("primaryLoader", loader.id);
    }
    if definition.id == NEVERNESS && ["NEMI", "DX12"].contains(&game.text("launchMode").as_str()) {
        // NEMI is gone. Its Mods stay in their folder; the library starts in the Pak loader's own.
        game.set("launchMode", LaunchMode::Pak);
        game.set("modFolderPath", &default);
        game.set("launchArgs", "");
    }
    for (name, value) in new_game(config, definition).0 {
        game.0.entry(name).or_insert(value);
    }
    game.set("supportedLaunchModes", [definition.default_launch_mode]);
    game.set("launchMode", definition.default_launch_mode);
    // A picture of the user's own stays. The others are not shipped any more, so a name is that of the definition.
    let picture = PathBuf::from(game.text("icon"));
    if !(picture.is_absolute() && picture.is_file()) {
        game.set("icon", definition.image_file);
    }
    if definition.id == ENDFIELD {
        // Its paths were at the top of the configuration before there were several games.
        for (field, legacy) in [("modFolderPath", "modsPath"), ("gamePath", "gamePath")] {
            if game.text(field).is_empty() && !config.text(legacy).is_empty() {
                game.set(field, config.text(legacy));
            }
        }
    }
    if game.text("modFolderPath").is_empty() {
        game.set("modFolderPath", &default);
    }
    if paths::same(game.text("modFolderPath"), &default) {
        folders.push(default);
    }
    if let Some(root) = definitions::current_primary_loader(game).and_then(|loader| loader.data_root) {
        folders.push(data_paths::loader_data_root(root).join("Mods"));
    }
}

/// The active game's id, `endfield` before one was chosen.
pub fn active_game_id() -> String {
    config::read(Config::active_game_id).unwrap_or_else(|| ENDFIELD.into())
}

pub fn active_game() -> Option<GameConfig> {
    config::read(Config::active_game)
}

pub fn game(game_id: &str) -> Option<GameConfig> {
    config::read(|config| config.game(game_id.trim()))
}

/// The game a settings page works on: the one given, or the active one.
pub fn settings_game(game_id: Option<&str>) -> Result<GameConfig> {
    match game_id {
        Some(game_id) => game(game_id),
        None => active_game(),
    }
    .ok_or_else(|| Error::msg(t!("backend.games.settings.gameConfigMissing")))
}

/// The primary loader in use, also for a game without a configuration.
pub fn primary_loader(game_id: &str) -> Option<&'static LoaderDefinition> {
    let mut primaries = definitions::primary_loaders(game_id);
    let first = primaries.next()?;
    if primaries.next().is_none() {
        return Some(first);
    }
    let picked = game(game_id).map(|game| game.text("primaryLoader")).unwrap_or_default();
    definitions::primary_loader_named(game_id, &picked)
}

/// Changes one game, saves and tells the pages.
pub fn update_game(game_id: &str, change: impl FnOnce(&mut GameConfig)) -> Result<GameConfig> {
    let game = config::update(|config| change_game(config, game_id, change))?;
    notify_games_changed();
    Ok(game)
}

fn change_game(config: &mut Config, game_id: &str, change: impl FnOnce(&mut GameConfig)) -> Result<GameConfig> {
    let missing = || Error::msg(t!("backend.games.settings.gameConfigMissing"));
    let before = config.game(game_id).ok_or_else(missing)?;
    let mut after = before.clone();
    change(&mut after);
    let changed = |field: &str| before.value(field) != after.value(field);
    if game_id == ARKNIGHTS && (changed("modFolderPath") || changed("gamePath")) {
        let program = path_of(&after, "gamePath");
        arknights::service::validate_library(Path::new(&after.text("modFolderPath")), program.as_deref())?;
    }
    if game_id == ENDFIELD {
        // Older versions read them there.
        for (field, legacy) in [("modFolderPath", "modsPath"), ("gamePath", "gamePath")] {
            if changed(field) {
                config.set(legacy, after.text(field));
            }
        }
    }
    config.update_game(game_id, |game| *game = after.clone());
    Ok(after)
}

/// Makes a game the active one, saves and tells the pages.
pub fn switch(game_id: &str) -> Result<GameConfig> {
    let game = config::update(|config| {
        let game = config.game(game_id).ok_or_else(|| Error::msg(t!("backend.ipc.characters.gameMissing")))?;
        ensure!(!game.flag("hidden", false), t!("backend.ipc.games.gameHidden"));
        config.set("activeGameId", game_id);
        Ok(game)
    })?;
    notify_games_changed();
    Ok(game)
}

pub fn games_changed() -> GamesChanged {
    let config = config::current();
    let active_game_id = config.active_game_id();
    let games: Vec<_> = config.games().iter().map(game_info).collect();
    let active_game = active_game_id.as_ref().and_then(|id| games.iter().find(|game| game.id == *id)).cloned();
    GamesChanged { active_game_id, active_game, games }
}

pub fn notify_games_changed() {
    GAMES_CHANGED.emit(games_changed());
}

/// The migration check, library startup and game list ask about the same DLL at the same time.
/// A replacement can keep the file size and modification time. Check identity and change time too.
pub(super) fn efmi_backend_at(folder: &Path) -> Option<RuntimeBackend> {
    use arknights::stat::{self, Kind, Stat};
    static KNOWN: Mutex<Option<(PathBuf, Stat, RuntimeBackend)>> = Mutex::new(None);
    let file = folder.join("d3d11.dll");
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let stamp = match stat::read(&file) {
        Ok(None) => return None,
        Ok(Some(stamp)) if stamp.kind == Kind::File => stamp,
        // A link's own times say nothing about its target.
        _ => return fs::read(file).ok().map(|bytes| mi_forks::runtime_backend(&bytes)),
    };
    if let Some((name, previous, backend)) = known.as_ref()
        && *name == file
        && *previous == stamp
    {
        return Some(*backend);
    }
    let backend = mi_forks::runtime_backend(&fs::read(&file).ok()?);
    if stat::read(&file).ok().flatten() == Some(stamp) {
        *known = Some((file, stamp, backend));
    }
    Some(backend)
}

pub fn efmi_backend(game: &GameConfig) -> RuntimeBackend {
    path_of(game, "modFolderPath")
        .and_then(|mods| efmi_backend_at(mods.parent()?))
        .unwrap_or(RuntimeBackend::Dx11)
}

/// A game with everything the pages show of it.
pub fn game_info(game: &GameConfig) -> GameInfo {
    let id = game.id();
    let definition = definitions::builtin_game(&id);
    let or = |value: String, fallback: String| if value.is_empty() { fallback } else { value };
    let icons = definition.map(|definition| [&[definition.icon_url], definition.icon_fallbacks].concat());
    GameInfo {
        name: game.text("name"),
        short_name: or(game.text("shortName"), game.text("name")),
        description: or(game.text("description"), definition.map(GameDefinition::description).unwrap_or_default()),
        game_path: game.text("gamePath"),
        official_launcher_path: game.text("officialLauncherPath"),
        pak_loader_path: game.text("pakLoaderPath"),
        mod_folder_path: game.text("modFolderPath"),
        launch_mode: LaunchMode::parse(&game.text("launchMode")).unwrap_or_default(),
        launch_args: game.text("launchArgs"),
        market_game_id: or(game.text("marketGameId"), definition.map_or(&*id, |game| game.market_game_id).to_owned()),
        is_built_in: definition.is_some() || game.flag("isBuiltIn", false),
        hidden: game.flag("hidden", false),
        adjust_game_settings: game.flag("adjustGameSettings", true),
        wuwa_dx12_enabled: game.flag("wuwaDx12Enabled", false),
        genshin_preflight_enabled: game.flag("genshinPreflightEnabled", false),
        primary_loader: definitions::current_primary_loader(game).map(|loader| loader.id.to_owned()),
        mod_loaders: loaders::describe(&id),
        mod_loader_label: definition
            .map_or_else(|| t!("backend.games.settings.modLoader"), GameDefinition::mod_loader_label),
        executable_hint: definition
            .map_or_else(|| t!("backend.games.settings.gameExecutable"), |game| game.executable_hint.to_owned()),
        efmi_backend: (id == ENDFIELD).then(|| efmi_backend(game)),
        icon: game.text("icon"),
        icon_urls: icons.unwrap_or_default().into_iter().map(str::to_owned).collect(),
        id,
    }
}

fn path_of(fields: &impl Fields, name: &str) -> Option<PathBuf> {
    let text = fields.text(name);
    (!text.trim().is_empty()).then(|| text.trim().into())
}

pub fn game_paths(game_id: &str) -> GamePaths {
    config::read(|config| paths_in(config, game_id))
}

fn paths_in(config: &Config, game_id: &str) -> GamePaths {
    // The fields from before there were several games. They stand in for Endfield's, and for everything while there
    // is no game at all.
    let legacy = |field| path_of(config, field);
    let Some(game) = config.game(game_id.trim()) else {
        if config.active_game().is_some() {
            return GamePaths::default();
        }
        return GamePaths { mods: legacy("modsPath"), folder_mods: legacy("modsPath"), game: legacy("gamePath") };
    };
    let own = |field, old| path_of(&game, field).or_else(|| legacy(old).filter(|_| game.id() == ENDFIELD));
    let folder_mods = own("modFolderPath", "modsPath");
    let data_root = definitions::current_primary_loader(&game).and_then(|loader| loader.data_root);
    GamePaths {
        mods: data_root.map(|root| data_paths::loader_data_root(root).join("Mods")).or_else(|| folder_mods.clone()),
        folder_mods,
        game: own("gamePath", "gamePath"),
    }
}

/// The Mods folder of the current primary loader.
pub fn mods_path(game_id: &str) -> Option<PathBuf> {
    game_paths(game_id).mods
}

/// The code of the error of a game without a Mods folder.
pub const MODS_PATH_NOT_SET: &str = "MODS_PATH_NOT_SET";
/// The code of the error of a Mods folder that is gone.
pub const MODS_PATH_NOT_FOUND: &str = "MODS_PATH_NOT_FOUND";

/// The Mods folder, or an error that says it is not configured.
pub fn configured_mods_path(game_id: &str) -> Result<PathBuf> {
    mods_path(game_id).ok_or_else(|| coded(MODS_PATH_NOT_SET, t!("backend.games.settings.modsPathNotConfigured")))
}

/// The Mods folder, or an error that says it is not configured or not there.
pub fn existing_mods_path(game_id: &str) -> Result<PathBuf> {
    let folder = configured_mods_path(game_id)?;
    if !folder.exists() {
        return Err(coded(MODS_PATH_NOT_FOUND, t!("backend.games.settings.modsPathMissing")));
    }
    Ok(folder)
}

/// The folders importers are known by, for a Mods folder inside one.
const IMPORTER_FOLDERS: [&str; 6] = ["WWMI", "SRMI", "ZZMI", "EFMI", "GIMI", "XXMI"];

/// The importer folders in the order they are preferred for a game.
fn importer_folders(game_id: &str) -> Vec<&'static str> {
    let mut names = IMPORTER_FOLDERS.to_vec();
    if let Some(own) = definitions::importer(game_id) {
        names.sort_by_key(|name| *name != own);
    }
    names
}

/// The Mods folder that belongs to a folder the user picked: itself, one around it or one inside it. Fails when there
/// is none or when several fit equally well.
pub fn resolve_mods_folder(selected: &Path, game_id: &str) -> Result<ModsFolder> {
    ensure!(selected.is_dir(), t!("backend.games.settings.existingFolderRequired"));
    let base = paths::resolve(selected);
    if game_id == ARKNIGHTS {
        arknights::service::validate_library(&base, None)?;
        return Ok(ModsFolder { path: base.clone(), original_path: base, adjusted: false, label: String::new() });
    }
    // The best way each folder was reached, by its path in lower case.
    let mut found: BTreeMap<String, (usize, PathBuf, String)> = BTreeMap::new();
    let mut add = |folder: PathBuf, rank: usize, label: &dyn Fn() -> String| {
        let named = folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("mods"));
        let key = paths::comparable(&folder);
        if named && found.get(&key).is_none_or(|known| rank < known.0) && folder.is_dir() {
            found.insert(key, (rank, folder, label()));
        }
    };
    let text = |key: &str| t!(format!("backend.games.settings.{key}"));
    let inside = |name: &str| t!("backend.games.settings.importerModsFolder", importerName = name);
    for (depth, folder) in base.ancestors().take(6).enumerate() {
        add(folder.into(), depth, &|| text(if depth == 0 { "currentFolder" } else { "parentModsFolder" }));
    }
    add(base.join("Mods"), 20, &|| text("childModsFolder"));
    let importers = importer_folders(game_id);
    for (index, name) in importers.iter().enumerate() {
        let rank = if index == 0 { 30 } else { 40 + index };
        add(base.join(name).join("Mods"), rank, &|| inside(name));
    }
    for entry in fs::read_dir(&base).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let rank = importers.iter().position(|importer| *importer == name).map_or(80, |index| 40 + index);
        add(entry.path().join("Mods"), rank, &|| inside(&name));
        for (index, importer) in importers.iter().enumerate() {
            add(entry.path().join(importer).join("Mods"), 120 + index, &|| {
                t!("backend.games.settings.nestedImporterModsFolder", name = name, importerName = importer)
            });
        }
    }
    for (level, folder) in base.ancestors().skip(1).take(2).enumerate() {
        add(folder.join("Mods"), 90 + level * 20, &|| text("siblingModsFolder"));
        for (index, name) in importers.iter().enumerate() {
            add(folder.join(name).join("Mods"), 100 + level * 20 + index, &|| inside(name));
        }
    }
    let mut found: Vec<_> = found.into_values().collect();
    found.sort_by_key(|(rank, folder, _)| (*rank, folder.as_os_str().len()));
    ensure!(!found.is_empty(), text("modsFolderNotFound"));
    ensure!(found.get(1).is_none_or(|second| second.0 != found[0].0), text("ambiguousModsFolders"));
    let (_, path, label) = found.swap_remove(0);
    Ok(ModsFolder { adjusted: !paths::same(&path, &base), path, original_path: base, label })
}

/// What the market calls a game.
pub fn market_game_id(game_id: &str) -> String {
    let game_id = game_id.trim();
    if game_id.is_empty() {
        return ENDFIELD.into();
    }
    game(game_id)
        .map(|game| game.text("marketGameId"))
        .filter(|id| !id.is_empty())
        .or_else(|| definitions::builtin_game(game_id).map(|game| game.market_game_id.to_owned()))
        .unwrap_or_else(|| game_id.to_owned())
}

/// The order the user gave the characters of a game, by display name.
pub fn character_order(game_id: &str) -> Vec<String> {
    config::read(|config| {
        let by_game: BTreeMap<String, Value> = config.get("characterOrdersByGame");
        match by_game.get(game_id) {
            Some(Value::Array(order)) => order.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            _ if game_id == ENDFIELD => config.get("characterOrder"),
            _ => Vec::new(),
        }
    })
}

pub fn set_character_order(game_id: &str, order: &[String]) -> Result<()> {
    config::update(|config| {
        let mut by_game: Map<String, Value> = config.get("characterOrdersByGame");
        by_game.insert(game_id.into(), order.into());
        config.set("characterOrdersByGame", by_game);
        if game_id == ENDFIELD {
            config.set("characterOrder", order);
        }
        Ok(())
    })
}

/// When a Mod came into the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AddedAt {
    /// Milliseconds since 1970.
    pub ms: i64,
}

impl AddedAt {
    pub fn iso(self) -> String {
        chrono::DateTime::from_timestamp_millis(self.ms)
            .unwrap_or_default()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }
}

/// The times Mods were added, `modAddedAt` of the configuration. A Mod without one gets the time its folder was
/// made; [`save`](Self::save) keeps what was added that way.
pub struct AddedTimes {
    scope: String,
    config: Arc<Config>,
    added: BTreeMap<String, i64>,
}

fn folder_time(folder: &Path) -> i64 {
    let data = fs::metadata(folder).ok();
    let time = data.and_then(|data| data.created().or_else(|_| data.modified()).ok()).unwrap_or_else(SystemTime::now);
    let since = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    // Rounded, as the times already saved are.
    ((since.as_micros() + 500) / 1000) as i64
}

impl AddedTimes {
    pub fn open(game_id: &str) -> Self {
        Self { scope: format!("game:{game_id}"), config: config::current(), added: BTreeMap::new() }
    }

    pub fn get(&mut self, character: &str, mod_name: &str, folder: &Path) -> AddedAt {
        let key = format!("{character}/{mod_name}");
        let known = self.config.value("modAddedAt").get(&self.scope).and_then(|times| times.get(&key));
        let ms = match known.and_then(Value::as_f64) {
            Some(ms) => ms as i64,
            None => *self.added.entry(key).or_insert_with(|| folder_time(folder)),
        };
        AddedAt { ms }
    }

    /// Writes the configuration when a time was added.
    pub fn save(self) -> Result<()> {
        if self.added.is_empty() {
            return Ok(());
        }
        config::update(|config| {
            let mut all: Map<String, Value> = config.get("modAddedAt");
            let scope = all.entry(self.scope).or_insert_with(|| Value::Object(Map::new()));
            if !scope.is_object() {
                *scope = Value::Object(Map::new());
            }
            for (key, ms) in self.added {
                scope[key] = ms.into();
            }
            config.set("modAddedAt", all);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{games::test_files::write, support::testing};

    fn config_of(value: Value) -> Config {
        let Value::Object(fields) = value else { unreachable!() };
        Config(fields)
    }

    #[test]
    fn a_replacement_runtime_with_the_same_size_and_timestamp_is_detected() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("d3d11.dll");
        let replacement = folder.path().join("other.dll");
        let marker: Vec<u8> = mi_forks::VULKAN_MARK.encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(&file, vec![0; marker.len()]).unwrap();
        let time = fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(efmi_backend_at(folder.path()), Some(RuntimeBackend::Dx11));
        fs::write(&replacement, marker).unwrap();
        fs::OpenOptions::new().write(true).open(&replacement).unwrap().set_modified(time).unwrap();
        fs::rename(replacement, &file).unwrap();
        assert_eq!(efmi_backend_at(folder.path()), Some(RuntimeBackend::Vulkan));
        fs::remove_file(&file).unwrap();
        assert_eq!(efmi_backend_at(folder.path()), None);
    }

    #[test]
    fn missing_games_are_added_and_existing_ones_repaired_without_losing_fields() {
        let mut config = config_of(json!({
            "modsPath": r"D:\Old\EFMI\Mods", "gamePath": r"D:\Old\Endfield.exe", "activeGameId": "gone",
            "games": [
                { "id": "genshin-impact", "name": "我的原神", "launchMode": "XXMI", "supportedLaunchModes": ["GIMI", "XXMI"],
                    "modFolderPath": r"E:\GIMI\Mods", "future": 1, "hidden": true },
                { "id": "neverness-to-everness", "launchMode": "NEMI", "modFolderPath": r"E:\NEMI\Mods", "launchArgs": "-x" },
                { "id": "endfield", "modFolderPath": "", "gamePath": "" }
            ]
        }));
        let folders = configure(&mut config);
        assert_eq!(config.games().len(), definitions::BUILTIN_GAMES.len());
        let genshin = config.game("genshin-impact").unwrap();
        assert_eq!((genshin.text("name").as_str(), genshin.number("future")), ("我的原神", Some(1.)));
        assert_eq!((genshin.text("launchMode").as_str(), genshin.value("supportedLaunchModes")), ("GIMI", &json!(["GIMI"])));
        let neverness = config.game(NEVERNESS).unwrap();
        assert_eq!((neverness.text("launchMode").as_str(), neverness.text("launchArgs").as_str()), ("PAK", ""));
        assert!(paths::same(neverness.text("modFolderPath"), data_paths::default_mods_path(NEVERNESS)));
        // An existing Endfield keeps EFMI; its paths come from the top of the file.
        let endfield = config.game(ENDFIELD).unwrap();
        assert_eq!(endfield.text("primaryLoader"), "efmi");
        assert_eq!(endfield.text("modFolderPath"), r"D:\Old\EFMI\Mods");
        assert_eq!(config.active_game_id().as_deref(), Some(ENDFIELD));
        assert!(folders.contains(&data_paths::default_mods_path("zzz")));
        // A second run has nothing to do.
        let once = config.clone();
        configure(&mut config);
        assert!(config == once);
    }

    #[test]
    fn a_new_configuration_runs_efmr_and_one_game_always_stays_visible() {
        let mut config = Config::default();
        let folders = configure(&mut config);
        let endfield = config.game(ENDFIELD).unwrap();
        assert_eq!(endfield.text("primaryLoader"), "efmr");
        assert!(folders.contains(&data_paths::loader_data_root("EFMR").join("Mods")));
        assert_eq!(paths_in(&config, ENDFIELD).mods, Some(data_paths::loader_data_root("EFMR").join("Mods")));
        assert_eq!(paths_in(&config, ENDFIELD).folder_mods, Some(data_paths::default_mods_path(ENDFIELD)));
        for game in &definitions::BUILTIN_GAMES {
            config.update_game(game.id, |game| game.set("hidden", true));
        }
        configure(&mut config);
        assert_eq!(config.active_game_id().as_deref(), Some(ARKNIGHTS));
    }

    #[test]
    fn a_picked_folder_leads_to_the_nearest_mods_folder() {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        for file in ["XXMI/EFMI/Mods/陈千语/Dress/mod.ini", "XXMI/GIMI/Mods/a.txt", "Two/A/Mods/a.txt", "Two/B/Mods/a.txt"] {
            write(&root, file, "");
        }
        let resolve = |picked: &str, game: &str| {
            resolve_mods_folder(&root.join(picked), game)
                .map(|found| (found.path.strip_prefix(&root).unwrap().to_path_buf(), found.adjusted))
        };
        let efmi = PathBuf::from(r"XXMI\EFMI\Mods");
        assert_eq!(resolve(r"XXMI\EFMI\Mods", ENDFIELD).unwrap(), (efmi.clone(), false));
        assert_eq!(resolve(r"XXMI\EFMI\Mods\陈千语\Dress", ENDFIELD).unwrap(), (efmi.clone(), true));
        assert_eq!(resolve("XXMI", ENDFIELD).unwrap(), (efmi, true));
        assert_eq!(resolve("XXMI", "genshin-impact").unwrap().0, PathBuf::from(r"XXMI\GIMI\Mods"));
        assert!(resolve("Two", ENDFIELD).is_err(), "two folders fit equally well");
        assert!(resolve("missing", ENDFIELD).is_err());
    }

    #[test]
    fn a_time_once_given_to_a_mod_stays() {
        let _exclusive = testing::exclusive();
        let folder = tempfile::tempdir().unwrap();
        config::update(|config| {
            config.set("modAddedAt", json!({ "game:settings-test": { "甲/旧": 5 } }));
            Ok(())
        })
        .unwrap();
        let mut times = AddedTimes::open("settings-test");
        assert_eq!(times.get("甲", "旧", folder.path()).iso(), "1970-01-01T00:00:00.005Z");
        let new = times.get("甲", "新", folder.path());
        assert!((chrono::Utc::now().timestamp_millis() - new.ms).abs() < 60_000);
        times.save().unwrap();
        assert_eq!(AddedTimes::open("settings-test").get("甲", "新", Path::new("gone")), new);
    }
}
