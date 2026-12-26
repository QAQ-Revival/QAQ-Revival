//! Starting a game: which loader brings it up, what each of them needs first, and what is taken back when a start
//! fails.

use super::{
    arknights,
    definitions::{self, ENDFIELD, GENSHIN_IMPACT, LaunchMode, WUTHERING_WAVES},
    endfield::{better, efmr::EfmrLaunch, hdr, service as endfield},
    enhance::service as enhance,
    genshin::{anticrash, diagnostics},
    importers::{files, service as importers},
    official_launcher, pak, promilia, settings, wuwa,
};
use crate::{
    characters::libraries,
    install::xxmi,
    mods::loaders::{self, StartGame},
    overlay::keypress,
    persist,
    prelude::*,
    support::task::Solo,
    system,
};

/// What the user asked to start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LaunchRequest {
    /// The game with the loaders that are on.
    #[default]
    #[serde(rename = "DIRECT")]
    Direct,
    /// The publisher's launcher, without anything of the manager's.
    #[serde(rename = "OFFICIAL")]
    Official,
    /// The mode the game is configured for.
    #[serde(rename = "CONFIGURED")]
    Configured,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchResult {
    /// Something to say once about a start that went through.
    pub notice: Option<String>,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.games.launch.{key}")))
}

/// Several things can be worth saying about one launch.
fn notices(all: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let all: Vec<String> = all.into_iter().flatten().filter(|notice| !notice.is_empty()).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// Starts the active game. `game_id` is the one the page showed; when another one is active nothing starts.
pub fn launch(request: LaunchRequest, game_id: Option<&str>) -> Result<LaunchResult> {
    static LAUNCHING: Solo = Solo::new();
    let _launching = LAUNCHING.begin().ok_or_else(|| failure("launchInProgress"))?;
    // The game must not read a library whose folders are moving.
    libraries::settled();
    let result = launch_active(request, game_id);
    if let Err(error) = &result {
        error!("Launch error: {error:#}");
    }
    result.map(|notice| LaunchResult { notice })
}

/// The game to start, as configured.
struct Game {
    id: String,
    config: GameConfig,
    /// The game's program, whether or not it exists.
    program: Option<PathBuf>,
}

impl Game {
    fn program(&self) -> Result<&Path> {
        let program = self.program.as_deref().filter(|program| program.exists());
        program.ok_or_else(|| failure("gamePathNotSetOrInvalid"))
    }

    /// The user's own words for the game.
    fn args(&self) -> Vec<String> {
        system::windows::parse_launch_args(&self.config.text("launchArgs"))
    }

    /// The launcher process Endfield's GRYPHLINK build insists on.
    fn launch_parent(&self) -> Option<PathBuf> {
        official_launcher::endfield_launch_parent(&self.config, self.program.as_deref())
    }

    /// An Endfield HDR output this launch goes without, said once with the result.
    fn hdr_notice(&self, launcher: hdr::Launcher) -> Option<String> {
        if self.id == ENDFIELD { hdr::skipped(launcher) } else { None }
    }
}

/// The mode a request comes down to.
fn mode_of(request: LaunchRequest, game: &GameConfig) -> Result<LaunchMode> {
    let direct = definitions::direct_launch_mode(game);
    match request {
        // These two follow from switches of the game, which its configured mode does not know about.
        LaunchRequest::Configured if !matches!(direct, Some(LaunchMode::Efmr | LaunchMode::WwmiDx12)) => {
            Ok(LaunchMode::parse(&game.text("launchMode")).unwrap_or_default())
        }
        _ => direct.ok_or_else(|| failure("quickLaunchUnsupported")),
    }
}

fn launch_active(request: LaunchRequest, game_id: Option<&str>) -> Result<Option<String>> {
    let config = settings::active_game().ok_or_else(|| failure("quickLaunchUnsupported"))?;
    let id = config.id();
    ensure!(game_id.is_none_or(|shown| shown == id), failure("gameChanged"));
    let game = Game { program: settings::game_paths(&id).game, config, id };
    if request == LaunchRequest::Official {
        return open_official_launcher(&game).map(|()| None);
    }
    if !loaders::primary_enabled(&game.id) {
        // The loader of the game's own launch mode is off, so its bridges and its HDR add-on stay out and keep their
        // settings. The game starts by itself with the loaders that are on.
        start_without_primary_loader(&game)?;
        return Ok(game.hdr_notice(hdr::Launcher::Other));
    }
    let mode = mode_of(request, &game.config)?;
    if mode != LaunchMode::Vanilla && definitions::direct_launch_mode(&game.config) != Some(mode) {
        let name = game.config.text("name");
        bail!(t!("backend.games.launch.gameLaunchModeUnsupported", name = name, resolvedLaunchMode = mode));
    }
    if game.id == ENDFIELD {
        hdr::prepare_launch(match mode {
            LaunchMode::Efmi => hdr::Launcher::Efmi,
            LaunchMode::Efmr => hdr::Launcher::Efmr,
            _ => hdr::Launcher::Other,
        })?;
    }
    match mode {
        LaunchMode::Arknights => arknights::service::launch().map(|launched| launched.notice),
        LaunchMode::WwmiDx12 => {
            // The add-on reads the Core in the importer's folder.
            ensure_importer(&game.id)?;
            persist::service::prepare(&game.id, Default::default())?;
            let enhanced = enhance::prepare_launch(&game.id);
            let launched = wuwa::dx12::launch(&game.args())?;
            Ok(notices([Some(launched.notice), enhanced.notice]))
        }
        LaunchMode::Efmr => launch_efmr(&game),
        LaunchMode::Pak => pak::launch(&game.id),
        LaunchMode::Apmi => {
            // Installed first: the bridges below write into its folder and need its d3dx.ini.
            promilia::service::prepare_launch()?;
            persist::service::prepare(&game.id, Default::default())?;
            keypress::ensure_bridge_for_active_game()?;
            promilia::service::launch(&game.args())?;
            Ok(None)
        }
        LaunchMode::Vanilla => {
            keypress::ensure_bridge_for_active_game()?;
            start_without_primary_loader(&game).map(|()| None)
        }
        LaunchMode::Gimi | LaunchMode::Efmi | LaunchMode::Zzmi | LaunchMode::Wwmi | LaunchMode::Srmi => {
            launch_importer(&game)
        }
    }
}

/// Never prepares loaders, bridges, random copies or Mod arguments.
fn open_official_launcher(game: &Game) -> Result<()> {
    loaders::cancel_launch(&game.id);
    if definitions::is_pak_game(&game.id)
        && let Err(error) = pak::restore(&game.id)
    {
        // Mods of a run that only just ended may still be in the game.
        warn!("[Pak] Mods stay in the game for this start: {error:#}");
    }
    let launcher = official_launcher::official_launcher(&game.config, game.program.as_deref())
        .ok_or_else(|| failure("officialLauncherMissing"))?;
    start_in_its_folder(&launcher, false)
}

fn start_in_its_folder(program: &Path, elevated: bool) -> Result<()> {
    let folder = program.parent().unwrap_or(program);
    let none: [&str; 0] = [];
    if elevated {
        system::launch::start_elevated(program, folder, &none)
    } else {
        system::launch::start(program, folder, &none)
    }
}

/// Loaders that wait for the game. They are called off unless it starts.
struct Waiting<'a>(Option<&'a str>);

