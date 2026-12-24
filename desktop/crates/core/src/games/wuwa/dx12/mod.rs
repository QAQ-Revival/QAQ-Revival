//! Mods on Direct3D 12: the `wwmi-dx12` add-on in ReShade in place of the importer.

pub mod components;
pub mod launch;
pub mod packages;
mod reshade;

use std::{
    collections::BTreeMap,
    fs, io,
    sync::{LazyLock, Mutex, TryLockError},
};

use regex::Regex;

use self::{
    components::{Components, Dx12Component, Dx12Source, Dx12Updates, Origin, Steps, is_fork, set_read_only, stamp},
    launch::{Outcome, Request},
    packages::{ADDON, Package, Packages, RESHADE, Versions, packages_dir},
    reshade::Reshade,
};
use super::{
    CLIENT, GAME_ID, LAUNCHER, game_root,
    tuning::{BASE_FOV, FOV, IniFile, edit_ini, heading, ini_value, line_end, lines},
};
use crate::{
    games::{
        genshin::diagnostics::{is_x64_program, same_path},
        running_programs::running_programs,
        settings,
    },
    install::{
        component_packages::{Component, component_package},
        component_updates::{ComponentPackage, PackageUpdates},
    },
    prelude::*,
    system::launch::quote_argument,
};

