//! The games: their settings, finding and starting them, and the loaders and tools of the ones without a page of
//! their own.

use crate::{
    characters::{directories, organization},
    dialogs::{self, FileFilter, Message, MessageKind, PickOptions},
    games::{
        arknights, definitions, detection, importers::migration, loader_hotkeys, official_launcher, pak, promilia,
        settings, steam::bridge,
    },
    install::xxmi,
    mods::loaders,
    prelude::*,
    runtime::data_paths,
    system,
};

pub use crate::games::{
    definitions::LaunchMode,
    launch::{LaunchRequest, LaunchResult},
    loader_hotkeys::{Chord, HotkeyGroup, HotkeyLoader, HotkeyRow, LoaderHotkeys},
    pak::{Check, PakClient, PakLoader, PakMods, PakSession, PakStatus},
    promilia::{ApmiPaths, ApmiStatus, ComponentVersion},
    settings::{GAMES_CHANGED, GameInfo, GamesChanged, ModLoaderInfo, ModsFolder},
    steam::{
        ChannelId, LaunchMethod, SteamAutomation, SteamBridgeChange, SteamBridgeOptions, SteamBridgeStatus,
        SteamGameStatus,
    },
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameList {
    pub games: Vec<GameInfo>,
    pub active_game_id: Option<String>,
}

/// The games that are not hidden, or all of them.
pub fn game_list(with_hidden: bool) -> Result<GameList> {
    operation_log::run("game:list", (), || {
        settings::ensure_built_in_games_configured()?;
        let GamesChanged { mut games, active_game_id, .. } = settings::games_changed();
        games.retain(|game| with_hidden || !game.hidden);
        Ok(GameList { games, active_game_id })
    })
}

/// A game as its settings page shows it: `mod_folder_path` is the folder the page edits, and a launcher that was
/// found stands in for one that was not picked. `None` is the active game.
pub fn game_get_settings(game_id: Option<&str>) -> Result<GameInfo> {
    operation_log::run("game:get-settings", game_id, || {
        let game = settings::settings_game(game_id)?;
        let paths = settings::game_paths(&game.id());
        let launcher = official_launcher::official_launcher(&game, paths.game.as_deref());
        let text = |path: Option<PathBuf>| path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(GameInfo {
            mod_folder_path: text(paths.folder_mods),
            game_path: text(paths.game),
            official_launcher_path: text(launcher),
            ..settings::game_info(&game)
        })
    })
}

/// A game to add that is not built in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewGame {
    /// Made from the name when empty.
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub description: String,
    pub game_path: String,
    pub official_launcher_path: String,
    pub mod_folder_path: String,
    pub launch_mode: LaunchMode,
    pub launch_args: String,
    pub icon: String,
    pub market_game_id: String,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.ipc.games.{key}")))
}

fn missing() -> Error {
    Error::msg(t!("backend.ipc.characters.gameMissing"))
}

/// An id of the letters and digits of a name, joined by hyphens.
fn id_of(name: &str) -> String {
    let mut id = String::new();
    for letter in name.to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            id.push(letter);
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    id
}