impl<'a> Waiting<'a> {
    fn new(game_id: &'a str, start_game: Option<&StartGame>) -> Result<(Self, bool)> {
        let started = loaders::prepare_launch(game_id, start_game)?;
        Ok((Self(Some(game_id)), started))
    }

    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(game_id) = self.0 {
            loaders::cancel_launch(game_id);
        }
    }
}

/// Starts the game without the loader of its own launch mode. The GRYPHLINK build of Endfield refuses a direct start
/// ("open the game through the official launcher"), so a loader that is on starts it under the launcher's
/// `Games.exe`; with no such loader the official launcher is opened instead and the loaders keep watching.
fn start_without_primary_loader(game: &Game) -> Result<()> {
    let program = game.program()?;
    if game.id == ENDFIELD && let Some(be) = better::prepare(program)? {
        // EFF waits for this same process. Do not also ask it to start a second game.
        let (waiting, _) = Waiting::new(&game.id, None)?;
        be.start(program, game.launch_parent(), game.args())?;
        waiting.keep();
        return Ok(());
    }
    let start_game = game.launch_parent().map(|launch_parent| StartGame { launch_parent });
    let (waiting, started) = Waiting::new(&game.id, start_game.as_ref())?;
    if started {
        info!("A Mod loader started the game under the official launcher's process");
    } else if start_game.is_some() {
        let launcher = official_launcher::official_launcher(&game.config, Some(program))
            .ok_or_else(|| failure("officialLauncherMissing"))?;
        info!("Opening the official launcher, the game must start under it: {}", launcher.display());
        start_in_its_folder(&launcher, false)?;
    } else {
        info!("Launching without the primary Mod loader: {}", program.display());
        start_in_its_folder(program, true)?;
    }
    waiting.keep();
    Ok(())
}

fn launch_efmr(game: &Game) -> Result<Option<String>> {
    let program = game.program()?;
    let be = better::prepare(program)?;
    let efmr = endfield::efmr();
    // Installed first: the bridges below write into its folder and need its d3dx.ini.
    efmr.prepare_launch()?;
    keypress::ensure_bridge_for_active_game()?;
    // The other loaders watch the game's program and load from their own data folders.
    let (waiting, _) = Waiting::new(&game.id, None)?;
    let mut enhanced = enhance::prepare_launch(&game.id);
    enhanced.libraries.extend(be.as_ref().map(better::Plan::host));
    info!("Launching through EFMR: {}", program.display());
    let launched = efmr.launch(&EfmrLaunch {
        game_path: program.into(),
        launch_parent: game.launch_parent(),
        arguments: game.args(),
        libraries: enhanced.libraries,
    })?;
    waiting.keep();
    let skipped = launched.skipped.map(|code| {
        if be.is_some() { t!("desktop.better.skipped", code = code) } else { t!("backend.enhance.notLoaded", code = code) }
    });
    Ok(notices([game.hdr_notice(hdr::Launcher::Efmr), enhanced.notice, skipped]))
}