macro_rules! text {
    ($name:literal $(, $key:ident = $value:expr)*) => {
        t!(concat!("backend.wuwaDx12.", $name) $(, $key = $value)*)
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dx12Channel {
    /// The add-on as its author releases it.
    Official,
    /// The build of the organization fork.
    Fork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dx12Check {
    pub id: &'static str,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Paths {
    pub game_root: Option<PathBuf>,
    /// `Client/Binaries/Win64`, where ReShade and the add-on go.
    pub win64: Option<PathBuf>,
    /// The importer's folder.
    pub wwmi: Option<PathBuf>,
    pub mods: Option<PathBuf>,
    /// Where ReShade looks for add-ons.
    pub addon_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkBuild {
    pub version: String,
    pub build: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dx12ChannelState {
    pub current: Dx12Channel,
    pub fork: Option<ForkBuild>,
    pub fork_updates: PackageUpdates,
}

/// What [`update_fork`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkUpdate {
    pub version: String,
    /// The add-on in the game's folder was replaced, so the game has to start again. Otherwise the
    /// new build only waits to be used.
    pub applied: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dx12Status {
    pub enabled: bool,
    pub ready: bool,
    pub checks: Vec<Dx12Check>,
    pub paths: Dx12Paths,
    pub sources: BTreeMap<Dx12Component, Dx12Source>,
    pub updates: Dx12Updates,
    pub channel: Dx12ChannelState,
    /// What to tell the user after a change.
    pub message: Option<String>,
    pub fork_update: Option<ForkUpdate>,
}

/// A start that was handed to the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dx12Launch {
    pub notice: String,
    /// The folder with the configuration files as they were.
    pub backup: PathBuf,
}

/// What `wwmi-dx12` asks for in `Engine.ini`, so that the textures of Mods are loaded in full.
const TEXTURES: [(&str, Option<f64>); 6] = [
    ("r.TextureStreaming", Some(1.)),
    ("r.Streaming.FullyLoadUsedTextures", Some(1.)),
    ("r.Streaming.Boost", Some(30.)),
    ("r.Streaming.MinBoost", Some(30.)),
    ("r.Streaming.HLODStrategy", Some(2.)),
    ("r.MipMapLODBias", Some(-1.)),
];

/// The last value of a key in one section.
fn ini_setting(text: &str, section: &str, key: &str) -> String {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([^;#=]+?)\s*=\s*(.*)$").unwrap());
    let mut inside = false;
    let mut value = String::new();
    for line in lines(text) {
        if let Some(name) = heading(line) {
            inside = name.eq_ignore_ascii_case(section);
        }
        let entry = ENTRY.captures(line).filter(|entry| inside && entry[1].trim().eq_ignore_ascii_case(key));
        if let Some(entry) = entry {
            value = entry[2].trim().to_owned();
        }
    }
    value
}

/// Points the add-on at the importer's folder and keeps every other setting. The file is written as
/// UTF-16: Windows reads paths outside the system's code page only from such a file.
fn with_wwmi_folder(text: &str, folder: &Path) -> Vec<u8> {
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*wwmi_dir\s*=").unwrap());
    let own = |line: &str| heading(line).map(|name| name.eq_ignore_ascii_case("wwmi-dx12"));
    let mut inside = false;
    let mut kept: Vec<String> = Vec::new();
    for line in lines(text) {
        inside = own(line).unwrap_or(inside);
        if !(inside && KEY.is_match(line)) {
            kept.push(line.to_owned());
        }
    }
    let setting = format!("wwmi_dir = {}", folder.display());
    match kept.iter().position(|line| own(line) == Some(true)) {
        Some(index) => kept.insert(index + 1, setting),
        None => kept.extend([String::new(), "[wwmi-dx12]".into(), setting, String::new()]),
    }
    let text = format!("\u{feff}{}", kept.join(line_end(text)));
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A configuration file, nothing when there is none.
fn read(file: &Path) -> Result<Option<Vec<u8>>> {
    match fs::metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        data => {
            ensure!(data?.len() <= 2 << 20, text!("configTooLarge"));
            Ok(Some(fs::read(file)?))
        }
    }
}

fn decode(bytes: Option<&[u8]>) -> Result<IniFile> {
    IniFile::decode(bytes).map_err(|_| Error::msg(text!("unknownConfigEncoding")))
}

/// Where everything is, from the game's program and its Mods folder. `addon_dir` stays empty here:
/// it depends on `ReShade.ini`.
pub fn resolve_paths(game_path: Option<&Path>, mods: Option<&Path>) -> Dx12Paths {
    let filled = |path: &&Path| !path.as_os_str().is_empty();
    let game_root = game_path.filter(filled).and_then(game_root);
    let mods = mods.filter(filled);
    Dx12Paths {
        win64: game_root.as_ref().map(|root| paths::resolve(root.join("Client/Binaries/Win64"))),
        game_root,
        wwmi: mods.and_then(Path::parent).map(Path::to_path_buf),
        mods: mods.map(Path::to_path_buf),
        addon_dir: None,
    }
}

/// The user's words with the renderer and, unless they name one, the best installed resources.
fn launch_args(game_root: &Path, args: &[String]) -> Vec<String> {
    static RENDERER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("(?i)^-{1,2}(?:dx11|d3d11|dx12|d3d12|vulkan|force-d3d11|force-d3d12)$").unwrap());
    static TIER: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)^-krqlv(?:=|$)").unwrap());
    let mut args: Vec<String> = args.iter().filter(|word| !RENDERER.is_match(word)).cloned().collect();
    if !args.iter().any(|word| TIER.is_match(word)) {
        let content = game_root.join("Client").join("Content");
        let tier = ["uhd", "hd", "sd"].into_iter().find(|tier| content.join(tier.to_uppercase()).is_dir());
        args.push(format!("-krqlv={}", tier.unwrap_or("hd")));
    }
    args.push("-dx12".into());
    args
}

/// What the service needs from the configuration, Windows and the game.
trait Host: Send + Sync {
    fn paths(&self) -> Result<Dx12Paths>;
    fn enabled(&self) -> bool;
    fn save_enabled(&self, enabled: bool) -> Result<()>;
    /// Fails while the game or a program that writes to its importer runs.
    fn assert_stopped(&self) -> Result<()>;
    fn inspect(&self, runtime: &Path) -> Result<Reshade>;
    fn start_helper(&self, request: &Path) -> Result<()>;
    fn outcome(&self, file: &Path) -> Option<Outcome>;
}

struct System;

impl Host for System {
    fn paths(&self) -> Result<Dx12Paths> {
        let game = settings::settings_game(Some(GAME_ID))?;
        Ok(resolve_paths(Some(Path::new(&game.text("gamePath"))), Some(Path::new(&game.text("modFolderPath")))))
    }
    fn enabled(&self) -> bool {
        settings::game(GAME_ID).is_some_and(|game| game.flag("wuwaDx12Enabled", false))
    }
    fn save_enabled(&self, enabled: bool) -> Result<()> {
        settings::update_game(GAME_ID, |game| game.set("wuwaDx12Enabled", enabled)).map(drop).map_err(|error| {
            error!("[DX12] settings: {error:#}");
            Error::msg(t!("backend.games.wuwaServices.saveDx12Failed"))
        })
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(running_programs(&[CLIENT, LAUNCHER, "XXMI Launcher.exe"])?.is_empty(), text!("closeGameBeforeDx12"));
        Ok(())
    }
    fn inspect(&self, runtime: &Path) -> Result<Reshade> {
        reshade::inspect(runtime)
    }
    fn start_helper(&self, request: &Path) -> Result<()> {
        launch::start_helper(request)
    }
    fn outcome(&self, file: &Path) -> Option<Outcome> {
        launch::wait_for_outcome(file)
    }
}

/// A configuration file a start changes.
struct Edit {
    file: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
    /// Nothing when there is no file yet.
    read_only: Option<bool>,
}

impl Edit {
    fn write(&self) -> Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        if self.read_only == Some(true) {
            set_read_only(&self.file, false)?;
        }
        fs::write(&self.file, &self.after)?;
        ensure!(fs::read(&self.file)? == self.after, text!("writeVerificationFailed"));
        Ok(set_read_only(&self.file, self.read_only == Some(true))?)
    }

    fn undo(&self) -> io::Result<()> {
        if self.file.is_file() {
            set_read_only(&self.file, false)?;
        }
        match &self.before {
            Some(contents) => {
                fs::write(&self.file, contents)?;
                set_read_only(&self.file, self.read_only == Some(true))
            }
            None if self.file.is_file() => fs::remove_file(&self.file),
            None => Ok(()),
        }
    }
}

/// What the checks that fail say, one line each.
fn complaints<'a>(checks: impl IntoIterator<Item = &'a Dx12Check>) -> String {
    let lines: Vec<String> = checks.into_iter().map(|check| format!("{}：{}", check.title, check.message)).collect();
    lines.join("\n")
}

struct Service {
    host: Box<dyn Host>,
    versions: Box<dyn Versions>,
    /// The fork's own releases, which [`Versions::fork`] reads once they are downloaded.
    releases: &'static dyn ComponentPackage,
    components: Components,
    /// The configuration files from before each start.
    backup_dir: PathBuf,
    /// Held while anything changes.
    changing: Mutex<()>,
}

impl Service {
    fn status(&self) -> Result<Dx12Status> {
        let mut paths = self.host.paths()?;
        let mut checks = Vec::new();
        let mut check = |id, title, ok, message| checks.push(Dx12Check { id, title, ok, message });
        let win64 = paths.win64.clone();
        let has_client = win64.as_ref().is_some_and(|folder| folder.join(CLIENT).is_file());
        let shown = win64.as_ref().map(|folder| folder.display().to_string());
        let missing = || t!("backend.wuwaDx12Components.gameExecutableRequired");
        check("game", text!("gameDirectoryTitle"), has_client, shown.unwrap_or_else(missing));

        let complete = paths.wwmi.as_ref().zip(paths.mods.as_ref()).is_some_and(|(wwmi, mods)| {
            let own = wwmi.join("Mods");
            wwmi.join("d3dx.ini").is_file() && wwmi.join("Core/WWMI").is_dir() && own.is_dir() && same_path(mods, &own)
        });
        let message = if paths.wwmi.is_some() { text!("modsStructureRequired") } else { text!("modsConfigurationRequired") };
        check("wwmi", text!("modsDirectoryTitle"), complete, message);
        let folder = paths.wwmi.as_ref().map(|folder| folder.to_string_lossy().into_owned()).unwrap_or_default();
        if folder.encode_utf16().count() >= 248 || folder.contains(['\r', '\n', '\0']) {
            check("path", text!("wwmiPathTitle"), false, text!("wwmiPathTooLong"));
        }

        let refused = |message: String| Reshade { message, ..Default::default() };
        let runtime = match &win64 {
            Some(folder) => self.host.inspect(&folder.join(RESHADE)).unwrap_or_else(|error| refused(error.to_string())),
            None => refused(text!("gameDirectoryRequired")),
        };
        check("reshade", "ReShade".into(), runtime.ok, runtime.message);

        paths.addon_dir = win64.clone();
        if let Some(folder) = &win64 {
            match read(&folder.join("ReShade.ini")).and_then(|bytes| decode(bytes.as_deref())) {
                Ok(ini) => {
                    let configured = ini_setting(&ini.text, "ADDON", "AddonPath");
                    if !configured.is_empty() {
                        paths.addon_dir = Some(paths::resolve(folder.join(configured)));
                    }
                    let switched_off = ini_setting(&ini.text, "ADDON", "DisabledAddons").to_lowercase();
                    if switched_off.contains("wwmi-dx12") || switched_off.contains("wwmi_dx12") {
                        check("disabled", text!("addonStatusTitle"), false, text!("addonDisabled"));
                    }
                }
                Err(error) => check("reshade-config", text!("reShadeConfigTitle"), false, error.to_string()),
            }
        }
        let (ok, message) = match &paths.addon_dir {
            Some(folder) => (is_x64_program(&folder.join(ADDON)), text!("addonInstallPath", addonDir = folder.display())),
            None => (false, text!("addonPackageRequired")),
        };
        check("addon", text!("addonTitle"), ok, message);

        let required = ["IbVbHash.cso", "BufCopy.cso", "dxc/dxcompiler.dll", "dxc/dxil.dll"].map(|name| format!("wwmi_dx12/{name}"));
        let missing: Vec<&str> = required
            .iter()
            .filter(|name| !win64.as_ref().is_some_and(|folder| folder.join(name).is_file()))
            .map(String::as_str)
            .collect();
        let message =
            if missing.is_empty() { text!("runtimeResourcesComplete") } else { text!("missingResources", path = missing.join("、")) };
        check("resources", text!("runtimeResourcesTitle"), missing.is_empty(), message);

        let mut sources = BTreeMap::new();
        for component in Dx12Component::ALL {
            let source = self.components.describe(&paths, component, self.versions.version(component))?;
            let message = match source.origin {
                Origin::Managed if !source.active => Some(text!("bundledComponentDisabled")),
                Origin::Missing if paths.game_root.is_some() => Some(text!("bundledComponentMissing")),
                _ => None,
            };
            let own = checks.iter_mut().find(|check| check.id == component.id());
            if let (Some(check), Some(message)) = (own, message) {
                check.message = message;
            }
            sources.insert(component, source);
        }
        let fork = self.versions.fork();
        let on_fork = is_fork(fork.as_ref(), &sources[&Dx12Component::Addon]);
        // The fork's numbers say nothing about the official add-on, which only waits to be used then.
        let official: BTreeMap<_, _> =
            sources.iter().filter(|(component, _)| !on_fork || **component != Dx12Component::Addon).map(|(id, source)| (*id, source.clone())).collect();
        Ok(Dx12Status {
            enabled: self.host.enabled(),
            ready: checks.iter().all(|check| check.ok),
            checks,
            paths,
            sources,
            updates: self.versions.state(&official),
            channel: Dx12ChannelState {
                current: if on_fork { Dx12Channel::Fork } else { Dx12Channel::Official },
                fork_updates: self.releases.state(fork.as_ref().map(|fork| fork.version.as_str())),
                fork: fork.map(|fork| ForkBuild { version: fork.version, build: fork.build }),
            },
            message: None,
            fork_update: None,
        })
    }

    /// One change at a time; another one is refused meanwhile.
    fn change<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        let _changing = match self.changing.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(guard)) => guard.into_inner(),
            Err(TryLockError::WouldBlock) => bail!(text!("operationInProgress")),
        };
        action()
    }

    fn with_message(&self, message: String) -> Result<Dx12Status> {
        Ok(Dx12Status { message: Some(message), ..self.status()? })
    }

    fn set_enabled(&self, enabled: bool) -> Result<Dx12Status> {
        self.change(|| {
            let state = self.status()?;
            if enabled {
                // What the manager installs itself may be missing. A file of the user's that does not work is theirs to fix.
                let installed = |id: &str| match id {
                    "resources" => true,
                    "reshade" => !state.sources[&Dx12Component::Reshade].active,
                    "addon" => !state.sources[&Dx12Component::Addon].active,
                    _ => false,
                };
                let blocked: Vec<_> = state.checks.iter().filter(|check| !check.ok && !installed(check.id)).collect();
                ensure!(blocked.is_empty(), complaints(blocked));
            }
            let mut message = if enabled { text!("enabledNotice") } else { text!("disabledNotice") };
            if state.paths.game_root.is_some() {
                let steps = Steps {
                    before: &|| self.host.assert_stopped(),
                    validate: &|| {
                        let state = if enabled { self.status()? } else { return Ok(()) };
                        ensure!(state.ready, complaints(state.checks.iter().filter(|check| !check.ok)));
                        Ok(())
                    },
                    commit: &|| self.host.save_enabled(enabled),
                };
                let notes = self.components.toggle(&state.paths, enabled, &*self.versions, steps)?;
                if !notes.is_empty() {
                    message = format!("{message} {}", notes.join("；"));
                }
            } else {
                self.host.save_enabled(enabled)?;
            }
            self.with_message(message)
        })
    }

    /// Replaces the add-on or ReShade, and puts it back when DX12 is on and would no longer work.
    fn replace(&self, state: &Dx12Status, component: Dx12Component, package: &Package, commit: &dyn Fn() -> Result<()>) -> Result<bool> {
        let steps = Steps {
            before: &|| self.host.assert_stopped(),
            validate: &|| {
                ensure!(!state.enabled || self.status()?.ready, text!("updatedEnvironmentInvalid"));
                Ok(())
            },
            commit,
        };
        self.components.update(&state.paths, component, package, steps)
    }

    fn set_channel(&self, channel: Dx12Channel) -> Result<Dx12Status> {
        self.change(|| {
            let state = self.status()?;
            if state.channel.current == channel {
                return Ok(state);
            }
            ensure!(state.sources[&Dx12Component::Addon].origin == Origin::Managed, text!("channelNeedsManaged"));
            let package = match channel {
                Dx12Channel::Fork => self.versions.fork().with_context(|| text!("forkMissing"))?.package()?,
                Dx12Channel::Official => self.versions.official(Dx12Component::Addon)?,
            };
            self.replace(&state, Dx12Component::Addon, &package, &|| Ok(()))?;
            self.with_message(text!("channelSwitched", version = package.version))
        })
    }

    fn check_updates(&self, force: bool) -> Result<Dx12Status> {
        std::thread::scope(|scope| {
            scope.spawn(|| self.releases.check(force));
            self.versions.check()
        })?;
        self.status()
    }

    /// An installed fork build is replaced with the new one, so the game has to be closed before
    /// anything is downloaded. An installed official add-on stays.
    fn update_fork(&self) -> Result<Dx12Status> {
        self.change(|| {
            let state = self.status()?;
            let installed = state.sources[&Dx12Component::Addon].origin == Origin::Managed;
            let applied = installed && state.channel.current == Dx12Channel::Fork;
            if applied {
                self.host.assert_stopped()?;
            }
            let released = self.releases.update(state.channel.fork.as_ref().map(|fork| fork.version.as_str()))?;
            if applied {
                let package = self.versions.fork().with_context(|| text!("forkMissing"))?.package()?;
                self.replace(&state, Dx12Component::Addon, &package, &|| Ok(()))?;
            }
            Ok(Dx12Status { fork_update: Some(ForkUpdate { version: released.version, applied }), ..self.status()? })
        })
    }

    fn update_component(&self, component: Dx12Component) -> Result<Dx12Status> {
        self.change(|| {
            let state = self.status()?;
            let source = &state.sources[&component];
            let commit = |package: &Package| self.versions.commit_update(component, package);
            if component == Dx12Component::Addon && state.channel.current == Dx12Channel::Fork {
                let package = self.versions.prepare_update(component, None)?;
                commit(&package)?;
                return self.with_message(text!("officialCached", version = package.version));
            }
            let package = self.versions.prepare_update(component, Some(&source.version))?;
            let replaced = self.replace(&state, component, &package, &|| commit(&package))?;
            let outcome = match (replaced, source.origin, source.active) {
                (false, Origin::User, _) => text!("cachedUpdateNotice"),
                (false, ..) => text!("installOnEnableNotice"),
                (true, _, true) => text!("enabledUpdateNotice"),
                (true, _, false) => text!("disabledUpdateNotice"),
            };
            self.with_message(text!("componentUpdated", label = component.name(), version = package.version, label2 = outcome))
        })
    }

    fn launch(&self, args: &[String]) -> Result<Dx12Launch> {
        self.change(|| {
            let state = self.status()?;
            ensure!(state.enabled, text!("dx12Disabled"));
            let failed = complaints(state.checks.iter().filter(|check| !check.ok));
            ensure!(state.ready, "{}{failed}", text!("environmentNotReadyPrefix"));
            let Dx12Paths { game_root: Some(game_root), win64: Some(win64), wwmi: Some(wwmi), .. } = &state.paths else {
                bail!(text!("launchFailed"));
            };
            self.host.assert_stopped()?;
            let edits = plan_edits(game_root, win64, wwmi)?;
            let backup = self.backup_dir.join(stamp());
            let request = save_request(&backup, &edits, game_root, &launch_args(game_root, args))?;
            let mut written = 0;
            let started = (|| {
                for edit in &edits {
                    written += 1;
                    if edit.before.as_ref() != Some(&edit.after) {
                        edit.write()?;
                    }
                }
                self.host.start_helper(&request)
            })();
            let failure = match started {
                Err(error) => error.to_string(),
                Ok(()) => match self.host.outcome(&backup.join(RESULT)) {
                    Some(Outcome { success: true, .. }) => return Ok(Dx12Launch { notice: text!("launchRequested"), backup }),
                    outcome => {
                        let refused = outcome.as_ref().is_some_and(|outcome| outcome.started == Some(false));
                        let reason = match outcome {
                            Some(outcome) => text!("launchError", error = outcome.error.unwrap_or_default()),
                            None => t!("desktop.wuwaDx12.helperResultMissing"),
                        };
                        // The game may be reading the files now.
                        ensure!(refused, text!("backupDetail", reason = reason, backup = backup.display()));
                        reason
                    }
                },
            };
            let changed = edits[..written].iter().filter(|edit| edit.before.as_ref() != Some(&edit.after));
            let stuck = changed.rev().filter(|edit| edit.undo().is_err());
            let stuck: Vec<String> = stuck.map(|edit| edit.file.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            if stuck.is_empty() {
                bail!("{failure}{}", text!("configRestoredSuffix"));
            }
            bail!("{failure}{}", text!("restoreFailedSuffix", path = stuck.join("、"), backup = backup.display()))
        })
    }
}