pub fn game_add(new: &NewGame) -> Result<GameInfo> {
    operation_log::observe_as("game:add", new, |game: &GameInfo| json!({ "id": game.id }), || {
        let name = new.name.trim();
        ensure!(!name.is_empty(), failure("gameNameEmpty"));
        ensure!(!new.mod_folder_path.is_empty(), failure("modsPathEmpty"));
        let id = if new.id.is_empty() { id_of(name) } else { new.id.clone() };
        let mods = settings::resolve_mods_folder(Path::new(&new.mod_folder_path), &id)?;
        let or = |value: &str, fallback: &str| if value.is_empty() { fallback.to_owned() } else { value.to_owned() };
        let mut game = GameConfig::default();
        game.set("id", &id);
        game.set("name", name);
        game.set("shortName", or(&new.short_name, name));
        game.set("description", &new.description);
        game.set("gamePath", &new.game_path);
        game.set("officialLauncherPath", &new.official_launcher_path);
        game.set("pakLoaderPath", "");
        game.set("modFolderPath", &mods.path);
        game.set("launchMode", new.launch_mode);
        game.set("supportedLaunchModes", [LaunchMode::Vanilla]);
        game.set("launchArgs", &new.launch_args);
        game.set("icon", &new.icon);
        game.set("marketGameId", or(&new.market_game_id, &id));
        game.set("isBuiltIn", false);
        config::update(|config| {
            ensure!(config.game(&id).is_none(), failure("gameAlreadyExists"));
            let mut games: Vec<Value> = config.get("games");
            games.push(Value::Object(game.0.clone()));
            config.set("games", games);
            crate::persist::settings::migrate_persist_settings(config);
            if config.active_game_id().is_none() {
                config.set("activeGameId", &id);
            }
            Ok(())
        })?;
        settings::notify_games_changed();
        Ok(settings::game_info(&game))
    })
}

/// Changes to a game. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpdate {
    pub name: Option<String>,
    pub game_path: Option<String>,
    pub official_launcher_path: Option<String>,
    /// Empty for the default folder.
    pub mod_folder_path: Option<String>,
    pub launch_mode: Option<LaunchMode>,
    pub launch_args: Option<String>,
    pub adjust_game_settings: Option<bool>,
    pub icon: Option<String>,
}

pub fn game_update(game_id: &str, update: &GameUpdate) -> Result<GameInfo> {
    operation_log::run("game:update", json!({ "gameId": game_id }), || {
        settings::game(game_id).ok_or_else(missing)?;
        let mods = match update.mod_folder_path.as_deref() {
            None => None,
            Some("") => {
                let folder = data_paths::default_mods_path(game_id);
                std::fs::create_dir_all(&folder)?;
                Some(folder)
            }
            Some(folder) => Some(settings::resolve_mods_folder(Path::new(folder), game_id)?.path),
        };
        if let Some(launcher) = update.official_launcher_path.as_deref().filter(|path| !path.is_empty()) {
            let known = official_launcher::is_official_launcher(game_id, Path::new(launcher));
            ensure!(known, t!("backend.games.launch.officialLauncherInvalid"));
        }
        let game = settings::update_game(game_id, |game| {
            let mut set = |name: &str, value: &Option<String>| {
                if let Some(value) = value {
                    game.set(name, value);
                }
            };
            set("name", &update.name.as_ref().map(|name| name.trim().to_owned()));
            set("gamePath", &update.game_path);
            set("officialLauncherPath", &update.official_launcher_path);
            set("launchArgs", &update.launch_args);
            set("icon", &update.icon);
            if let Some(mods) = &mods {
                game.set("modFolderPath", mods);
            }
            if let Some(mode) = update.launch_mode {
                game.set("launchMode", mode);
            }
            if let Some(adjust) = update.adjust_game_settings {
                game.set("adjustGameSettings", adjust);
            }
        })?;
        Ok(settings::game_info(&game))
    })
}

/// Removes a game that is not built in.
pub fn game_delete(game_id: &str) -> Result<()> {
    operation_log::run("game:delete", game_id, || {
        config::update(|config| {
            let mut games = config.games();
            ensure!(games.iter().any(|game| game.id() == game_id), missing());
            ensure!(definitions::builtin_game(game_id).is_none(), failure("builtInGameCannotDelete"));
            games.retain(|game| game.id() != game_id);
            if config.active_game_id().as_deref() == Some(game_id) {
                let next = games.iter().find(|game| !game.flag("hidden", false)).ok_or_else(|| failure("keepVisibleGame"))?;
                config.set("activeGameId", next.id());
            }
            config.set("games", games.into_iter().map(|game| game.0).collect::<Vec<_>>());
            Ok(())
        })?;
        settings::notify_games_changed();
        Ok(())
    })
}