/// Installs the importer into its folder when it is not there yet.
fn ensure_importer(game_id: &str) -> Result<()> {
    if files::is_installed(&importers::importer_root(game_id)?, game_id) { Ok(()) } else { xxmi::install(game_id) }
}

/// Genshin Impact's own changes for a start. They are taken back unless the game starts.
struct GenshinSession(Option<anticrash::Preparation>);

impl GenshinSession {
    fn new(game: &Game) -> Result<Self> {
        if game.id != GENSHIN_IMPACT {
            return Ok(Self(None));
        }
        // The check and the custom runtime look into the importer's folder.
        ensure_importer(&game.id)?;
        if game.config.flag("genshinPreflightEnabled", false) {
            let report = diagnostics::check(&game.config, false)?;
            if report.summary.errors > 0 {
                let errors = report.checks.iter().filter(|check| check.level == diagnostics::CheckLevel::Error);
                let titles: Vec<&str> = errors.take(3).map(|check| check.title.as_str()).collect();
                bail!(t!("backend.games.launch.genshinPreflightFailed", path = titles.join("、")));
            }
        }
        anticrash::prepare_launch(&game.config).map(Self)
    }

    fn keep(mut self) -> Option<String> {
        let prepared = self.0.take()?;
        anticrash::watch_game_exit(&prepared);
        Some(prepared.notice)
    }
}

impl Drop for GenshinSession {
    fn drop(&mut self) {
        if self.0.is_some() {
            let cleanup = anticrash::cleanup(false, false);
            if !cleanup.cleaned {
                warn!("[Genshin] The start failed and not everything could be taken back yet: {}", cleanup.notes.join("；"));
            }
        }
    }
}

fn launch_importer(game: &Game) -> Result<Option<String>> {
    let be = if game.id == ENDFIELD { better::prepare(game.program()?)? } else { None };
    let session = GenshinSession::new(game)?;
    let mut options =
        importers::Options { args: game.args(), parent: game.launch_parent(), ..Default::default() };
    if let Some(prepared) = &session.0 {
        options.replace = prepared.launch.replace.clone();
        options.hook = prepared.launch.method.and_then(|method| match method {
            anticrash::InjectMode::Default => None,
            method => Some(method == anticrash::InjectMode::Hook),
        });
        options.manual = prepared.launch.manual;
    }
    // Installed first: the bridges below write into its folder and need its d3dx.ini.
    let plan = importers::prepare_launch(&game.config, game.program.as_deref(), &options)?;
    keypress::ensure_bridge_for_active_game()?;
    // The other loaders watch the game's program and load from their own data folders.
    let (waiting, _) = Waiting::new(&game.id, None)?;
    // OptiScaler sits beside Wuthering Waves itself, whichever loader starts it.
    let enhanced = (game.id == WUTHERING_WAVES).then(|| enhance::prepare_launch(&game.id));
    let earlier = if game.id == ENDFIELD { hdr::libraries() } else { Vec::new() };
    info!("Launching through the importer: {}", plan.request.program.display());
    let launched = importers::launch(&plan, earlier, be.iter().map(better::Plan::host).collect())?;
    waiting.keep();
    Ok(notices([
        game.hdr_notice(hdr::Launcher::Efmi),
        plan.notice,
        session.keep(),
        enhanced.and_then(|enhanced| enhanced.notice),
        launched.skipped.map(|code| t!("backend.importers.libraryNotLoaded", code = code)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::definitions::{ARKNIGHTS, AZUR_PROMILIA};

    fn game(value: Value) -> GameConfig {
        let Value::Object(fields) = value else { unreachable!() };
        GameConfig(fields)
    }

    #[test]
    fn the_switches_of_a_game_decide_over_its_configured_mode() {
        use LaunchRequest::{Configured, Direct};
        let mode = |request, value| mode_of(request, &game(value)).ok();
        let efmi = json!({ "id": ENDFIELD, "launchMode": "EFMI" });
        assert_eq!(mode(Configured, efmi.clone()), Some(LaunchMode::Efmi));
        let efmr = json!({ "id": ENDFIELD, "launchMode": "EFMI", "primaryLoader": "efmr" });
        assert_eq!((mode(Configured, efmr.clone()), mode(Direct, efmr)), (Some(LaunchMode::Efmr), Some(LaunchMode::Efmr)));
        let own = json!({ "id": "custom", "launchMode": "VANILLA" });
        assert_eq!((mode(Configured, own.clone()), mode(Direct, own)), (Some(LaunchMode::Vanilla), None));
        assert_eq!(mode(Direct, json!({ "id": AZUR_PROMILIA })), Some(LaunchMode::Apmi));
        assert_eq!(mode(Direct, json!({ "id": ARKNIGHTS })), Some(LaunchMode::Arknights));
    }

    #[test]
    fn everything_worth_saying_is_said_once() {
        assert_eq!(notices([None, Some(String::new())]), None);
        assert_eq!(notices([Some("a".into()), None, Some("b".into())]).as_deref(), Some("a b"));
    }
}