const RESULT: &str = "result.json";

/// The three files a start sets: the add-on's own, the engine's and the user's of the engine.
fn plan_edits(game_root: &Path, win64: &Path, wwmi: &Path) -> Result<[Edit; 3]> {
    let plan = |file: PathBuf, change: &dyn Fn(&IniFile) -> Vec<u8>| -> Result<Edit> {
        let before = read(&file)?;
        let after = change(&decode(before.as_deref())?);
        let read_only = before.as_ref().map(|_| fs::metadata(&file).is_ok_and(|data| data.permissions().readonly()));
        Ok(Edit { file: paths::resolve(file), before, after, read_only })
    };
    Ok([
        plan(win64.join("wwmi_dx12.ini"), &|ini| with_wwmi_folder(&ini.text, wwmi))?,
        plan(game_root.join("Client/Saved/Config/WindowsNoEditor/Engine.ini"), &|ini| {
            ini.encode(&edit_ini(&ini.text, &[("SystemSettings", &TEXTURES)]))
        })?,
        plan(game_root.join("Client/Config/UserEngine.ini"), &|ini| {
            // A distance the user or a tuning preset set stays.
            if ini_value(&ini.text, FOV).is_some() {
                ini.encode(&ini.text)
            } else {
                ini.encode(&edit_ini(&ini.text, &[("ConsoleVariables", &[(FOV, Some(BASE_FOV))])]))
            }
        })?,
    ])
}