/// Makes a game the active one.
pub fn game_switch(game_id: &str) -> Result<GameInfo> {
    operation_log::run("game:switch", game_id, || {
        let game = settings::switch(game_id)?;
        Ok(settings::game_info(&game))
    })
}

/// Hides a game or shows it again, and returns the active one. When the active game is hidden, `next_game_id`
/// becomes active, or the first visible one.
pub fn game_set_hidden(game_id: &str, hidden: bool, next_game_id: Option<&str>) -> Result<String> {
    operation_log::run("game:set-hidden", json!({ "gameId": game_id }), || {
        let active = config::update(|config| set_hidden(config, game_id, hidden, next_game_id))?;
        settings::notify_games_changed();
        Ok(active)
    })
}

fn set_hidden(config: &mut Config, game_id: &str, hidden: bool, next_game_id: Option<&str>) -> Result<String> {
    ensure!(config.game(game_id).is_some(), missing());
    let games = config.games().into_iter().filter(|game| !game.flag("hidden", false)).map(|game| game.id());
    let rest: Vec<String> = games.filter(|id| id != game_id).collect();
    ensure!(!hidden || !rest.is_empty(), failure("keepVisibleGame"));
    let mut active = config.active_game_id().unwrap_or_default();
    if hidden && active == game_id {
        active = rest.iter().find(|id| Some(id.as_str()) == next_game_id).unwrap_or(&rest[0]).clone();
        config.set("activeGameId", &active);
    }
    config.update_game(game_id, |game| game.set("hidden", hidden));
    Ok(active)
}

/// Lets the user pick a folder. With `mods_of` the Mods folder that belongs to it is looked for. Nothing when canceled.
pub fn game_select_folder(title: Option<&str>, mods_of: Option<&str>) -> Result<Option<ModsFolder>> {
    operation_log::run("game:select-folder", title, || {
        let title = title.map_or_else(|| t!("backend.install.setup.chooseFolder"), str::to_owned);
        let Some(path) = dialogs::pick_folder(&PickOptions { title, ..Default::default() }) else { return Ok(None) };
        match mods_of {
            Some(game_id) => settings::resolve_mods_folder(&path, game_id).map(Some),
            None => Ok(Some(ModsFolder { original_path: path.clone(), path, adjusted: false, label: String::new() })),
        }
    })
}

fn pick_program(title: String, default_path: Option<PathBuf>) -> Option<PathBuf> {
    let filters = vec![FileFilter { name: "Executables".into(), extensions: vec!["exe".into()] }];
    dialogs::pick_file(&PickOptions { title, default_path, filters })
}

/// Lets the user pick a program. Nothing when canceled.
pub fn game_select_exe(title: Option<&str>) -> Option<PathBuf> {
    pick_program(title.map_or_else(|| t!("backend.ipc.games.chooseExecutable"), str::to_owned), None)
}

fn picked_file(picked: &Option<PathBuf>) -> Value {
    json!({ "path": picked, "canceled": picked.is_none() })
}

fn picked_folder(picked: &Option<SelectedModsFolder>) -> Value {
    json!({ "path": picked.as_ref().map(|picked| &picked.folder.path), "canceled": picked.is_none() })
}

/// What picking a Mods folder came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedModsFolder {
    pub folder: ModsFolder,
    /// The folders in an older arrangement that were sorted.
    pub imported: Option<organization::ImportSummary>,
    /// The user left older folders to be sorted later.
    pub deferred: bool,
}

