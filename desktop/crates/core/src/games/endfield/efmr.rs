//! EFMR, Endfield's native Vulkan Mod loader. It runs from its own folder, `data/EFMR`, and the manager
//! starts the game with it. The folder holds the files of the component package, the Mods, the
//! manager's bridges (`qaqm/`), and the runtime's log and settings.

use std::{
    collections::HashMap,
    fs,
    sync::{
        Arc, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use super::{
    efmr_control::{self, LoadedScripts},
    efmr_diagnostics::{self, DiagnosticChange, DiagnosticUpdate, Diagnostics},
    efmr_keys::{self, EfmrHotkeys},
    native_camera::{self, CameraField, CameraSettings, CameraValue},
    native_runtime::{LocalRuntime, RuntimeSnapshot},
    native_runtime_reader::RuntimeReader,
    native_settings::{self, NameSettings, NativeOptions, OptionField, ProfileChange, UidSettings},
    present_method::{PresentMethod, Vendor},
    vulkan::{Check, ForkBuild},
};
use crate::{
    install::{
        component_updates::{ComponentPackage, PackageUpdates},
        mi_forks::{self, Bundle, Replacement},
    },
    json_store,
    prelude::*,
};

pub const RUNTIME: &str = "efmr.dll";
pub const LOADER: &str = "EFMRLoader.exe";
const STATUS: &str = "loader-status.json";
/// The manager adds its include lines to it, so an existing one is never replaced.
const ROOT_CONFIG: &str = "d3dx.ini";
const ELEVATION_REQUIRED: &str = "740";
/// Loaders from 1.1.0.279 take further DLLs along. An older one refuses the argument and starts nothing.
const COMPANION_ARGUMENT: &str = "--with";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EfmrPaths {
    pub root: PathBuf,
    pub mods: PathBuf,
    /// Endfield's program. Nothing until it is set.
    pub game: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EfmrStatus {
    pub installed: bool,
    /// EFMR is the game's loader, rather than EFMI.
    pub current: bool,
    /// It is, and it is switched on.
    pub enabled: bool,
    pub version: Option<String>,
    /// The short source commit. Nothing for files that are not those of the package.
    pub build: Option<String>,
    /// The files differ from the package and are replaced before the next start.
    pub outdated: bool,
    /// Every check passed.
    pub ready: bool,
    pub checks: Vec<Check>,
    /// The settings are nothing while EFMR is not installed.
    pub uid: Option<UidSettings>,
    pub names: Option<NameSettings>,
    pub options: Option<NativeOptions>,
    pub camera: Option<CameraSettings>,
    /// The package at hand.
    pub package: Option<ForkBuild>,
    pub updates: PackageUpdates,
    pub paths: EfmrPaths,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EfmrUpdate {
    pub status: EfmrStatus,
    /// The version of the package now.
    pub updated: Option<String>,
    /// The installed files were replaced with it.
    pub applied: bool,
}

/// What shows of the profile, after a change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSettings {
    pub uid: UidSettings,
    pub names: NameSettings,
}

/// How to start the game through EFMR.
#[derive(Clone, Debug, Default)]
pub struct EfmrLaunch {
    pub game_path: PathBuf,
    /// The official launcher's `Games.exe`, which then is the game's parent.
    pub launch_parent: Option<PathBuf>,
    /// Arguments of the user's for the game.
    pub arguments: Vec<String>,
    /// DLLs of other tools the loader takes along.
    pub libraries: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EfmrLaunched {
    pub pid: Option<u32>,
    /// Why one of the libraries did not come along.
    pub skipped: Option<String>,
}

/// What the service needs of the rest of the manager.
pub(super) trait EfmrHost: Send + Sync {
    fn game_path(&self) -> Option<PathBuf>;
    fn graphics(&self) -> PresentMethod;
    /// Fails while the game runs.
    fn assert_stopped(&self) -> Result<()>;
    /// The loader needs administrator rights.
    fn start_loader(&self, program: &Path, folder: &Path, arguments: &[String]) -> Result<()>;
    fn has_legacy_runtime(&self) -> bool;
    fn is_current(&self) -> bool;
    fn is_enabled(&self) -> bool;
    fn changed(&self);
}

pub struct EfmrService {
    pub root: PathBuf,
    package: &'static dyn ComponentPackage,
    host: Box<dyn EfmrHost>,
    /// One change of the files at a time; another one is refused.
    busy: AtomicBool,
    /// Settings are written one after another.
    writing: Mutex<()>,
    reader: RuntimeReader,
    launch_timeout: Duration,
}

/// What is read from a program's file.
struct Program {
    sha256: String,
    version: Option<String>,
    takes_companions: bool,
}

/// Reads a program's file, again only after it changed: a setting asks for the version each time.
fn program(file: &Path) -> Option<Arc<Program>> {
    type Known = HashMap<PathBuf, ((u64, SystemTime), Arc<Program>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    let data = fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    let stamp = (data.len(), data.modified().ok()?);
    let known = |known: &Known| known.get(file).filter(|entry| entry.0 == stamp).map(|entry| entry.1.clone());
    if let Some(program) = known(&KNOWN.lock().unwrap_or_else(PoisonError::into_inner)) {
        return Some(program);
    }
    let bytes = fs::read(file).ok()?;
    let program = Arc::new(Program {
        sha256: mi_forks::sha256(&bytes),
        version: mi_forks::pe_version(&bytes),
        takes_companions: mi_forks::contains_wide(&bytes, COMPANION_ARGUMENT),
    });
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner).insert(file.to_owned(), (stamp, program.clone()));
    Some(program)
}

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.efmr.{key}")))
}

fn loader_failure(code: impl std::fmt::Display) -> Error {
    anyhow::anyhow!(t!("backend.efmr.loaderFailed", code = code))
}

/// The words the loader passes on to the game. The renderer is the runtime's to choose.
fn game_arguments(arguments: &[String]) -> impl Iterator<Item = &String> {
    arguments.iter().filter(|word| {
        !["-force-d3d11", "-force-d3d12", "-force-vulkan"].iter().any(|renderer| word.eq_ignore_ascii_case(renderer))
    })
}

/// `loader-status.json` as EFMRLoader and EFFLoader write it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct LoaderStatus {
    pub request: String,
    pub state: String,
    pub pid: Option<u32>,
    error: Value,
}

impl LoaderStatus {
    /// The last report, if the loader has written a whole one.
    pub fn read(root: &Path) -> Option<Self> {
        json_store::read(&root.join(STATUS)).ok()
    }
    /// The error's number or name. Zero is none.
    pub fn error(&self) -> Option<String> {
        match &self.error {
            Value::Number(number) if number.as_f64() != Some(0.) => Some(number.to_string()),
            Value::String(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        }
    }
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The installed runtime against the package.
struct Local {
    version: Option<String>,
    outdated: bool,
    build: Option<String>,
}

impl EfmrService {
    pub(super) fn new(root: PathBuf, package: &'static dyn ComponentPackage, host: impl EfmrHost + 'static) -> Self {
        Self {
            root: paths::resolve(root),
            package,
            host: Box::new(host),
            busy: AtomicBool::new(false),
            writing: Mutex::new(()),
            reader: RuntimeReader::new(),
            launch_timeout: Duration::from_secs(30),
        }
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn is_installed(&self) -> bool {
        self.at(RUNTIME).is_file() && self.at(LOADER).is_file()
    }

    fn require_installed(&self) -> Result<()> {
        ensure!(self.is_installed(), t!("backend.efmr.notInstalled", path = self.root.display()));
        Ok(())
    }

    /// The version of the installed runtime.
    pub fn version(&self) -> Option<String> {
        program(&self.at(RUNTIME))?.version.clone()
    }

    /// The runtime and its loader decide; the scripts beside them come from the same package.
    fn is_outdated(&self, package: Option<&Bundle>) -> bool {
        package.is_none_or(|package| {
            [RUNTIME, LOADER].into_iter().any(|name| {
                let digest = program(&self.at(name)).map(|program| program.sha256.clone());
                digest.as_ref() != package.manifest.files.get(name)
            })
        })
    }

    fn local(&self, package: Option<&Bundle>) -> Option<Local> {
        if !self.is_installed() {
            return None;
        }
        let outdated = self.is_outdated(package);
        let build = package.filter(|_| !outdated).map(|package| package.manifest.build());
        Some(Local { version: self.version(), outdated, build })
    }

    pub fn status(&self) -> EfmrStatus {
        let game = self.host.game_path();
        let package = self.package.active().ok();
        let local = self.local(package.as_ref());
        let graphics = self.host.graphics();
        let nvidia = graphics.vendor == Vendor::Nvidia;
        let check = |id: &str, title: String, ok: bool, message: String| Check { id: id.into(), title, ok, message };
        let game_message = game.as_ref().map(|game| game.display().to_string());
        let gpu = if nvidia { graphics.gpu.unwrap_or_else(|| "NVIDIA".into()) } else { t!("backend.efmr.nvidiaOnly") };
        let files = match &local {
            None => "backend.efmr.notInstalled",
            Some(local) if local.outdated => "backend.efmr.filesOutdated",
            Some(_) => "backend.efmr.filesReady",
        };
        let current_files = local.as_ref().is_some_and(|local| !local.outdated);
        let checks = vec![
            check(
                "game",
                t!("backend.efmr.gameTitle"),
                game.as_ref().is_some_and(|game| game.is_file()),
                game_message.unwrap_or_else(|| t!("backend.efmr.gameRequired")),
            ),
            check("gpu", "NVIDIA".into(), nvidia, gpu),
            check("files", t!("backend.efmr.filesTitle"), current_files, t!(files, path = self.root.display())),
        ];
        let version = local.as_ref().and_then(|local| local.version.clone());
        let installed = local.is_some();
        let current = self.host.is_current();
        let package = package.map(|package| ForkBuild { build: package.manifest.build(), version: package.manifest.version });
        EfmrStatus {
            installed,
            current,
            enabled: current && self.host.is_enabled(),
            build: local.as_ref().and_then(|local| local.build.clone()),
            outdated: local.as_ref().is_some_and(|local| local.outdated),
            ready: checks.iter().all(|check| check.ok),
            checks,
            uid: installed.then(|| native_settings::uid_settings(&self.root)),
            names: installed.then(|| native_settings::name_settings(&self.root)),
            options: installed.then(|| native_settings::native_options(&self.root, version.as_deref())),
            camera: installed.then(|| native_camera::camera_settings(&self.root, version.as_deref())),
            version,
            updates: self.package.state(package.as_ref().and_then(|package| package.version.as_deref())),
            package,
            paths: EfmrPaths { root: self.root.clone(), mods: self.at("Mods"), game },
        }
    }

    /// Runs one change of the files. Whoever listens for changes can start the next one.
    fn locked<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.busy.swap(true, Ordering::Acquire) {
            return Err(failure("operationInProgress"));
        }
        let busy = Busy(&self.busy);
        let result = action()?;
        drop(busy);
        self.host.changed();
        Ok(result)
    }

    /// Every file of the package goes into the folder, the root configuration only when there is none.
    fn install_files(&self) -> Result<()> {
        let package = self.package.active().map_err(|error| {
            warn!("EFMR package: {error:#}");
            failure("packageMissing")
        })?;
        self.host.assert_stopped()?;
        let wanted = |relative: &&String| *relative != ROOT_CONFIG || !self.at(ROOT_CONFIG).exists();
        let read = |relative: &String| -> Result<Replacement> {
            Ok(Replacement::write(relative, package.read(relative).ok_or_else(|| failure("packageMissing"))?))
        };
        let mut plans = package.files.keys().filter(wanted).map(read).collect::<Result<Vec<_>>>()?;
        // A repair must not recreate settings the user removed. Migration brings its own files from EFMI.
        if !self.at(RUNTIME).exists() && !self.at(LOADER).exists() && !self.host.has_legacy_runtime() {
            let settings = native_settings::initial_settings(package.manifest.version.as_deref())
                .into_iter()
                .chain([native_camera::initial_settings()]);
            plans.extend(settings.filter(|plan| !self.at(&plan.relative).exists()));
        }
        fs::create_dir_all(&self.root)?;
        mi_forks::replace_files(&self.root, &plans)?;
        fs::create_dir_all(self.at("Mods"))?;
        Ok(())
    }

    pub fn install(&self) -> Result<EfmrStatus> {
        self.locked(|| self.install_files())?;
        Ok(self.status())
    }

    /// Brings the folder up to the package, before a launch and before EFMR becomes the game's loader.
    pub fn prepare_launch(&self) -> Result<()> {
        self.locked(|| {
            if !self.is_installed() || self.is_outdated(self.package.active().ok().as_ref()) {
                self.install_files()?;
            }
            Ok(())
        })
    }

    /// What the last start of the game logged. Nothing while EFMR is not installed.
    pub fn runtime(&self) -> Option<RuntimeSnapshot> {
        let package = self.package.active().ok();
        let local = self.local(package.as_ref())?;
        let local = LocalRuntime { version: local.version, outdated: Some(local.outdated) };
        Some(self.reader.inspect(&self.root, &local, package.as_ref().map(|package| &package.manifest), true))
    }

    /// Writes a setting. It takes part in the next start or reload of the game.
    fn write<T>(&self, write: impl FnOnce() -> Result<()>, read: impl FnOnce() -> T) -> Result<T> {
        self.require_installed()?;
        let writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        write()?;
        let settings = read();
        drop(writing);
        self.host.changed();
        Ok(settings)
    }

    pub fn set_profile(&self, change: ProfileChange) -> Result<ProfileSettings> {
        self.write(
            || native_settings::set_profile(&self.root, change),
            || ProfileSettings {
                uid: native_settings::uid_settings(&self.root),
                names: native_settings::name_settings(&self.root),
            },
        )
    }

    pub fn set_options(&self, changes: &[(OptionField, String)]) -> Result<NativeOptions> {
        let version = self.version();
        self.write(
            || native_settings::set_native_options(&self.root, changes, version.as_deref()),
            || native_settings::native_options(&self.root, version.as_deref()),
        )
    }

    pub fn set_camera(&self, changes: &[(CameraField, CameraValue)]) -> Result<CameraSettings> {
        let version = self.version();
        self.write(
            || native_camera::set_camera(&self.root, changes, version.as_deref()),
            || native_camera::camera_settings(&self.root, version.as_deref()),
        )
    }

    pub fn diagnostics(&self) -> Result<Diagnostics> {
        self.require_installed()?;
        Ok(efmr_diagnostics::read(&self.root, self.version().as_deref()))
    }

    pub fn set_diagnostic(&self, change: DiagnosticChange) -> Result<DiagnosticUpdate> {
        let version = self.version();
        let settings = self.write(
            || efmr_diagnostics::write(&self.root, change),
            || efmr_diagnostics::read(&self.root, version.as_deref()),
        )?;
        Ok(efmr_diagnostics::apply(settings, change))
    }

    /// Every key of EFMR; the running game adds what it loaded.
    pub fn hotkeys(&self) -> Result<EfmrHotkeys> {
        self.require_installed()?;
        Ok(efmr_keys::hotkeys(&self.root, self.version().as_deref(), &efmr_control::control(&self.root)))
    }

    pub fn loaded_scripts(&self, generation: u32) -> Result<LoadedScripts> {
        loaded_scripts(&efmr_control::control(&self.root), generation)
    }

    pub fn check_updates(&self, force: bool) -> EfmrStatus {
        self.package.check(force);
        self.status()
    }

    /// Takes the release the fork published last. Installed files are replaced with it, so the game has
    /// to be closed before anything is downloaded.
    pub fn update(&self) -> Result<EfmrUpdate> {
        let applied = self.locked(|| {
            let package = self.package.active().ok();
            let local = self.local(package.as_ref());
            let current = package.and_then(|package| package.manifest.version);
            let available = self.package.state(current.as_deref()).update_available;
            if !available && !local.as_ref().is_some_and(|local| local.outdated) {
                return Err(failure("alreadyCurrent"));
            }
            if local.is_some() {
                self.host.assert_stopped()?;
            }
            if available {
                self.package.update(current.as_deref())?;
            }
            if local.is_some() {
                self.install_files()?;
            }
            Ok(local.is_some())
        })?;
        let status = self.status();
        let updated = status.package.as_ref().and_then(|package| package.version.clone());
        Ok(EfmrUpdate { status, updated, applied })
    }

    /// Starts the game through EFMRLoader and waits until it reports the runtime loaded.
    pub fn launch(&self, launch: &EfmrLaunch) -> Result<EfmrLaunched> {
        ensure!(launch.game_path.is_file(), failure("gameRequired"));
        let loader = self.at(LOADER);
        let request = uuid::Uuid::new_v4().to_string();
        let refused = !launch.libraries.is_empty() && !program(&loader).is_some_and(|loader| loader.takes_companions);
        let _ = fs::remove_file(self.at(STATUS));
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut arguments =
            vec!["--game".into(), text(&launch.game_path), "--dll".into(), text(&self.at(RUNTIME)), "--request".into(), request.clone()];
        if let Some(parent) = &launch.launch_parent {
            arguments.extend(["--launch".into(), text(parent)]);
        }
        for library in launch.libraries.iter().filter(|_| !refused) {
            arguments.extend([COMPANION_ARGUMENT.into(), text(library)]);
        }
        for word in game_arguments(&launch.arguments) {
            arguments.extend(["--arg".into(), word.clone()]);
        }
        self.host.start_loader(&loader, &self.root, &arguments).map_err(|error| {
            warn!("EFMRLoader: {error:#}");
            loader_failure(error.root_cause())
        })?;
        let deadline = Instant::now() + self.launch_timeout;
        while Instant::now() < deadline {
            // Not there yet, half written, or from an earlier start.
            if let Some(status) = LoaderStatus::read(&self.root).filter(|status| status.request == request) {
                let error = status.error();
                match status.state.as_str() {
                    "loaded" => {
                        let skipped = error.or_else(|| refused.then(|| "EFMRLoader".into()));
                        return Ok(EfmrLaunched { pid: status.pid, skipped });
                    }
                    "error" if error.as_deref() == Some(ELEVATION_REQUIRED) => return Err(failure("loaderElevation")),
                    "error" => return Err(loader_failure(error.unwrap_or_default())),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(loader_failure("timeout"))
    }
}

fn loaded_scripts(control: &super::control_pipe::Control, generation: u32) -> Result<LoadedScripts> {
    efmr_control::loaded_scripts(control, generation).map_err(|error| {
        match error.remote() {
            Some("unknown_command" | "unsupported") => anyhow::anyhow!(t!("settings.efmrKeys.scripts.unsupported")),
            Some("stale") => anyhow::anyhow!(t!("settings.efmrKeys.scripts.stale")),
            _ => error.into(),
        }
    })
}

#[cfg(test)]
pub(super) mod tests;