/// Keeps the files as they are and writes what the helper needs.
fn save_request(backup: &Path, edits: &[Edit; 3], game_root: &Path, args: &[String]) -> Result<PathBuf> {
    /// The file mode as Node.js reports it, which the record has always held.
    const MODE: u32 = 0o100444;
    const WRITABLE: u32 = 0o222;
    fs::create_dir_all(backup)?;
    for (index, edit) in edits.iter().enumerate() {
        if let Some(contents) = &edit.before {
            fs::write(backup.join(format!("{index}.ini")), contents)?;
        }
    }
    let record = edits.iter().map(|edit| {
        let mode = edit.read_only.map(|read_only| if read_only { MODE } else { MODE | WRITABLE });
        json!({ "file": edit.file, "existed": edit.before.is_some(), "mode": mode })
    });
    fs::write(backup.join("backup.json"), serde_json::to_string_pretty(&record.collect::<Vec<_>>())?)?;
    let request = Request {
        game_root: game_root.to_path_buf(),
        engine: edits[1].file.clone(),
        result_file: backup.join(RESULT),
        arguments: args.iter().map(|word| quote_argument(word)).collect::<Vec<_>>().join(" "),
        engine_read_only: edits[1].read_only == Some(true),
    };
    let file = backup.join("launch.json");
    fs::write(&file, serde_json::to_string(&request)?)?;
    Ok(file)
}

