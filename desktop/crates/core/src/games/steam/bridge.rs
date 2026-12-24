//! The Steam bridge: asks the external program for the state of a game and lets it install or remove itself.

use std::{
    fs, io,
    os::windows::process::CommandExt as _,
    process::{Command, Stdio},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::{
    dialogs::{self, Message, MessageKind},
    games::{
        definitions::{ENDFIELD, WUTHERING_WAVES},
        settings,
    },
    json_store,
    prelude::*,
    support::task::{Solo, Timer},
};

/// The games the bridge knows: name and app of Steam.
const GAMES: [(&str, &str, u32); 2] = [(ENDFIELD, "终末地", 4732690), (WUTHERING_WAVES, "鸣潮", 3513350)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMethod {
    Official,
    #[default]
    Qaqr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelId {
    #[default]
    Official,
    Bilibili,
}

/// What the user chose. A missing field leaves the choice to the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamBridgeOptions {
    pub launch_method: Option<LaunchMethod>,
    pub channel_id: Option<ChannelId>,
    pub launcher: Option<String>,
    pub qaqr_steam_managed: Option<bool>,
    pub auto_sync: Option<bool>,
}

/// One game as the program reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamGameStatus {
    pub game_id: String,
    pub game_path: Option<String>,
    /// Empty when Steam was not found.
    pub steam_root: Option<String>,
    pub installed: bool,
    /// `enabled` once everything is in place.
    pub phase: Option<String>,
    pub account_known: bool,
    pub owned: bool,
    pub account_error: Option<String>,
    pub client_ready: bool,
    pub client_status: Option<String>,
    pub metadata_ready: bool,
    pub options: SteamBridgeOptions,
    pub error: Option<String>,
}

/// The last automatic synchronisation that had something to say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamAutomation {
    pub success: bool,
    pub changed: bool,
    pub deferred: bool,
    pub message: Option<String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    /// Milliseconds since 1970.
    pub checked_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamBridgeStatus {
    pub game: SteamGameStatus,
    pub automation: Option<SteamAutomation>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamBridgeChange {
    pub message: Option<String>,
    pub warnings: Vec<String>,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.steamBridge.{key}")))
}

fn game_info(game_id: &str) -> Result<&'static (&'static str, &'static str, u32)> {
    GAMES.iter().find(|game| game.0 == game_id).ok_or_else(|| failure("unsupportedGame"))
}

fn check_launcher(launcher: &str) -> Result<()> {
    let program = Path::new(launcher);
    let named = program.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    let plain = launcher.len() <= 4096 && !launcher.contains(['\0', '\r', '\n']);
    ensure!(launcher.is_empty() || plain && named && program.is_absolute(), failure("launcherPathRequired"));
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Action {
    Status,
    Apply,
    Restore,
    AutoSync,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
struct GameRequest<'a> {
    game_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    game: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    qaqr_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    qaqr_user_data: Option<&'a Path>,
    launch_method: Option<LaunchMethod>,
    channel_id: Option<ChannelId>,
    launcher: Option<&'a str>,
    qaqr_steam_managed: Option<bool>,
    auto_sync: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Request<'a> {
    action: Action,
    games: Vec<GameRequest<'a>>,
}

/// What the program answers, for every action.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Answer {
    success: bool,
    error: Option<String>,
    progress: Option<String>,
    message: Option<String>,
    warnings: Option<Vec<String>>,
    changed: bool,
    deferred: bool,
    games: Vec<SteamGameStatus>,
}

impl Answer {
    /// The answer of an action that has to succeed.
    fn accepted(self) -> Result<Self> {
        ensure!(self.success, self.error.unwrap_or_else(|| t!("backend.steamBridge.operationIncomplete")));
        Ok(self)
    }
}

fn request<'a>(game_id: &'a str, options: &'a SteamBridgeOptions) -> Result<GameRequest<'a>> {
    let launcher = options.launcher.as_deref().unwrap_or_default();
    check_launcher(launcher)?;
    settings::settings_game(Some(game_id))?;
    Ok(GameRequest {
        game_id,
        game: settings::game_paths(game_id).game,
        // The name shortcuts know, not a random copy this process may run as.
        qaqr_path: Some(paths::install_dir().join("QAQ-Revival.exe")),
        qaqr_user_data: Some(paths::profile_dir()),
        launch_method: options.launch_method,
        channel_id: if game_id == WUTHERING_WAVES { Some(ChannelId::Official) } else { options.channel_id },
        launcher: Some(launcher).filter(|launcher| !launcher.is_empty()),
        qaqr_steam_managed: options.qaqr_steam_managed,
        auto_sync: options.auto_sync,
    })
}

fn program() -> PathBuf {
    match paths::repository() {
        Some(repository) => repository.join(r"app\resources\steam-bridge\steam-bridge.exe"),
        None => paths::resources_dir().join(r"steam-bridge\steam-bridge.exe"),
    }
}

/// Hands the program a request in a file and reads its answer from another one.
fn run(program: &Path, request: &Request) -> Result<Answer> {
    const LIMIT: u64 = 1024 * 1024;
    ensure!(program.exists(), failure("componentMissing"));
    let folder = paths::profile_dir().join("steam-bridge-requests").join(format!("request-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&folder)?;
    let (input, output) = (folder.join("request.json"), folder.join("result.json"));
    let result = (|| {
        json_store::write(&input, request)?;
        let mut child = Command::new(program)
            .arg("--api")
            .args([&input, &output])
            .env("QAQR_USER_DATA", paths::profile_dir())
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // An installation is never ended while it commits or puts its backup back.
        let deadline = (request.action == Action::Status).then(|| Instant::now() + Duration::from_secs(45));
        let ended = loop {
            if let Some(status) = child.try_wait()? {
                break status.success();
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            thread::sleep(Duration::from_millis(50));
        };
        ensure!(fs::metadata(&output).is_ok_and(|data| data.len() <= LIMIT), failure("resultMissing"));
        let answer: Answer = json_store::read(&output)?;
        if !answer.success && answer.error.is_none() {
            // It ended between two steps; the last one it reported is all there is to say.
            bail!(answer.progress.unwrap_or_else(|| t!("backend.steamBridge.operationIncomplete")));
        }
        ensure!(ended || !answer.success, failure("processFailed"));
        Ok(answer)
    })();
    let _ = fs::remove_dir_all(&folder);
    result
}

/// The program changes something. Everything else is refused then.
static CHANGING: Solo = Solo::new();
static AUTOMATION: Mutex<Option<SteamAutomation>> = Mutex::new(None);

fn automation() -> MutexGuard<'static, Option<SteamAutomation>> {
    AUTOMATION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The state of a game. `options` are choices not applied yet.
pub fn status(game_id: &str, options: &SteamBridgeOptions) -> Result<SteamBridgeStatus> {
    game_info(game_id)?;
    ensure!(!CHANGING.is_busy(), failure("checkInProgress"));
    let request = Request { action: Action::Status, games: vec![request(game_id, options)?] };
    let answer = run(&program(), &request)?.accepted()?;
    let game = answer.games.into_iter().next().ok_or_else(|| failure("resultMissing"))?;
    Ok(SteamBridgeStatus { game, automation: automation().clone() })
}

fn change(action: Action, ids: &[&str], games: Vec<GameRequest>) -> Result<Option<SteamBridgeChange>> {
    let _changing = CHANGING.begin().ok_or_else(|| failure("operationInProgress"))?;
    let names: Vec<&str> = ids.iter().filter_map(|id| Some(game_info(id).ok()?.1)).collect();
    let label = if action == Action::Restore { "restoreAction" } else { "applyAction" };
    let answer = dialogs::show(Message {
        kind: MessageKind::Question,
        title: t!("backend.steamBridge.title"),
        message: t!(
            "backend.steamBridge.confirmOperation",
            label = t!(format!("backend.steamBridge.{label}")),
            path = names.join("、")
        ),
        detail: t!("backend.steamBridge.confirmationDetail"),
        buttons: vec![t!("common.actions.cancel"), t!("backend.steamBridge.continue")],
        default_id: 0,
        cancel_id: 0,
    });
    if answer != 1 {
        return Ok(None);
    }
    let answer = run(&program(), &Request { action, games })?.accepted()?;
    Ok(Some(SteamBridgeChange { message: answer.message, warnings: answer.warnings.unwrap_or_default() }))
}

/// Asks, then sets the bridge up for a game, or for all of them with what is known of the others.
pub fn apply(game_id: &str, options: &SteamBridgeOptions, all: bool) -> Result<Option<SteamBridgeChange>> {
    game_info(game_id)?;
    let ids: Vec<&str> = if all { GAMES.iter().map(|game| game.0).collect() } else { vec![game_id] };
    let unchosen = SteamBridgeOptions::default();
    let games = ids.iter().map(|id| request(id, if *id == game_id { options } else { &unchosen }));
    let games = games.collect::<Result<Vec<_>>>()?;
    change(Action::Apply, &ids, games)
}

/// Asks, then removes the bridge of a game.
pub fn restore(game_id: &str) -> Result<Option<SteamBridgeChange>> {
    game_info(game_id)?;
    change(Action::Restore, &[game_id], vec![GameRequest { game_id, ..Default::default() }])
}

/// Lets the user pick the publisher's launcher. Nothing when canceled.
pub fn select_launcher(game_id: &str) -> Result<Option<String>> {
    game_info(game_id)?;
    let picked = dialogs::pick_file(&dialogs::PickOptions {
        title: t!("backend.steamBridge.chooseOfficialLauncher"),
        filters: vec![dialogs::FileFilter {
            name: t!("backend.steamBridge.launcherFilter"),
            extensions: vec!["exe".into()],
        }],
        ..Default::default()
    });
    let Some(picked) = picked.map(|file| file.to_string_lossy().into_owned()) else { return Ok(None) };
    check_launcher(&picked)?;
    Ok(Some(picked))
}

/// The page of a game in the Steam library.
pub fn library_url(game_id: &str) -> Result<String> {
    Ok(format!("steam://nav/games/details/{}", game_info(game_id)?.2))
}

/// Brings installed bridges up to date. Returns how long to leave the program alone afterwards.
fn auto_sync() -> Option<Duration> {
    const LATER: Duration = Duration::from_secs(300);
    let _changing = CHANGING.begin()?;
    let games = GAMES.map(|game| GameRequest {
        game_id: game.0,
        qaqr_user_data: Some(paths::profile_dir()),
        ..Default::default()
    });
    let now = chrono::Utc::now().timestamp_millis();
    let answer = match run(&program(), &Request { action: Action::AutoSync, games: games.into() }) {
        Ok(answer) => answer,
        Err(error) => {
            let error = Some(format!("{error:#}"));
            *automation() = Some(SteamAutomation { error, checked_at: now, ..Default::default() });
            return Some(LATER);
        }
    };
    let warnings = answer.warnings.unwrap_or_default();
    let mut last = automation();
    if !answer.success || answer.changed || answer.deferred || !warnings.is_empty() {
        *last = Some(SteamAutomation {
            success: answer.success,
            changed: answer.changed,
            deferred: answer.deferred,
            message: answer.message,
            warnings,
            error: answer.error,
            checked_at: now,
        });
    } else if !last.as_ref().is_some_and(|last| last.changed) {
        *last = None;
    }
    (!answer.success || answer.changed).then_some(LATER)
}

/// Looks every minute whether an installed bridge has to be brought up to date. It stops with the program.
pub fn initialize() {
    let mut next = Instant::now() + Duration::from_secs(20);
    Timer::every("steam-bridge", Duration::from_secs(20), move || {
        if Instant::now() >= next {
            next = Instant::now() + auto_sync().unwrap_or(Duration::from_secs(60));
        }
    })
    .forget();
    // Requests of a manager that was ended in the middle of one.
    let left = paths::profile_dir().join("steam-bridge-requests");
    if let Err(error) = fs::remove_dir_all(&left)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!("{}: {error}", left.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_have_the_names_the_program_reads() {
        let options = SteamBridgeOptions {
            launch_method: Some(LaunchMethod::Qaqr),
            auto_sync: Some(false),
            launcher: Some(r"C:\L\Launcher.exe".into()),
            ..Default::default()
        };
        let request = Request {
            action: Action::AutoSync,
            games: vec![GameRequest {
                game_id: ENDFIELD,
                launch_method: options.launch_method,
                launcher: options.launcher.as_deref(),
                auto_sync: options.auto_sync,
                qaqr_user_data: Some(Path::new("U")),
                ..Default::default()
            }],
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({ "Action": "auto-sync", "Games": [{ "GameId": "endfield", "QaqrUserData": "U", "LaunchMethod": "qaqr",
                "ChannelId": null, "Launcher": r"C:\L\Launcher.exe", "QaqrSteamManaged": null, "AutoSync": false }] })
        );
        for refused in ["launcher.exe", r"C:\a.bat", "C:\\a\n.exe"] {
            assert!(check_launcher(refused).is_err());
        }
        assert!(check_launcher("").is_ok() && check_launcher(r"C:\a b\L.EXE").is_ok());
    }

    #[test]
    fn the_answer_is_read_and_the_request_removed() {
        let folder = tempfile::tempdir().unwrap();
        let script = |name: &str, answer: &str| {
            let file = folder.path().join(name);
            // `%3` is the file for the answer.
            fs::write(&file, format!("@echo off\r\n>\"%~3\" echo {answer}\r\n")).unwrap();
            file
        };
        let request = || Request { action: Action::Status, games: Vec::new() };
        let answer = r#"{"success":true,"games":[{"gameId":"endfield","phase":null,"steamRoot":"","options":{"launchMethod":"qaqr","channelId":"bilibili","launcher":"","qaqrSteamManaged":true,"autoSync":true}}]}"#;
        let answer = run(&script("ok.cmd", answer), &request()).unwrap().accepted().unwrap();
        assert_eq!(answer.games[0].options.channel_id, Some(ChannelId::Bilibili));
        let stopped = run(&script("stopped.cmd", r#"{"success":false,"progress":"halfway"}"#), &request());
        assert_eq!(stopped.unwrap_err().to_string(), "halfway");
        let refused = run(&script("no.cmd", r#"{"success":false,"error":"no"}"#), &request()).unwrap();
        assert_eq!(refused.accepted().unwrap_err().to_string(), "no");
        let requests = paths::profile_dir().join("steam-bridge-requests");
        assert_eq!(fs::read_dir(requests).unwrap().count(), 0);
    }
}