/// Lets the user pick the Mods folder of a game, saves it and offers to sort folders in an older arrangement.
/// Nothing when canceled.
pub fn select_mods_folder(game_id: Option<&str>) -> Result<Option<SelectedModsFolder>> {
    operation_log::observe_as("select-mods-folder", game_id, picked_folder, || {
        let id = settings::settings_game(game_id)?.id();
        let title = t!("backend.ipc.games.selectModsFolder");
        let Some(picked) = dialogs::pick_folder(&PickOptions { title, ..Default::default() }) else { return Ok(None) };
        let folder = settings::resolve_mods_folder(&picked, &id)?;
        settings::update_game(&id, |game| game.set("modFolderPath", &folder.path))?;
        let scan = organization::scan_import_candidates(&folder.path, &id);
        let mut selected = SelectedModsFolder { folder, imported: None, deferred: false };
        if scan.has_candidates() {
            if !confirm_import(&scan) {
                selected.deferred = true;
                return Ok(Some(selected));
            }
            selected.imported = Some(organization::execute_import(&scan, &selected.folder.path)?);
        }
        directories::ensure_default_character_folders(&selected.folder.path, &id)?;
        Ok(Some(selected))
    })
}

fn confirm_import(scan: &organization::ImportScan) -> bool {
    let targets = scan.target_characters();
    let preview = if targets.is_empty() {
        String::new()
    } else {
        t!("backend.ipc.games.organizationTargets", path = targets[..targets.len().min(8)].join("、"))
    };
    let (categories, mods) = (scan.categories.len(), scan.mod_count());
    dialogs::show(Message {
        kind: MessageKind::Question,
        title: t!("backend.ipc.games.legacyFoldersDetected"),
        message: t!("backend.ipc.games.legacyFoldersPlan", categoryCount = categories, modCount = mods),
        detail: t!("backend.ipc.games.legacyFoldersDetail", previewText = preview),
        buttons: vec![t!("backend.ipc.games.confirmOrganization"), t!("backend.ipc.games.deferOrganization")],
        default_id: 0,
        cancel_id: 1,
    }) == 0
}

/// Lets the user pick the game's program and saves it. Nothing when canceled.
pub fn select_game_path(game_id: Option<&str>) -> Result<Option<PathBuf>> {
    operation_log::observe_as("select-game-path", game_id, picked_file, || {
        let game = settings::settings_game(game_id)?;
        let info = settings::game_info(&game);
        let title = t!("backend.ipc.games.selectGameExecutable", executableHint = info.executable_hint);
        let Some(picked) = pick_program(title, None) else { return Ok(None) };
        let program = detection::resolve_game_path(&info.id, &picked)
            .ok_or_else(|| Error::msg(t!("backend.ipc.games.notThisGame", name = info.short_name)))?;
        settings::update_game(&info.id, |game| game.set("gamePath", &program))?;
        Ok(Some(program))
    })
}

/// Lets the user pick the publisher's launcher and saves it. Nothing when canceled.
pub fn select_official_launcher_path(game_id: Option<&str>) -> Result<Option<PathBuf>> {
    operation_log::run("select-official-launcher-path", game_id, || {
        let game = settings::settings_game(game_id)?;
        let id = game.id();
        let current = official_launcher::official_launcher(&game, settings::game_paths(&id).game.as_deref());
        let title = t!("backend.ipc.games.selectOfficialLauncher");
        let Some(picked) = pick_program(title, current) else { return Ok(None) };
        let known = official_launcher::is_official_launcher(&id, &picked);
        ensure!(known, t!("backend.games.launch.officialLauncherInvalid"));
        settings::update_game(&id, |game| game.set("officialLauncherPath", &picked))?;
        Ok(Some(picked))
    })
}