fn service() -> &'static Service {
    static SERVICE: LazyLock<Service> = LazyLock::new(|| {
        let state = paths::profile_dir().join("wuwa-dx12");
        let releases = component_package(Component::WwmiDx12);
        let bundled = paths::components_dir().join("wwmi-dx12");
        Service {
            host: Box::new(System),
            versions: Box::new(Packages::new(bundled, packages_dir(), packages::fetch, || releases.active().ok())),
            releases,
            components: Components { state_dir: state.join("components") },
            backup_dir: state.join("config-backups"),
            changing: Mutex::new(()),
        }
    });
    &SERVICE
}

pub fn status() -> Result<Dx12Status> {
    service().status()
}

/// Asks for new versions of ReShade, the add-on and its fork. Failures are part of the answer.
pub fn check_updates(force: bool) -> Result<Dx12Status> {
    service().check_updates(force)
}

/// Starts the game with `-dx12`. `args` are the user's own.
pub fn launch(args: &[String]) -> Result<Dx12Launch> {
    service().launch(args)
}

/// Installs what is missing or takes the manager's files out, and remembers the choice.
pub fn set_enabled(enabled: bool) -> Result<Dx12Status> {
    service().set_enabled(enabled)
}

pub fn set_channel(channel: Dx12Channel) -> Result<Dx12Status> {
    service().set_channel(channel)
}

pub fn update_component(component: Dx12Component) -> Result<Dx12Status> {
    service().update_component(component)
}

pub fn update_fork() -> Result<Dx12Status> {
    service().update_fork()
}

#[cfg(test)]
pub(in crate::games::wuwa) mod tests {
    use std::sync::{
        Arc, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    };

    use super::*;
    use crate::{
        games::genshin::diagnostics::tests::library,
        install::{component_updates::InstalledPackage, mi_forks::{Bundle, Manifest}},
        support::hash::sha256,
    };

    pub fn addon_files(mark: &str) -> Vec<(String, Vec<u8>)> {
        [
            (ADDON, library(mark)),
            ("wwmi_dx12/IbVbHash.cso", b"shader".to_vec()),
            ("wwmi_dx12/BufCopy.cso", b"copy".to_vec()),
            ("wwmi_dx12/dxc/dxcompiler.dll", library("")),
            ("wwmi_dx12/dxc/dxil.dll", library("")),
            ("wwmi_dx12/LICENSE", b"license".to_vec()),
            ("wwmi_dx12/licenses/ReShade-LICENSE.md", b"BSD".to_vec()),
        ]
        .map(|(name, contents)| (name.to_owned(), contents))
        .into()
    }

    fn package(version: &str, files: Vec<(String, Vec<u8>)>) -> Package {
        Package { version: version.into(), info: None, files }
    }

    #[derive(Default)]
    struct State {
        enabled: AtomicBool,
        running: AtomicBool,
        unsaved: AtomicBool,
        outcome: Mutex<Option<Outcome>>,
        requests: Mutex<Vec<Request>>,
        /// Kinds asked for, and what the fork and the official add-on are now.
        asked: Mutex<Vec<Dx12Component>>,
        fork: Mutex<Option<Bundle>>,
        official: Mutex<Option<Package>>,
        next: Mutex<Option<Package>>,
        released: Mutex<Option<Bundle>>,
        downloads: AtomicUsize,
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[derive(Clone)]
    struct Fake(PathBuf, Arc<State>);

