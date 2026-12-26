//! The anti-error session: a start with changes that are taken back when the game exits.
//!
//! `genshin-anticrash/session.json` in the profile records every change before it is made, so
//! whichever manager runs next can undo them.

use std::{
    env, fs,
    io::{self, Write as _},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, TryLockError},
    time::{Duration, SystemTime},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use chrono::{SecondsFormat, Utc};

use super::{
    GAME_ID,
    diagnostics::{importer_folder, is_game_program, is_x64_program, same_path, small_file},
    firewall, junction,
};
use crate::{
    games::{importer_launch::RUNTIME, running_programs::running_programs, settings},
    install::component_packages::{Component, active_package},
    prelude::*,
    support::{
        hash::{sha256, sha256_file},
        task::CancelToken,
    },
    system::windows::is_process_elevated,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InjectMode {
    #[default]
    Default,
    Hook,
    Direct,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntiCrashSettings {
    /// Start a copy of the game under a random name.
    pub twin: bool,
    pub manual_start: bool,
    pub inject_mode: InjectMode,
    pub network_block: bool,
    pub original_dll: bool,
    pub custom_dll: bool,
}

/// A change of the settings. Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AntiCrashChange {
    pub twin: Option<bool>,
    pub manual_start: Option<bool>,
    pub inject_mode: Option<InjectMode>,
    pub network_block: Option<bool>,
    pub original_dll: Option<bool>,
    pub custom_dll: Option<bool>,
    /// An empty path goes back to the component shipped with the manager.
    pub custom_dll_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallRule {
    pub name: String,
    pub program: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalDllReport {
    pub path: PathBuf,
    /// False for a file that was there before the session.
    pub created: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DllSwapReport {
    pub path: PathBuf,
    pub source: PathBuf,
}

/// A session that is not taken back yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReport {
    pub created_at: String,
    pub twin_name: String,
    pub twin_path: PathBuf,
    /// The copy is still what the session made.
    pub twin_ready: bool,
    pub manual_start: bool,
    pub inject_mode: InjectMode,
    pub network_block: bool,
    pub rules: Vec<FirewallRule>,
    pub original_dll: Option<OriginalDllReport>,
    pub dll_swap: Option<DllSwapReport>,
    pub watcher_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntiCrashReport {
    /// Changes when anything in the report does.
    pub revision: String,
    pub settings: AntiCrashSettings,
    pub custom_dll_path: Option<PathBuf>,
    /// The custom component is the one shipped with the manager.
    pub custom_dll_path_is_default: bool,
    pub ready: bool,
    pub blockers: Vec<String>,
    pub elevated: bool,
    pub game_exe: PathBuf,
    pub session: Option<SessionReport>,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

/// What a start needs from its importer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchChange {
    /// The program to start instead of the game.
    pub replace: Option<PathBuf>,
    /// `Hook` or `Direct`; nothing leaves the importer's own way.
    pub method: Option<InjectMode>,
    /// The user starts the program; only the loader waits for it.
    pub manual: bool,
}

/// A prepared session. Pass it to [`watch_game_exit`] after the start, or call [`cleanup`] when there was none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preparation {
    pub twin_name: String,
    pub game_exe_name: String,
    pub launch: LaunchChange,
    pub rules: Vec<FirewallRule>,
    /// For the user, empty when there is nothing to say.
    pub notice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleanup {
    /// Nothing is left of the session.
    pub cleaned: bool,
    /// The game still runs, so nothing was tried.
    pub running: bool,
    pub notes: Vec<String>,
}

macro_rules! text {
    ($name:literal $(, $key:ident = $value:expr)*) => {
        t!(concat!("backend.genshinAnticrash.", $name) $(, $key = $value)*)
    };
}

const DLL_LIMIT: u64 = 64 << 20;
const PROGRAM_LIMIT: u64 = 1 << 30;

impl AntiCrashSettings {
    /// The settings in a game's configuration. Anything malformed counts as off.
    pub(super) fn of(game: &GameConfig) -> Self {
        let saved = game.value("genshinAntiError");
        let flag = |name: &str| saved.get(name) == Some(&Value::Bool(true));
        Self {
            twin: flag("twin"),
            manual_start: flag("manualStart"),
            inject_mode: saved.get("injectMode").and_then(|mode| InjectMode::deserialize(mode).ok()).unwrap_or_default(),
            network_block: flag("networkBlock"),
            original_dll: flag("originalDll"),
            custom_dll: flag("customDll"),
        }
    }

    fn change_anything(&self) -> bool {
        *self != Self::default()
    }
}

/// The custom component the user chose, empty for the one shipped with the manager.
pub(super) fn chosen_dll(game: &GameConfig) -> String {
    let path = game.value("genshinAntiError").get("customDllPath").and_then(Value::as_str).unwrap_or_default();
    path.trim().to_owned()
}

/// `settings` as the configuration keeps them.
pub(super) fn saved_settings(settings: &AntiCrashSettings, custom_dll_path: &str) -> impl Serialize {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Saved {
        #[serde(flatten)]
        settings: AntiCrashSettings,
        custom_dll_path: String,
    }
    Saved { settings: settings.clone(), custom_dll_path: custom_dll_path.to_owned() }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct OriginalDll {
    path: PathBuf,
    sha256: String,
    created: bool,
    /// A file that was there before and differs from the one of Windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    foreign: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DllSwap {
    path: PathBuf,
    before_sha256: String,
    after_sha256: String,
    backup: PathBuf,
    source: PathBuf,
}

/// `session.json`. Paths of things the session has not are empty.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Session {
    version: u32,
    id: String,
    created_at: String,
    game_exe: PathBuf,
    game_dir: PathBuf,
    game_exe_name: String,
    twin_name: String,
    twin_path: PathBuf,
    twin_sha256: String,
    /// The game looks for its data beside itself under its own name; this junction leads to it.
    twin_data_path: PathBuf,
    twin_data_target: PathBuf,
    original_dll: Option<OriginalDll>,
    dll_swap: Option<DllSwap>,
    manual_start: bool,
    inject_mode: InjectMode,
    rules: Vec<FirewallRule>,
    /// What earlier versions also recorded.
    #[serde(flatten)]
    earlier: Map<String, Value>,
}

impl Session {
    fn twin(&self) -> Option<PathBuf> {
        (!self.twin_name.is_empty() && !self.game_dir.as_os_str().is_empty()).then(|| self.game_dir.join(&self.twin_name))
    }
    /// The names its game may run under.
    fn programs(&self) -> impl Iterator<Item = &str> {
        [self.twin_name.as_str(), self.game_exe_name.as_str()].into_iter().filter(|name| !name.is_empty())
    }
}

/// What the session needs from Windows and the configuration.
pub trait Host: Send + Sync {
    fn game(&self) -> Result<GameConfig>;
    /// Fails while the game or another program that writes to its importer runs.
    fn assert_stopped(&self) -> Result<()>;
    fn block_network(&self, rule: &FirewallRule) -> Result<()>;
    /// Removes a rule. Fails unless it is gone afterwards.
    fn unblock_network(&self, rule: &FirewallRule) -> Result<()>;
    fn is_running(&self, program: &str) -> Result<bool>;
    fn is_elevated(&self) -> bool;
}

struct System;

impl Host for System {
    fn game(&self) -> Result<GameConfig> {
        settings::settings_game(Some(GAME_ID))
    }
    fn assert_stopped(&self) -> Result<()> {
        // The XXMI Launcher writes into the same folder, for those who still open it.
        let running = running_programs(&["YuanShen.exe", "GenshinImpact.exe", "XXMI Launcher.exe"])?;
        ensure!(running.is_empty(), t!("backend.games.genshinServices.closeBeforeAntiCrash"));
        Ok(())
    }
    fn block_network(&self, rule: &FirewallRule) -> Result<()> {
        firewall::block(rule)
    }
    fn unblock_network(&self, rule: &FirewallRule) -> Result<()> {
        firewall::remove(&rule.name)
    }
    fn is_running(&self, program: &str) -> Result<bool> {
        Ok(!running_programs(&[program])?.is_empty())
    }
    fn is_elevated(&self) -> bool {
        is_process_elevated()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The digest of a file, unless it is larger than `limit`.
fn digest(file: &Path, limit: u64) -> Result<String> {
    let data = fs::metadata(file)?;
    ensure!(data.is_file() && data.len() <= limit, text!("unsupportedFile"));
    Ok(sha256_file(file)?)
}

fn write_new(file: &Path, contents: &[u8]) -> io::Result<()> {
    fs::OpenOptions::new().write(true).create_new(true).open(file)?.write_all(contents)
}

fn write_atomic(file: &Path, contents: &[u8]) -> Result<()> {
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".qaq-{}", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(temporary);
    let result = write_new(&temporary, contents).and_then(|()| {
        // Someone who reads the file holds it open for a few milliseconds, and it cannot be replaced meanwhile.
        const DENIED_OR_IN_USE: [i32; 3] = [5, 32, 33];
        let mut attempt = 0;
        loop {
            match fs::rename(&temporary, file) {
                Err(error) if attempt < 5 && error.raw_os_error().is_some_and(|code| DENIED_OR_IN_USE.contains(&code)) => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(50));
                }
                result => return result,
            }
        }
    });
    if temporary.exists() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result?)
}

/// `g` and sixteen hexadecimal digits, not taken in the game's folder.
fn random_twin_name(folder: &Path) -> Result<String> {
    for _ in 0..32 {
        let name = format!("g{:016x}.exe", rand::random::<u64>());
        if fs::symlink_metadata(folder.join(&name)).is_err() {
            return Ok(name);
        }
    }
    bail!(text!("randomNameUnavailable"))
}

/// Names the program and nothing else, so that the rule can be recognized but not traced to the manager.
fn firewall_rule(program: &Path) -> FirewallRule {
    let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let digest = sha256(program.to_string_lossy().to_lowercase());
    let extension = part(program.extension());
    FirewallRule {
        name: format!("Block {}-{}.{extension}", part(program.file_stem()), &digest[..6]),
        program: program.to_path_buf(),
    }
}

struct Environment {
    game_exe: PathBuf,
    game_dir: PathBuf,
    game_exe_name: String,
    importer: Option<PathBuf>,
    blockers: Vec<String>,
}

impl Environment {
    fn of(game: &GameConfig) -> Result<Self> {
        ensure!(game.id() == GAME_ID, text!("genshinOnly"));
        let game_exe = paths::resolve(game.text("gamePath"));
        let valid = is_game_program(&game_exe) && is_x64_program(&game_exe);
        Ok(Self {
            game_dir: game_exe.parent().map(Path::to_path_buf).unwrap_or_default(),
            game_exe_name: game_exe.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            importer: importer_folder(&paths::resolve(game.text("modFolderPath"))).map(Path::to_path_buf),
            blockers: if valid { Vec::new() } else { vec![text!("chooseValidGame")] },
            game_exe,
        })
    }

    /// The runtime of the importer, replaced by the user's own.
    fn plan_swap(&self, source: &Path, backup_dir: &Path) -> Result<(DllSwap, Vec<u8>)> {
        let Some(importer) = &self.importer else { bail!(text!("customDllRequiresMods")) };
        let source = paths::resolve(source);
        ensure!(is_x64_program(&source), text!("invalidCustomDll"));
        let contents = small_file(&source, DLL_LIMIT)?;
        let path = importer.join("d3d11.dll");
        let current = small_file(&path, DLL_LIMIT)?;
        let backup = backup_dir.join("d3d11.dll.bak");
        write_new(&backup, &current)?;
        let before_sha256 = sha256(&current);
        ensure!(digest(&backup, DLL_LIMIT)? == before_sha256, text!("originalChecksumFailed"));
        Ok((DllSwap { path, before_sha256, after_sha256: sha256(&contents), backup, source }, contents))
    }

    /// The importer's runtime loads the real Direct3D from an `original_d3d11.dll` beside it when there
    /// is one, instead of from Windows. It is made from the user's own system file. A copy that is
    /// there already is neither replaced nor removed later, even when it differs.
    fn plan_original(&self) -> Result<(OriginalDll, Option<Vec<u8>>)> {
        let Some(importer) = &self.importer else { bail!(text!("originalDllRequiresMods")) };
        ensure!(is_x64_program(&importer.join("d3d11.dll")), text!("gimiDllMissing"));
        let windows = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let source = Path::new(&windows).join(r"System32\d3d11.dll");
        let contents = small_file(&source, DLL_LIMIT)?;
        ensure!(is_x64_program(&source), text!("systemDllUnreadable"));
        let path = importer.join("original_d3d11.dll");
        if fs::symlink_metadata(&path).is_ok() {
            let sha256 = sha256(small_file(&path, DLL_LIMIT)?);
            let foreign = Some(sha256 != self::sha256(&contents));
            return Ok((OriginalDll { path, sha256, created: false, foreign }, None));
        }
        Ok((OriginalDll { path, sha256: sha256(&contents), created: true, foreign: None }, Some(contents)))
    }
}

impl DllSwap {
    /// Puts the importer's runtime back unless someone else replaced it since. False when it is still the custom one.
    fn restore(&self, notes: &mut Vec<String>) -> bool {
        let result = (|| -> Result<bool> {
            let current = digest(&self.path, DLL_LIMIT)?;
            if current == self.before_sha256 {
                return Ok(true);
            }
            if current != self.after_sha256 {
                notes.push(format!("{}{}", text!("modifiedDllPreserved"), self.path.display()));
                return Ok(false);
            }
            let backup = small_file(&self.backup, DLL_LIMIT)?;
            if sha256(&backup) != self.before_sha256 {
                notes.push(format!("{}{}", text!("restoreChecksumFailed"), self.path.display()));
                return Ok(false);
            }
            write_atomic(&self.path, &backup)?;
            Ok(digest(&self.path, DLL_LIMIT)? == self.before_sha256)
        })();
        result.unwrap_or_else(|error| {
            notes.push(format!("{}{error}", text!("restoreComponentFailed")));
            false
        })
    }
}

impl OriginalDll {
    fn remove(&self, notes: &mut Vec<String>) -> bool {
        if matches!(fs::symlink_metadata(&self.path), Err(error) if error.kind() == io::ErrorKind::NotFound) {
            return true;
        }
        let result = (|| -> Result<bool> {
            if digest(&self.path, DLL_LIMIT)? != self.sha256 {
                notes.push(format!("{}{}", text!("modifiedOriginalPreserved"), self.path.display()));
                return Ok(false);
            }
            fs::remove_file(&self.path)?;
            Ok(true)
        })();
        result.unwrap_or_else(|error| {
            notes.push(format!("{}{error}", text!("removeOriginalFailed")));
            false
        })
    }
}

/// The size and time of a file whose digest was compared, and the outcome.
type Compared = (PathBuf, u64, SystemTime, bool);

pub struct AntiCrash {
    state_dir: PathBuf,
    /// The component shipped with the manager, used when the user chose none.
    default_custom_dll: PathBuf,
    host: Box<dyn Host>,
    /// Held while the session changes.
    operation: Mutex<()>,
    /// Stops the watcher of the running game.
    watcher: Mutex<Option<CancelToken>>,
    twin: Mutex<Option<Compared>>,
}

impl AntiCrash {
    pub fn new(state_dir: PathBuf, default_custom_dll: PathBuf, host: impl Host + 'static) -> Arc<Self> {
        Arc::new(Self {
            state_dir,
            default_custom_dll,
            host: Box::new(host),
            operation: Mutex::new(()),
            watcher: Mutex::new(None),
            twin: Mutex::new(None),
        })
    }

    fn session_file(&self) -> PathBuf {
        self.state_dir.join("session.json")
    }

    /// The session, or nothing when there is none that can be read.
    fn session(&self) -> Option<Session> {
        let value: Value = serde_json::from_slice(&small_file(&self.session_file(), 4 << 20).ok()?).ok()?;
        value.get("twinName")?;
        serde_json::from_value(value).ok().filter(|session: &Session| session.version == 1)
    }

    fn save(&self, session: &Session) -> Result<()> {
        fs::create_dir_all(&self.state_dir)?;
        write_atomic(&self.session_file(), (serde_json::to_string_pretty(session)? + "\n").as_bytes())
    }

    fn custom_dll(&self, game: &GameConfig) -> Option<PathBuf> {
        let chosen = chosen_dll(game);
        if chosen.is_empty() {
            return Some(self.default_custom_dll.clone()).filter(|file| file.is_file());
        }
        // Only the former bundled copy follows the shared package. A DLL selected elsewhere belongs to the user.
        if paths::same(&chosen, self.default_custom_dll.with_file_name("d3d11-xxmi.dll")) {
            let (bundle, _) = active_package(Component::XxmiRuntime).ok()?;
            return bundle.files.get(RUNTIME).cloned();
        }
        Some(chosen.into())
    }

    /// Whether the copy is still what the session made. It is read again only when it changed.
    fn twin_ready(&self, session: &Session) -> bool {
        let Some(twin) = session.twin() else { return false };
        let Ok((size, modified)) = fs::metadata(&twin).and_then(|data| Ok((data.len(), data.modified()?))) else { return false };
        let mut compared = lock(&self.twin);
        if let Some((file, known_size, known_time, ready)) = &*compared
            && (file, known_size, known_time) == (&twin, &size, &modified)
        {
            return *ready;
        }
        let ready = digest(&twin, PROGRAM_LIMIT).is_ok_and(|digest| digest == session.twin_sha256);
        *compared = Some((twin, size, modified, ready));
        ready
    }

    pub fn report(&self) -> Result<AntiCrashReport> {
        let game = self.host.game()?;
        let environment = Environment::of(&game)?;
        let custom_dll_path = self.custom_dll(&game);
        let session = self.session().map(|session| SessionReport {
            twin_path: session.twin().unwrap_or_default(),
            twin_ready: self.twin_ready(&session),
            created_at: session.created_at,
            twin_name: session.twin_name,
            manual_start: session.manual_start,
            inject_mode: session.inject_mode,
            network_block: !session.rules.is_empty(),
            rules: session.rules,
            original_dll: session.original_dll.map(|dll| OriginalDllReport { path: dll.path, created: dll.created }),
            dll_swap: session.dll_swap.map(|swap| DllSwapReport { path: swap.path, source: swap.source }),
            watcher_active: lock(&self.watcher).is_some(),
        });
        let mut report = AntiCrashReport {
            revision: String::new(),
            settings: AntiCrashSettings::of(&game),
            custom_dll_path_is_default: custom_dll_path.is_some() && chosen_dll(&game).is_empty(),
            custom_dll_path,
            ready: environment.blockers.is_empty(),
            blockers: environment.blockers,
            elevated: self.host.is_elevated(),
            game_exe: environment.game_exe,
            session,
            message: None,
        };
        report.revision = sha256(format!("{report:?}"));
        Ok(report)
    }

    /// A game whose state is unknown counts as running.
    fn is_running(&self, session: &Session) -> bool {
        session.programs().any(|program| self.host.is_running(program).unwrap_or(true))
    }

    fn operation(&self) -> Option<MutexGuard<'_, ()>> {
        match self.operation.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(guard)) => Some(guard.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub fn prepare(&self, game: &GameConfig) -> Result<Option<Preparation>> {
        let Some(_operation) = self.operation() else { bail!(text!("operationInProgress")) };
        let settings = AntiCrashSettings::of(game);
        let custom_dll = self.custom_dll(game);
        if let Some(existing) = self.session() {
            ensure!(!self.is_running(&existing), text!("previousGameRunning"));
            let cleanup = self.clean_up(true, true);
            ensure!(cleanup.cleaned, "{}{}", text!("previousCleanupIncomplete"), cleanup.notes.join("；"));
        }
        let custom_dll = custom_dll.filter(|_| settings.custom_dll);
        ensure!(!settings.custom_dll || custom_dll.is_some(), text!("customDllNotSelected"));
        if !settings.change_anything() {
            return Ok(None);
        }
        ensure!(!(settings.twin && settings.custom_dll), text!("incompatibleLaunchOptions"));
        let environment = Environment::of(game)?;
        if let Some(blocker) = environment.blockers.first() {
            bail!(blocker.clone());
        }
        self.host.assert_stopped()?;

        let id = uuid::Uuid::new_v4().to_string();
        let mut session = Session {
            version: 1,
            created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            game_exe: environment.game_exe.clone(),
            game_dir: environment.game_dir.clone(),
            game_exe_name: environment.game_exe_name.clone(),
            manual_start: settings.manual_start,
            // A runtime of another origin may lack the entry the hook needs.
            inject_mode: if settings.custom_dll { InjectMode::Direct } else { settings.inject_mode },
            ..Default::default()
        };
        if settings.twin {
            let folder = &environment.game_dir;
            let data = |program: &Path| folder.join(format!("{}_Data", program.file_stem().unwrap_or_default().to_string_lossy()));
            session.twin_name = random_twin_name(folder)?;
            session.twin_path = folder.join(&session.twin_name);
            session.twin_sha256 = digest(&environment.game_exe, PROGRAM_LIMIT)?;
            session.twin_data_target = data(&environment.game_exe);
            session.twin_data_path = data(&session.twin_path);
            if !session.twin_data_target.is_dir() {
                let name = session.twin_data_target.file_name().unwrap_or_default().to_string_lossy();
                bail!("{}{name}{}", text!("gameDataMissingPrefix"), text!("gameDataMissingSuffix"));
            }
        }
        let backup_dir = self.state_dir.join("backups").join(&id);
        session.id = id;
        fs::create_dir_all(&backup_dir)?;
        let swap = custom_dll.map(|source| environment.plan_swap(&source, &backup_dir)).transpose()?;
        let original = settings.original_dll.then(|| environment.plan_original()).transpose()?;
        session.dll_swap = swap.as_ref().map(|(record, _)| record.clone());
        session.original_dll = original.as_ref().map(|(record, _)| record.clone());

        // Everything needed to undo the changes is on disk before the first one.
        self.save(&session)?;
        let swap = swap.map(|(_, contents)| contents);
        let original = original.and_then(|(_, contents)| contents);
        if let Err(error) = self.change(&mut session, swap, original, settings.network_block) {
            let notes = self.clean_up(true, true).notes;
            let notes: String = notes.iter().map(|note| format!("；{note}")).collect();
            bail!("{error}{notes}");
        }

        let mut notice = String::new();
        if settings.manual_start {
            let program = if session.twin_name.is_empty() {
                session.game_exe_name.clone()
            } else {
                text!("randomCopyNotice", twinName = session.twin_name)
            };
            notice += &format!("{}{program}。", text!("manualStartNotice"));
        }
        if settings.network_block {
            notice += &text!("networkBlockedNotice");
        }
        if session.original_dll.as_ref().is_some_and(|dll| dll.foreign == Some(true)) {
            notice += &text!("existingOriginalNotice");
        }
        if session.dll_swap.is_some() {
            notice += &text!("customComponentNotice");
        }
        Ok(Some(Preparation {
            launch: LaunchChange {
                replace: Some(session.twin_path).filter(|path| !path.as_os_str().is_empty()),
                method: Some(session.inject_mode).filter(|mode| *mode != InjectMode::Default),
                manual: settings.manual_start,
            },
            twin_name: session.twin_name,
            game_exe_name: session.game_exe_name,
            rules: session.rules,
            notice,
        }))
    }

    /// Makes the changes `session` records.
    fn change(&self, session: &mut Session, swap: Option<Vec<u8>>, original: Option<Vec<u8>>, block_network: bool) -> Result<()> {
        if !session.twin_name.is_empty() {
            fs::copy(&session.game_exe, &session.twin_path)?;
            ensure!(digest(&session.twin_path, PROGRAM_LIMIT)? == session.twin_sha256, text!("gameCopyChecksumFailed"));
            junction::create(&session.twin_data_path, &session.twin_data_target)?;
            ensure!(session.twin_data_path.is_dir(), text!("gameDataLinkFailed"));
        }
        if let (Some(record), Some(contents)) = (&session.dll_swap, swap) {
            ensure!(digest(&record.path, DLL_LIMIT)? == record.before_sha256, text!("gimiComponentChanged"));
            write_atomic(&record.path, &contents)?;
            ensure!(digest(&record.path, DLL_LIMIT)? == record.after_sha256, text!("customDllVerificationFailed"));
        }
        if let (Some(record), Some(contents)) = (&session.original_dll, original) {
            write_new(&record.path, &contents)?;
            ensure!(digest(&record.path, DLL_LIMIT)? == record.sha256, text!("originalDllCopyFailed"));
        }
        if block_network {
            let twin = Some(session.twin_path.clone()).filter(|path| !path.as_os_str().is_empty());
            for program in twin.into_iter().chain([session.game_exe.clone()]) {
                let rule = firewall_rule(&program);
                session.rules.push(rule.clone());
                self.save(session)?;
                self.host.block_network(&rule).map_err(|error| Error::msg(text!("firewallRuleFailed") + &error.to_string()))?;
            }
        }
        Ok(())
    }

    pub fn cleanup(&self, force: bool, quiet: bool) -> Cleanup {
        match self.operation() {
            Some(_operation) => self.clean_up(force, quiet),
            None => Cleanup { notes: vec![text!("operationInProgress")], ..Default::default() },
        }
    }

    /// The caller holds the operation.
    fn clean_up(&self, force: bool, quiet: bool) -> Cleanup {
        let Some(mut session) = self.session() else { return Cleanup { cleaned: true, ..Default::default() } };
        if !force && self.is_running(&session) {
            return Cleanup { cleaned: false, running: true, notes: vec![text!("cleanupAfterGameExit")] };
        }
        self.stop_watcher();
        let mut notes = Vec::new();
        // Every step is tried, whatever became of the others.
        let mut cleaned = remove_twin(&session, &mut notes);
        cleaned &= remove_data_link(&session, &mut notes);
        if let Some(dll) = session.original_dll.as_ref().filter(|dll| dll.created) {
            cleaned &= dll.remove(&mut notes);
        }
        if let Some(swap) = &session.dll_swap {
            cleaned &= swap.restore(&mut notes);
        }
        session.rules.retain(|rule| {
            let removed = self.host.unblock_network(rule).is_ok();
            if !removed {
                notes.push(format!("{}{}{}", text!("firewallRulePrefix"), rule.name, text!("firewallRuleRemovalFailed")));
            }
            !removed
        });
        cleaned &= session.rules.is_empty();
        cleaned &= restore_launcher_config(&session, &mut notes);
        let recorded = if cleaned {
            fs::remove_file(self.session_file()).map_err(Error::from)
        } else {
            self.save(&session)
        };
        if let Err(error) = recorded {
            cleaned = false;
            notes.push(format!("{}{error}", text!("recoveryRecordFailed")));
        }
        if !quiet && !cleaned && !notes.is_empty() {
            notes.push(text!("cleanupRetryNotice"));
        }
        Cleanup { cleaned, running: false, notes }
    }

    fn stop_watcher(&self) {
        if let Some(watcher) = lock(&self.watcher).take() {
            watcher.cancel();
        }
    }

    /// `delays` are the time before the first look and between the others.
    pub fn watch(self: &Arc<Self>, program: &str, delays: [Duration; 2]) {
        self.stop_watcher();
        let stop = CancelToken::new();
        *lock(&self.watcher) = Some(stop.clone());
        let (service, program) = (self.clone(), program.to_owned());
        task::detach("genshin-exit", move || {
            let mut seen = false;
            let [mut delay, next] = delays;
            while stop.sleep(delay) {
                delay = next;
                let running = service.host.is_running(&program).unwrap_or(seen);
                if seen && !running {
                    let mut watcher = lock(&service.watcher);
                    if stop.is_canceled() {
                        return;
                    }
                    *watcher = None;
                    drop(watcher);
                    let cleanup = service.cleanup(false, false);
                    if !cleanup.notes.is_empty() {
                        warn!("[Genshin] {}", cleanup.notes.join("；"));
                    }
                    return;
                }
                seen |= running;
            }
        });
    }

    pub fn recover(self: &Arc<Self>) {
        let Some(session) = self.session() else { return };
        if lock(&self.watcher).is_some() {
            return;
        }
        if self.is_running(&session) {
            if let Some(program) = session.programs().next() {
                self.watch(program, WATCH);
            }
        } else {
            self.cleanup(false, true);
        }
    }
}

fn remove_twin(session: &Session, notes: &mut Vec<String>) -> bool {
    let Some(twin) = session.twin() else {
        if !session.twin_name.is_empty() {
            notes.push(text!("cleanupDirectoryMissing") + &session.twin_name);
        }
        return session.twin_name.is_empty();
    };
    if !twin.exists() || fs::remove_file(&twin).is_ok() {
        return true;
    }
    notes.push(format!("{}{}", text!("randomCopyInUse"), twin.display()));
    false
}

fn remove_data_link(session: &Session, notes: &mut Vec<String>) -> bool {
    let (link, target) = (&session.twin_data_path, &session.twin_data_target);
    if link.as_os_str().is_empty() {
        return true;
    }
    // The link itself, which may lead nowhere any more.
    let result = match fs::symlink_metadata(link) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
        Err(error) => Err(error),
        Ok(data) => {
            let ours = data.file_type().is_symlink() && fs::read_link(link).is_ok_and(|leads| same_path(&leads, target));
            if !ours {
                notes.push(format!("{}{}", text!("modifiedDataLinkPreserved"), link.display()));
                return false;
            }
            // Removes the link and never what it leads to.
            fs::remove_dir(link)
        }
    };
    if let Err(error) = &result {
        notes.push(format!("{}{error}", text!("removeDataLinkFailed")));
    }
    result.is_ok()
}

/// A session of an earlier version also changed the XXMI Launcher's configuration.
fn restore_launcher_config(session: &Session, notes: &mut Vec<String>) -> bool {
    let recorded = |name: &str| session.earlier.get(name).and_then(Value::as_str).unwrap_or_default();
    let file = Path::new(recorded("configPath"));
    if file.as_os_str().is_empty() || !file.exists() {
        return true;
    }
    let result = (|| -> Result<()> {
        let current = digest(file, 2 << 20)?;
        if current == recorded("configAfterHash") {
            write_atomic(file, &BASE64_STANDARD.decode(recorded("configBeforeBytes"))?)?;
        } else if current != recorded("configBeforeHash") {
            notes.push(format!("{}{}", text!("launcherConfigKept"), file.display()));
        }
        Ok(())
    })();
    if let Err(error) = &result {
        notes.push(format!("{}{error}", text!("restoreConfigFailed")));
    }
    result.is_ok()
}

const WATCH: [Duration; 2] = [Duration::from_secs(10), Duration::from_secs(5)];

fn service() -> &'static Arc<AntiCrash> {
    static SERVICE: LazyLock<Arc<AntiCrash>> = LazyLock::new(|| {
        AntiCrash::new(
            paths::profile_dir().join("genshin-anticrash"),
            paths::components_dir().join("d3d11-nocheck.dll"),
            System,
        )
    });
    &SERVICE
}

/// The settings and the session, for the settings page.
pub fn get() -> Result<AntiCrashReport> {
    service().report()
}

/// Applies the game's settings before a start. Nothing when they are all off. A session that could
/// not be prepared in full is taken back before the error returns.
pub fn prepare_launch(game: &GameConfig) -> Result<Option<Preparation>> {
    service().prepare(game)
}

/// Takes the session back. Without `force` a running game is left alone. `quiet` leaves out the
/// note that the rest is tried again later. Never blocks on another operation: it reports it.
pub fn cleanup(force: bool, quiet: bool) -> Cleanup {
    service().cleanup(force, quiet)
}

/// Takes the session back once the prepared game was seen running and has exited.
pub fn watch_game_exit(preparation: &Preparation) {
    let twin = Some(&preparation.twin_name).filter(|name| !name.is_empty());
    service().watch(twin.unwrap_or(&preparation.game_exe_name), WATCH);
}

/// Takes care of a session an earlier run left behind. Call it once after the start.
pub fn recover_orphan() {
    service().recover();
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    use super::*;
    use crate::games::genshin::diagnostics::tests::{game, library};

    #[derive(Default)]
    struct State {
        running: AtomicBool,
        deny_block: AtomicBool,
        deny_unblock: AtomicBool,
        calls: Mutex<Vec<String>>,
        settings: Mutex<Value>,
    }

    struct Fake(GameConfig, Arc<State>);

    impl Host for Fake {
        fn game(&self) -> Result<GameConfig> {
            let mut game = self.0.clone();
            game.set("genshinAntiError", &*lock(&self.1.settings));
            Ok(game)
        }
        fn assert_stopped(&self) -> Result<()> {
            Ok(())
        }
        fn block_network(&self, rule: &FirewallRule) -> Result<()> {
            ensure!(!self.1.deny_block.load(SeqCst), "denied");
            lock(&self.1.calls).push(format!("block {}", rule.program.display()));
            Ok(())
        }
        fn unblock_network(&self, rule: &FirewallRule) -> Result<()> {
            ensure!(!self.1.deny_unblock.load(SeqCst), "denied");
            lock(&self.1.calls).push(format!("unblock {}", rule.program.display()));
            Ok(())
        }
        fn is_running(&self, _program: &str) -> Result<bool> {
            Ok(self.1.running.load(SeqCst))
        }
        fn is_elevated(&self) -> bool {
            true
        }
    }

    struct Fixture {
        folder: tempfile::TempDir,
        state: Arc<State>,
        service: Arc<AntiCrash>,
    }

    impl Fixture {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path();
            fs::create_dir_all(root.join("GI/YuanShen_Data")).unwrap();
            fs::create_dir_all(root.join("GI-GIMI/Mods")).unwrap();
            fs::write(root.join("GI/YuanShen.exe"), library("")).unwrap();
            fs::write(root.join("GI/YuanShen_Data/data.marker"), "game-data").unwrap();
            fs::write(root.join("GI-GIMI/d3d11.dll"), library("")).unwrap();
            let state = Arc::new(State::default());
            let service = Self::service(root, &state);
            Self { folder, state, service }
        }
        fn service(root: &Path, state: &Arc<State>) -> Arc<AntiCrash> {
            AntiCrash::new(root.join("state"), root.join("d3d11-nocheck.dll"), Fake(game(root), state.clone()))
        }
        fn path(&self, relative: &str) -> PathBuf {
            paths::resolve(self.folder.path().join(relative))
        }
        fn prepare(&self, settings: Value) -> Result<Option<Preparation>> {
            *lock(&self.state.settings) = settings;
            self.service.prepare(&self.service.host.game()?)
        }
        fn game_files(&self) -> Vec<String> {
            let entries = fs::read_dir(self.path("GI")).unwrap();
            let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
        fn importer_dll(&self) -> Vec<u8> {
            fs::read(self.path("GI-GIMI/d3d11.dll")).unwrap()
        }
    }

    #[test]
    fn a_twin_runs_beside_the_game_with_its_data_and_leaves_no_trace() {
        let fixture = Fixture::new();
        assert!(fixture.prepare(json!({})).unwrap().is_none());
        assert!(fixture.prepare(json!({ "twin": 1, "injectMode": "nope" })).unwrap().is_none());
        let prepared = fixture.prepare(json!({ "twin": true })).unwrap().unwrap();
        let twin = fixture.path("GI").join(&prepared.twin_name);
        assert!(prepared.twin_name.len() == 21 && prepared.twin_name.starts_with('g'));
        assert_eq!(prepared.launch, LaunchChange { replace: Some(twin.clone()), method: None, manual: false });
        assert_eq!(fs::read(&twin).unwrap(), library(""));
        let data = twin.with_extension("").to_string_lossy().into_owned() + "_Data";
        assert_eq!(fs::read_to_string(Path::new(&data).join("data.marker")).unwrap(), "game-data");
        let report = fixture.service.report().unwrap();
        assert!(report.ready && report.session.as_ref().unwrap().twin_ready);
        fs::write(&twin, "changed").unwrap();
        let changed = fixture.service.report().unwrap();
        assert!(!changed.session.unwrap().twin_ready && changed.revision != report.revision);
        let cleanup = fixture.service.cleanup(false, false);
        assert_eq!(cleanup, Cleanup { cleaned: true, ..Default::default() });
        assert_eq!(fixture.game_files(), ["YuanShen.exe", "YuanShen_Data"]);
        assert!(fixture.path("GI/YuanShen_Data/data.marker").exists());
        assert!(fixture.service.report().unwrap().session.is_none() && lock(&fixture.state.calls).is_empty());
    }

    #[test]
    fn a_link_that_leads_nowhere_is_removed_and_a_changed_one_stays() {
        let fixture = Fixture::new();
        let prepared = fixture.prepare(json!({ "twin": true })).unwrap().unwrap();
        fs::rename(fixture.path("GI/YuanShen_Data"), fixture.path("GI/Moved")).unwrap();
        assert!(fixture.service.cleanup(false, false).cleaned);
        assert_eq!(fixture.game_files(), ["Moved", "YuanShen.exe"]);
        // Nothing to make a copy from is noticed before anything is written.
        assert!(fixture.prepare(json!({ "twin": true })).unwrap_err().to_string().contains("YuanShen_Data"));
        assert!(fixture.service.session().is_none());

        fs::rename(fixture.path("GI/Moved"), fixture.path("GI/YuanShen_Data")).unwrap();
        let next = fixture.prepare(json!({ "twin": true })).unwrap().unwrap();
        assert_ne!(prepared.twin_name, next.twin_name);
        let link = fixture.path("GI").join(next.twin_name.replace(".exe", "_Data"));
        fs::remove_dir(&link).unwrap();
        fs::create_dir(&link).unwrap();
        let cleanup = fixture.service.cleanup(false, false);
        assert!(!cleanup.cleaned && link.exists());
        assert_eq!(cleanup.notes.last().unwrap(), &text!("cleanupRetryNotice"));
        fs::remove_dir(&link).unwrap();
        assert!(fixture.service.cleanup(false, true).cleaned);
    }

    #[test]
    fn only_the_retired_xxmi_copy_follows_the_active_package() {
        let fixture = Fixture::new();
        let mut game = fixture.service.host.game().unwrap();
        let old = fixture.path("D3D11-XXMI.dll");
        game.set("genshinAntiError", json!({ "customDllPath": old }));
        let expected = active_package(Component::XxmiRuntime).ok().and_then(|(bundle, _)| bundle.files.get(RUNTIME).cloned());
        assert_eq!(fixture.service.custom_dll(&game), expected);

        let own = fixture.path("custom/d3d11-xxmi.dll");
        game.set("genshinAntiError", json!({ "customDllPath": own }));
        assert_eq!(fixture.service.custom_dll(&game), Some(own));
    }

    #[test]
    fn the_custom_runtime_and_the_original_beside_it_are_taken_back() {
        let fixture = Fixture::new();
        assert!(fixture.prepare(json!({ "customDll": true })).is_err());
        fs::write(fixture.path("d3d11-nocheck.dll"), library("shipped")).unwrap();
        assert!(fixture.prepare(json!({ "customDll": true, "twin": true })).is_err());
        let settings = json!({ "customDll": true, "originalDll": true, "injectMode": "hook" });
        let prepared = fixture.prepare(settings).unwrap().unwrap();
        assert_eq!(prepared.launch.method, Some(InjectMode::Direct));
        assert_eq!(fixture.importer_dll(), library("shipped"));
        assert!(fixture.service.report().unwrap().custom_dll_path_is_default);
        assert!(fixture.path("GI-GIMI/original_d3d11.dll").exists());
        assert!(fixture.service.cleanup(false, false).cleaned);
        assert_eq!(fixture.importer_dll(), library(""));
        assert!(!fixture.path("GI-GIMI/original_d3d11.dll").exists());

        // The user's own choice comes first, and files changed meanwhile are left alone.
        let own = fixture.path("own.dll");
        fs::write(&own, library("own")).unwrap();
        fs::write(fixture.path("GI-GIMI/original_d3d11.dll"), "mine").unwrap();
        fixture.prepare(json!({ "customDll": true, "customDllPath": own, "originalDll": true })).unwrap().unwrap();
        assert_eq!(fixture.importer_dll(), library("own"));
        fs::write(fixture.path("GI-GIMI/d3d11.dll"), library("updated")).unwrap();
        assert!(!fixture.service.cleanup(false, false).cleaned);
        assert_eq!(fixture.importer_dll(), library("updated"));
        assert_eq!(fs::read(fixture.path("GI-GIMI/original_d3d11.dll")).unwrap(), b"mine");
    }

    #[test]
    fn rules_are_recorded_before_they_are_made_and_kept_until_they_are_gone() {
        let fixture = Fixture::new();
        let settings = json!({ "twin": true, "manualStart": true, "networkBlock": true });
        let prepared = fixture.prepare(settings.clone()).unwrap().unwrap();
        assert!(prepared.launch.manual && prepared.notice.contains(&prepared.twin_name));
        assert_eq!((prepared.rules.len(), lock(&fixture.state.calls).len()), (2, 2));
        let name = &prepared.rules[0].name;
        assert!(name.starts_with(&format!("Block {}-", prepared.twin_name.trim_end_matches(".exe"))) && name.ends_with(".exe"));
        fixture.state.deny_unblock.store(true, SeqCst);
        assert!(!fixture.service.cleanup(false, false).cleaned);
        let session = fs::read(fixture.path("state/session.json")).unwrap();
        assert!(fixture.prepare(json!({ "manualStart": true })).is_err());
        assert_eq!(fs::read(fixture.path("state/session.json")).unwrap(), session);
        fixture.state.deny_unblock.store(false, SeqCst);
        assert!(fixture.service.cleanup(false, false).cleaned);

        fixture.state.deny_block.store(true, SeqCst);
        assert!(fixture.prepare(settings).unwrap_err().to_string().starts_with(&text!("firewallRuleFailed")));
        assert_eq!(fixture.game_files(), ["YuanShen.exe", "YuanShen_Data"]);
        assert!(fixture.service.session().is_none());
    }

    #[test]
    fn a_running_game_keeps_its_session_until_it_exits() {
        let fixture = Fixture::new();
        fixture.prepare(json!({ "twin": true })).unwrap();
        fixture.state.running.store(true, SeqCst);
        assert!(fixture.prepare(json!({ "twin": true })).is_err());
        assert!(fixture.service.cleanup(false, false).running);
        let next = Fixture::service(fixture.folder.path(), &fixture.state);
        next.recover();
        assert!(next.report().unwrap().session.unwrap().watcher_active);
        next.watch("YuanShen.exe", [Duration::from_millis(10); 2]);
        std::thread::sleep(Duration::from_millis(200));
        assert!(next.session().is_some());
        fixture.state.running.store(false, SeqCst);
        for _ in 0..200 {
            if next.session().is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the session was not taken back");
    }

    #[test]
    fn a_session_of_an_earlier_version_restores_the_launcher_unless_it_changed_since() {
        let fixture = Fixture::new();
        let config = fixture.path("XXMI Launcher Config.json");
        let session = json!({ "version": 1, "twinName": "", "gameExeName": "YuanShen.exe", "rules": [], "configPath": config,
            "configBeforeBytes": BASE64_STANDARD.encode("before"), "configBeforeHash": sha256("before"),
            "configAfterHash": sha256("after"), "launcher": { "executable": "x" } });
        fs::create_dir_all(fixture.path("state")).unwrap();
        for (now, then, notes) in [("after", "before", 0), ("before", "before", 0), ("edited", "edited", 1)] {
            fs::write(&config, now).unwrap();
            fs::write(fixture.path("state/session.json"), session.to_string()).unwrap();
            let cleanup = fixture.service.cleanup(false, false);
            assert!(cleanup.cleaned && fixture.service.session().is_none());
            assert_eq!((fs::read_to_string(&config).unwrap().as_str(), cleanup.notes.len()), (then, notes));
        }
    }
}