/// Looks for the game and its Mods, saves what was missing and returns what to say about it.
pub fn auto_detect_paths(game_id: Option<&str>) -> Result<String> {
    operation_log::run("auto-detect-paths", game_id, || {
        let game = settings::settings_game(game_id)?;
        let id = game.id();
        let Some(candidates) = detection::game_path_candidates(&id) else {
            return Ok(t!("backend.ipc.games.gameDetectionUnsupported", name = game.text("name")));
        };
        let mut found = Vec::new();
        if !Path::new(&game.text("gamePath")).exists() {
            let there = candidates.iter().filter(|file| file.exists());
            if let Some(program) = there.filter_map(|file| detection::resolve_game_path(&id, file)).next() {
                settings::update_game(&id, |game| game.set("gamePath", program))?;
                found.push(t!("backend.games.pathWarning.gamePathLabel"));
            }
        }
        if id == definitions::ARKNIGHTS {
            arknights::service::initialize();
        }
        // Mods someone already keeps for the XXMI Launcher go on where they are.
        let own = game.text("modFolderPath");
        let unused = own.is_empty() || data_paths::is_unused_default_mods_path(Path::new(&own), &id);
        if definitions::importer(&id).is_some() && unused {
            let mut adopted = settings::settings_game(Some(&id))?;
            if migration::find_launcher_settings(&mut adopted) {
                let game = settings::update_game(&id, |game| *game = adopted)?;
                directories::ensure_default_character_folders(Path::new(&game.text("modFolderPath")), &id)?;
                found.push(t!("backend.paths.mods"));
            }
        }
        Ok(if found.is_empty() {
            t!("backend.ipc.games.pathsNotDetected")
        } else {
            t!("backend.ipc.games.pathsDetected", path = found.join("、"))
        })
    })
}

/// Whether the game itself runs, whoever started it.
pub fn game_is_running(game_id: &str) -> bool {
    crate::games::running_programs::is_game_running(game_id)
}

/// Starts the active game. `game_id` is the one the page showed.
pub fn launch_game(request: LaunchRequest, game_id: Option<&str>) -> Result<LaunchResult> {
    operation_log::run("launch-game", json!({ "gameId": game_id, "mode": request }), || {
        crate::games::launch::launch(request, game_id)
    })
}

/// Switches one of several loaders of a game on or off.
pub fn game_set_loader_enabled(game_id: &str, loader_id: &str, enabled: bool) -> Result<()> {
    operation_log::run("game:set-loader-enabled", json!({ "gameId": game_id, "enabled": enabled, "loader": loader_id }), || {
        ensure!(!xxmi::is_busy(), t!("settings.mi.busy"));
        loaders::set_enabled(game_id, loader_id, enabled)?;
        system::capability_query::invalidate();
        Ok(())
    })
}

pub fn game_hotkeys(game_id: Option<&str>, loader: HotkeyLoader) -> Result<LoaderHotkeys> {
    operation_log::run("game:hotkeys", json!({ "gameId": game_id, "loader": loader }), || {
        loader_hotkeys::status(&settings::settings_game(game_id)?.id(), loader)
    })
}

/// Binds a key of a loader, or restores its own one.
pub fn game_set_hotkey(
    game_id: Option<&str>,
    loader: HotkeyLoader,
    id: &str,
    chord: Option<&Chord>,
) -> Result<LoaderHotkeys> {
    let input = json!({ "gameId": game_id, "loader": loader, "id": id, "key": chord.map(|chord| &chord.key) });
    operation_log::run("game:set-hotkey", input, || {
        loader_hotkeys::set(&settings::settings_game(game_id)?.id(), loader, id, chord)
    })
}

pub fn pak_status(game_id: &str) -> Result<PakStatus> {
    operation_log::run("pak:status", game_id, || pak::status(game_id))
}

pub fn pak_install_aurora(game_id: &str) -> Result<()> {
    operation_log::run("pak:install-aurora", game_id, || pak::install_aurora(game_id))
}

/// Lets the user pick the loader. Nothing when canceled.
pub fn pak_select_loader(game_id: &str) -> Result<Option<PakStatus>> {
    operation_log::run("pak:select-loader", game_id, || {
        ensure!(definitions::is_pak_game(game_id), t!("backend.pak.unsupported"));
        let title = t!("backend.pak.selectLoader", name = pak::aurora::EXECUTABLE);
        match pick_program(title, None) {
            Some(file) => pak::select_loader(game_id, Some(&file)).map(Some),
            None => Ok(None),
        }
    })
}