    impl Host for Fake {
        fn paths(&self) -> Result<Dx12Paths> {
            Ok(resolve_paths(Some(&self.0.join("鸣潮 & Game/Client/Binaries/Win64").join(CLIENT)), Some(&self.0.join("WWMI/Mods"))))
        }
        fn enabled(&self) -> bool {
            self.1.enabled.load(SeqCst)
        }
        fn save_enabled(&self, enabled: bool) -> Result<()> {
            ensure!(!self.1.unsaved.load(SeqCst), "not saved");
            self.1.enabled.store(enabled, SeqCst);
            Ok(())
        }
        fn assert_stopped(&self) -> Result<()> {
            ensure!(!self.1.running.load(SeqCst), "game running");
            Ok(())
        }
        fn inspect(&self, runtime: &Path) -> Result<Reshade> {
            Ok(Reshade { ok: runtime.exists(), version: None, message: "ReShade".into() })
        }
        fn start_helper(&self, request: &Path) -> Result<()> {
            lock(&self.1.requests).push(serde_json::from_slice(&fs::read(request)?)?);
            Ok(())
        }
        fn outcome(&self, _file: &Path) -> Option<Outcome> {
            lock(&self.1.outcome).clone()
        }
    }

    impl Versions for Fake {
        fn version(&self, component: Dx12Component) -> String {
            packages::default_package(component).version
        }
        fn official(&self, component: Dx12Component) -> Result<Package> {
            lock(&self.1.asked).push(component);
            let license = ("wwmi_dx12/licenses/ReShade-LICENSE.md".to_owned(), b"BSD".to_vec());
            Ok(match component {
                Dx12Component::Reshade => package("6.8.0", vec![(RESHADE.into(), library("")), license]),
                Dx12Component::Addon => lock(&self.1.official).clone().unwrap_or_else(|| package("2026.10.3", addon_files(""))),
            })
        }
        fn fork(&self) -> Option<packages::Fork> {
            packages::Fork::of(lock(&self.1.fork).as_ref()?)
        }
        fn state(&self, _sources: &BTreeMap<Dx12Component, Dx12Source>) -> Dx12Updates {
            Dx12Updates::default()
        }
        fn check(&self) -> Result<()> {
            Ok(())
        }
        fn prepare_update(&self, _component: Dx12Component, _current: Option<&str>) -> Result<Package> {
            lock(&self.1.next).clone().context("nothing newer")
        }
        fn commit_update(&self, _component: Dx12Component, package: &Package) -> Result<()> {
            *lock(&self.1.official) = Some(package.clone());
            Ok(())
        }
    }

    impl ComponentPackage for Fake {
        fn active(&self) -> Result<Bundle> {
            bail!("unused")
        }
        fn check(&self, _force: bool) {}
        fn state(&self, _current: Option<&str>) -> PackageUpdates {
            PackageUpdates::default()
        }
        fn update(&self, _current: Option<&str>) -> Result<InstalledPackage> {
            self.1.downloads.fetch_add(1, SeqCst);
            let bundle = lock(&self.1.released).clone().context("nothing newer")?;
            let version = bundle.manifest.version.clone().unwrap_or_default();
            *lock(&self.1.fork) = Some(bundle);
            Ok(InstalledPackage { version, source_commit: String::new() })
        }
    }

    struct Fixture {
        folder: tempfile::TempDir,
        state: Arc<State>,
        service: Service,
    }

    impl Fixture {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let state = Arc::new(State::default());
            let fake = Fake(paths::resolve(folder.path()), state.clone());
            let service = Service {
                host: Box::new(fake.clone()),
                versions: Box::new(fake.clone()),
                releases: Box::leak(Box::new(fake)),
                components: Components { state_dir: folder.path().join("state") },
                backup_dir: folder.path().join("backups"),
                changing: Mutex::new(()),
            };
            let fixture = Self { folder, state, service };
            fixture.write("鸣潮 & Game/Wuthering Waves.exe", b"game");
            fixture.write("鸣潮 & Game/Client/Binaries/Win64/Client-Win64-Shipping.exe", b"client");
            fixture.write("WWMI/d3dx.ini", b"WWMI");
            fs::create_dir_all(fixture.path("WWMI/Core/WWMI")).unwrap();
            fs::create_dir_all(fixture.path("WWMI/Mods")).unwrap();
            fixture
        }
        fn path(&self, relative: &str) -> PathBuf {
            paths::resolve(self.folder.path().join(relative))
        }
        fn write(&self, relative: &str, contents: &[u8]) -> PathBuf {
            let file = self.path(relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, contents).unwrap();
            file
        }
        fn win64(&self, name: &str) -> PathBuf {
            self.path("鸣潮 & Game/Client/Binaries/Win64").join(name)
        }
        fn source(&self, component: Dx12Component) -> Dx12Source {
            self.service.status().unwrap().sources[&component].clone()
        }
        /// A build of the fork on disk.
        fn fork(&self, mark: &str, version: &str) -> Bundle {
            let files = addon_files(mark).into_iter();
            let files: Vec<_> = files.map(|(name, contents)| (self.write(&format!("{mark}/{name}"), &contents), name, sha256(&contents))).collect();
            Bundle {
                manifest: Manifest {
                    source_commit: "a".repeat(40),
                    version: Some(version.into()),
                    files: files.iter().map(|(_, name, digest)| (name.clone(), digest.clone())).collect(),
                    ..Default::default()
                },
                files: files.into_iter().map(|(file, name, _)| (name, file)).collect(),
                ..Default::default()
            }
        }
        fn addon(&self) -> Vec<u8> {
            fs::read(self.win64(ADDON)).unwrap()
        }
    }

