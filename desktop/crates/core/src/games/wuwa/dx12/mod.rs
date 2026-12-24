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