/// Goes back to the loader that was found.
pub fn pak_reset_loader(game_id: &str) -> Result<PakStatus> {
    operation_log::run("pak:reset-loader", game_id, || pak::select_loader(game_id, None))
}

pub fn pak_open_mods_folder(game_id: &str) -> Result<()> {
    operation_log::run("pak:open-mods-folder", game_id, || system::files::open_path(&pak::status(game_id)?.mods.root))
}

pub fn pak_open_loader_page(game_id: &str) -> Result<()> {
    operation_log::run("pak:open-loader-page", game_id, || {
        ensure!(definitions::is_pak_game(game_id), t!("backend.pak.unsupported"));
        system::files::open_url(pak::aurora::PAGE)
    })
}

/// Takes Mods that were left in the game's folder out of it.
pub fn pak_restore_game(game_id: &str) -> Result<PakStatus> {
    operation_log::run("pak:restore-game", game_id, || pak::restore(game_id))
}

pub fn apmi_status() -> ApmiStatus {
    promilia::service::status()
}

pub fn apmi_install() -> Result<ApmiStatus> {
    operation_log::run("apmi:install", (), promilia::service::install)
}

pub use bridge::supports as supports_steam_bridge;

/// The state of the Steam bridge. `options` are choices not applied yet.
pub fn steam_bridge_status(game_id: &str, options: Option<&SteamBridgeOptions>) -> Result<SteamBridgeStatus> {
    operation_log::run("steam-bridge:status", json!({ "gameId": game_id }), || {
        bridge::status(game_id, options.unwrap_or(&SteamBridgeOptions::default()))
    })
}

/// Asks, then sets the bridge up for a game or for all of them. Nothing when canceled.
pub fn steam_bridge_apply(game_id: &str, options: &SteamBridgeOptions, all: bool) -> Result<Option<SteamBridgeChange>> {
    operation_log::run("steam-bridge:apply", json!({ "gameId": game_id }), || bridge::apply(game_id, options, all))
}

/// Asks, then removes the bridge of a game. Nothing when canceled.
pub fn steam_bridge_restore(game_id: &str) -> Result<Option<SteamBridgeChange>> {
    operation_log::run("steam-bridge:restore", json!({ "gameId": game_id }), || bridge::restore(game_id))
}

/// Lets the user pick the publisher's launcher for the bridge. Nothing when canceled.
pub fn steam_bridge_select_launcher(game_id: &str) -> Result<Option<String>> {
    operation_log::run("steam-bridge:select-launcher", json!({ "gameId": game_id }), || {
        bridge::select_launcher(game_id)
    })
}

pub fn steam_bridge_open_library(game_id: &str, app_id: Option<u32>) -> Result<()> {
    operation_log::run("steam-bridge:open-library", json!({ "gameId": game_id }), || {
        system::files::open_url(&bridge::library_url(game_id, app_id)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_the_active_game_leaves_a_visible_one_active() {
        let Value::Object(fields) = json!({ "activeGameId": "a", "games": [
            { "id": "a" }, { "id": "b", "hidden": true }, { "id": "c" }, { "id": "d" }
        ] }) else {
            unreachable!()
        };
        let mut config = Config(fields);
        assert_eq!(set_hidden(&mut config, "a", true, Some("d")).unwrap(), "d");
        assert_eq!(set_hidden(&mut config, "d", true, Some("b")).unwrap(), "c", "a hidden game never becomes active");
        assert!(set_hidden(&mut config, "c", true, None).is_err());
        assert_eq!(set_hidden(&mut config, "a", false, None).unwrap(), "c");
        assert!(set_hidden(&mut config, "x", true, None).is_err());
    }

    #[test]
    fn a_name_becomes_an_id() {
        assert_eq!(id_of("My Game 2!"), "my-game-2-");
    }
}