    #[test]
    fn components_are_installed_kept_aside_and_brought_back() {
        let fixture = Fixture::new();
        let ini = fixture.write("鸣潮 & Game/Client/Binaries/Win64/ReShade.ini", b"[GENERAL]\nPresetPath=user.ini\n");
        assert!(!fixture.service.status().unwrap().ready && lock(&fixture.state.asked).is_empty());
        let state = fixture.service.set_enabled(true).unwrap();
        assert!(state.ready && state.enabled && state.message.is_some());
        assert_eq!(state.sources[&Dx12Component::Reshade].origin, Origin::Managed);
        fixture.service.set_enabled(false).unwrap();
        for name in [RESHADE, ADDON] {
            assert!(!fixture.win64(name).exists() && fixture.win64(&format!("{name}.qaqr-disabled")).exists());
        }
        assert!(!fixture.source(Dx12Component::Addon).active);
        assert_eq!(fs::read(ini).unwrap(), b"[GENERAL]\nPresetPath=user.ini\n");
        assert!(fixture.service.set_enabled(true).unwrap().sources[&Dx12Component::Addon].active);
        // A failure at the very end leaves everything on.
        fixture.state.unsaved.store(true, SeqCst);
        assert!(fixture.service.set_enabled(false).unwrap_err().to_string().starts_with("not saved"));
        assert!(fixture.service.status().unwrap().ready);
    }

    #[test]
    fn the_users_files_come_first_and_stay() {
        let fixture = Fixture::new();
        let custom = fixture.path("Custom Addons");
        fixture.write("鸣潮 & Game/Client/Binaries/Win64/dxgi.dll", &library("user"));
        let ini = format!("[ADDON]\nAddonPath={}\n", custom.display());
        fixture.write("鸣潮 & Game/Client/Binaries/Win64/ReShade.ini", ini.as_bytes());
        *lock(&fixture.state.fork) = Some(fixture.fork("fork", "2026.11.1.2"));
        let state = fixture.service.set_enabled(true).unwrap();
        // The fork's build is preferred, and nothing had to be downloaded.
        assert!(lock(&fixture.state.asked).is_empty());
        assert_eq!((state.sources[&Dx12Component::Reshade].origin, state.channel.current), (Origin::User, Dx12Channel::Fork));
        assert_eq!(fs::read(custom.join(ADDON)).unwrap(), library("fork"));
        fixture.service.set_enabled(false).unwrap();
        assert!(!custom.join(ADDON).exists() && fs::read(fixture.win64(RESHADE)).unwrap() == library("user"));
        fs::write(custom.join(ADDON), library("user addon")).unwrap();
        fixture.service.set_enabled(true).unwrap();
        let state = fixture.service.set_enabled(false).unwrap();
        assert!(state.message.unwrap().contains(ADDON));
        assert_eq!(fs::read(custom.join(ADDON)).unwrap(), library("user addon"));
        assert_eq!(state.sources[&Dx12Component::Addon].origin, Origin::User);
        assert!(fixture.service.set_channel(Dx12Channel::Fork).is_err());
    }

    #[test]
    fn a_running_game_and_a_wrong_folder_change_nothing() {
        let fixture = Fixture::new();
        fixture.state.running.store(true, SeqCst);
        assert!(fixture.service.set_enabled(true).unwrap_err().to_string().starts_with("game running"));
        assert!(!fixture.win64(RESHADE).exists());
        fixture.state.running.store(false, SeqCst);
        fs::remove_file(fixture.path("WWMI/d3dx.ini")).unwrap();
        assert!(fixture.service.set_enabled(true).unwrap_err().to_string().contains("Mods"));
        assert!(!fixture.win64(RESHADE).exists());
        assert!(resolve_paths(Some(Path::new("")), Some(Path::new(""))) == Dx12Paths::default());
    }

    #[test]
    fn an_update_keeps_the_users_shaders_and_goes_back_when_it_does_not_work() {
        let fixture = Fixture::new();
        fixture.service.set_enabled(true).unwrap();
        let shader = fixture.write("鸣潮 & Game/Client/Binaries/Win64/wwmi_dx12/IbVbHash.cso", b"user shader");
        set_read_only(&fixture.win64(ADDON), true).unwrap();
        *lock(&fixture.state.next) = Some(package("2026.11.1", addon_files("new")));
        let state = fixture.service.update_component(Dx12Component::Addon).unwrap();
        assert_eq!(state.sources[&Dx12Component::Addon].version, "2026.11.1");
        assert!(fixture.addon() == library("new") && fs::metadata(fixture.win64(ADDON)).unwrap().permissions().readonly());
        assert_eq!(fs::read(&shader).unwrap(), b"user shader");

        let failing = Steps { before: &|| Ok(()), validate: &|| bail!("does not work"), commit: &|| Ok(()) };
        let result = fixture.service.components.update(&state.paths, Dx12Component::Addon, &package("2026.12.1", addon_files("bad")), failing);
        assert!(result.unwrap_err().to_string().starts_with("does not work"));
        assert_eq!((fixture.addon(), fixture.source(Dx12Component::Addon).version.as_str()), (library("new"), "2026.11.1"));
        set_read_only(&fixture.win64(ADDON), false).unwrap();

        // While DX12 is off the file kept aside is replaced, and DX12 stays off.
        fixture.service.set_enabled(false).unwrap();
        *lock(&fixture.state.next) = Some(package("2026.12.1", addon_files("newer")));
        fixture.service.update_component(Dx12Component::Addon).unwrap();
        assert!(!fixture.win64(ADDON).exists());
        assert_eq!(fs::read(fixture.win64("wwmi_dx12.addon64.qaqr-disabled")).unwrap(), library("newer"));
    }

    #[test]
    fn the_fork_and_the_official_build_take_turns() {
        let fixture = Fixture::new();
        fixture.service.set_enabled(true).unwrap();
        *lock(&fixture.state.fork) = Some(fixture.fork("fork", "2026.10.4"));
        *lock(&fixture.state.released) = Some(fixture.fork("next", "2026.11.3.1.10"));
        // On the official build a new release only waits, even while the game runs.
        fixture.state.running.store(true, SeqCst);
        let state = fixture.service.update_fork().unwrap();
        assert_eq!(state.fork_update, Some(ForkUpdate { version: "2026.11.3.1.10".into(), applied: false }));
        assert_eq!((fixture.addon(), state.channel.current), (library(""), Dx12Channel::Official));
        fixture.state.running.store(false, SeqCst);

        *lock(&fixture.state.fork) = Some(fixture.fork("fork", "2026.10.4"));
        let state = fixture.service.set_channel(Dx12Channel::Fork).unwrap();
        assert_eq!((fixture.addon(), state.channel.current), (library("fork"), Dx12Channel::Fork));
        // The official build is updated beside it.
        *lock(&fixture.state.next) = Some(package("2026.11.1", addon_files("official")));
        fixture.service.update_component(Dx12Component::Addon).unwrap();
        assert_eq!(fixture.addon(), library("fork"));
        // A running game keeps the build it has, and nothing is downloaded for it.
        fixture.state.running.store(true, SeqCst);
        fixture.state.downloads.store(0, SeqCst);
        assert!(fixture.service.update_fork().is_err());
        assert_eq!((fixture.state.downloads.load(SeqCst), fixture.addon()), (0, library("fork")));
        fixture.state.running.store(false, SeqCst);
        assert!(fixture.service.update_fork().unwrap().fork_update.unwrap().applied);
        assert_eq!((fixture.addon(), fixture.source(Dx12Component::Addon).version.as_str()), (library("next"), "2026.11.3.1.10"));
        fixture.service.set_enabled(false).unwrap();
        let state = fixture.service.set_channel(Dx12Channel::Official).unwrap();
        assert!(!state.enabled && !fixture.win64(ADDON).exists() && state.channel.current == Dx12Channel::Official);
        fixture.service.set_enabled(true).unwrap();
        assert_eq!(fixture.addon(), library("official"));
    }

    #[test]
    fn a_start_sets_the_files_and_a_refused_one_puts_them_back() {
        let fixture = Fixture::new();
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let root = "鸣潮 & Game/Client";
        let addon = fixture.write(
            &format!("{root}/Binaries/Win64/wwmi_dx12.ini"),
            &wide("\u{feff}[wwmi-dx12]\r\nwwmi_dir = old\r\ndebug = 1\r\n"),
        );
        let engine = fixture.write(
            &format!("{root}/Saved/Config/WindowsNoEditor/Engine.ini"),
            b"; note\n[SystemSettings]\nr.Other=7\nr.Streaming.Boost=2\n",
        );
        let user = fixture.write(&format!("{root}/Config/UserEngine.ini"), format!("[ConsoleVariables]\n{FOV}=384\n").as_bytes());
        set_read_only(&engine, true).unwrap();
        let files = || [&addon, &engine, &user].map(|file| fs::read(file).unwrap());
        assert!(fixture.service.launch(&[]).is_err());
        fixture.service.set_enabled(true).unwrap();
        let original = files();
        *lock(&fixture.state.outcome) = Some(Outcome { success: false, error: Some("refused".into()), started: Some(false) });
        assert!(fixture.service.launch(&[]).unwrap_err().to_string().contains("refused"));
        assert_eq!(files(), original);
        assert!(fs::metadata(&engine).unwrap().permissions().readonly());

        *lock(&fixture.state.outcome) = Some(Outcome { success: true, ..Default::default() });
        let result = fixture.service.launch(&["-dx11", "-krqlv=sd", "-windowed"].map(str::to_owned)).unwrap();
        let [addon_after, engine_after, user_after] = files();
        let folder = fixture.path("WWMI");
        assert_eq!(addon_after, wide(&format!("\u{feff}[wwmi-dx12]\r\nwwmi_dir = {}\r\ndebug = 1\r\n", folder.display())));
        let engine_after = String::from_utf8(engine_after).unwrap();
        assert!(engine_after.contains("r.Streaming.Boost=30\n") && engine_after.contains("r.Other=7") && !engine_after.contains("Boost=2\n"));
        assert_eq!(user_after, original[2]);
        assert_eq!(fs::read(result.backup.join("1.ini")).unwrap(), original[1]);
        let record: Value = serde_json::from_slice(&fs::read(result.backup.join("backup.json")).unwrap()).unwrap();
        assert_eq!((&record[0]["mode"], &record[1]["mode"]), (&json!(33206), &json!(33060)));
        let request = lock(&fixture.state.requests).last().cloned().unwrap();
        assert_eq!(request.arguments, r#""-krqlv=sd" "-windowed" "-dx12""#);
        assert!(request.engine_read_only && request.engine == engine);
        // Without an answer the game may be running, so the files stay as they are.
        *lock(&fixture.state.outcome) = None;
        assert!(fixture.service.launch(&[]).unwrap_err().to_string().contains(&t!("desktop.wuwaDx12.helperResultMissing")));
        assert_eq!(files()[0], addon_after);
        set_read_only(&engine, false).unwrap();
        assert_eq!(launch_args(&fixture.path("鸣潮 & Game"), &["-d3d11".into()]), ["-krqlv=hd", "-dx12"]);
    }

    #[test]
    fn a_new_file_for_the_add_on_names_the_folder() {
        let bytes = with_wwmi_folder("", Path::new(r"D:\模组\WWMI"));
        let text = "\u{feff}\n\n[wwmi-dx12]\nwwmi_dir = D:\\模组\\WWMI\n";
        assert_eq!(bytes, text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
        assert_eq!(ini_setting("[ADDON]\nAddonPath=a\n[Other]\nAddonPath=b\n[addon]\naddonpath = c ", "ADDON", "AddonPath"), "c");
    }
}
