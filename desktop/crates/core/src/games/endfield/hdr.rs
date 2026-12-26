//! Endfield's HDR: Windows Auto HDR, RenoDX on EFMI's DX11 runtime, or the HDR10 output of EFMR. They
//! exclude each other.

use std::{
    fs,
    sync::{LazyLock, Mutex, TryLockError},
};

use super::{
    hdr_windows::{self, Preferences, with_auto_hdr},
    native_hdr::{VulkanHdr, VulkanHdrChange, restore_vulkan_hdr, set_vulkan_hdr, vulkan_hdr_settings},
    vulkan::{Check, ForkBuild, announce, assert_endfield_stopped, endfield_path},
};
use crate::{
    games::definitions::ENDFIELD,
    install::{
        component_packages::{Component, component_package},
        component_updates::{ComponentPackage, PackageUpdates},
        mi_forks::{Manifest, Replacement, RuntimeBackend, file_sha256, pe_version, replace_files, runtime_backend},
        xxmi::{self, ComponentSource},
    },
    json_store,
    prelude::*,
    support::js,
};

const DLL: &str = "dxgi.dll";
const ADDON: &str = "renodx-endfield.addon64";
const SOURCE: &str = "https://github.com/Mira-Tools/renodx";
/// ReShade's settings for a first installation. From then on the file is the user's.
const RESHADE_INI: &str = "[ADDON]\nAddonPath=.\n\n[GENERAL]\nEffectSearchPaths=.\\shaders\nTextureSearchPaths=.\\textures\nPresetPath=.\\Preset.ini\n\n[SCREENSHOT]\nSavePath=.\\Screenshots\n\n[OVERLAY]\nTutorialProgress=4\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HdrMode {
    #[default]
    Off,
    /// Windows Auto HDR.
    Auto,
    /// RenoDX with EFMI on DX11.
    Native,
    /// The HDR10 output of EFMR.
    Vulkan,
}

/// EFMR's HDR10 output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanHdrState {
    /// EFMR is installed.
    pub ready: bool,
    /// EFMR's version.
    pub version: Option<String>,
    /// Nothing without EFMR.
    pub settings: Option<VulkanHdr>,
    pub can_use: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrStatus {
    pub mode: HdrMode,
    /// RenoDX is chosen.
    pub native: bool,
    /// Windows applies Auto HDR to the game, by its own setting or the global one.
    pub auto: bool,
    /// EFMR's output is on.
    pub vulkan: bool,
    /// Auto HDR is on beside another output.
    pub conflict: bool,
    /// The RenoDX build in the data folder, while its files are intact.
    pub local: Option<ForkBuild>,
    /// The RenoDX build that can be installed.
    pub available: Option<ForkBuild>,
    /// Of EFMI's runtime, nothing without one.
    pub backend: Option<RuntimeBackend>,
    pub vulkan_hdr: VulkanHdrState,
    pub fork_updates: PackageUpdates,
    pub can_use_native: bool,
    /// What RenoDX needs.
    pub checks: Vec<Check>,
    /// Where RenoDX is installed.
    pub root: PathBuf,
    pub game_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HdrForkUpdate {
    pub status: HdrStatus,
    /// The version downloaded.
    pub updated: String,
    /// The installed files were replaced with it.
    pub applied: bool,
}

/// What starts the game and loads the Mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launcher {
    Efmi,
    Efmr,
    /// The game alone, or beside loaders that are neither.
    Other,
}

/// `state.json` beside RenoDX.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    protocol: u32,
    mode: HdrMode,
    #[serde(default)]
    game_path: PathBuf,
    #[serde(flatten)]
    launcher: LauncherRecord,
}

/// What versions that had the XXMI Launcher load RenoDX wrote into its settings. It stays until
/// [`leave_launcher`] could put them back.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LauncherRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    launcher_config: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    applied: Option<Map<String, Value>>,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.endfieldHdr.{key}")))
}

/// What the service asks of the rest of the manager.
trait Environment: Send + Sync {
    /// EFMI's folder once it is installed.
    fn importer(&self) -> Option<PathBuf>;
    fn game(&self) -> Option<PathBuf>;
    fn package(&self) -> &dyn ComponentPackage;
    fn preferences(&self, game: &Path) -> Result<Preferences>;
    fn set_preference(&self, game: &Path, preference: Option<&str>) -> Result<()>;
    fn assert_stopped(&self) -> Result<()>;
    /// The files or the mode changed.
    fn changed(&self) {}
}

struct Manager;

impl Environment for Manager {
    fn importer(&self) -> Option<PathBuf> {
        xxmi::installation(ENDFIELD)
    }
    fn game(&self) -> Option<PathBuf> {
        endfield_path()
    }
    fn package(&self) -> &dyn ComponentPackage {
        component_package(Component::EndfieldHdr)
    }
    fn preferences(&self, game: &Path) -> Result<Preferences> {
        hdr_windows::read(game)
    }
    fn set_preference(&self, game: &Path, preference: Option<&str>) -> Result<()> {
        hdr_windows::write(game, preference)
    }
    fn assert_stopped(&self) -> Result<()> {
        assert_endfield_stopped()
    }
    fn changed(&self) {
        announce(ComponentSource::Hdr);
    }
}

struct Service {
    /// Where RenoDX is installed.
    root: PathBuf,
    /// EFMR's folder, which holds its HDR settings.
    efmr: PathBuf,
    environment: Box<dyn Environment>,
    busy: Mutex<()>,
}

/// What is on disk. The DLLs decide, as they are what the next launch loads.
struct Context {
    game: Option<PathBuf>,
    /// The backend of EFMI's runtime, nothing without one.
    backend: Option<RuntimeBackend>,
    efmr_version: Option<String>,
    state: Option<State>,
}

impl Context {
    fn renodx(&self) -> bool {
        self.state.as_ref().is_some_and(|state| state.mode == HdrMode::Native)
    }
    fn is_vulkan(&self) -> bool {
        self.backend.is_some_and(|backend| backend != RuntimeBackend::Dx11)
    }
    fn version(&self) -> Option<&str> {
        self.efmr_version.as_deref()
    }
}

impl Service {
    fn state_file(&self) -> PathBuf {
        self.root.join("state.json")
    }

    fn state(&self) -> Result<Option<State>> {
        if !self.state_file().exists() {
            return Ok(None);
        }
        let state: Option<State> = json_store::read(&self.state_file()).ok();
        state.filter(|state| state.protocol == 1).map(Some).ok_or_else(|| failure("invalidState"))
    }

    fn save_state(&self, mode: HdrMode, game_path: &Path, launcher: LauncherRecord) -> Result<()> {
        let state = State { protocol: 1, mode, game_path: game_path.to_owned(), launcher };
        let text = js::stringify_pretty(&state) + "\n";
        replace_files(&self.root, &[Replacement::write("state.json", text.into_bytes())])
    }

    fn context(&self) -> Result<Context> {
        let runtime = self.environment.importer().and_then(|root| fs::read(root.join("d3d11.dll")).ok());
        let efmr = self.efmr.join("EFMRLoader.exe").exists().then(|| fs::read(self.efmr.join("efmr.dll")).ok()).flatten();
        Ok(Context {
            game: self.environment.game(),
            backend: runtime.as_deref().map(runtime_backend),
            efmr_version: efmr.as_deref().and_then(pe_version),
            state: self.state()?,
        })
    }

    /// The build in the data folder, nothing when one of its files is missing or changed.
    fn installed(&self) -> Option<ForkBuild> {
        let manifest: Manifest = json_store::read(&self.root.join("component.json")).ok()?;
        let intact = |name: &&str| {
            let digest = manifest.files.get(*name);
            digest.is_some() && file_sha256(&self.root.join(name)).as_ref() == digest
        };
        let known = crate::install::mi_forks::matches_source(&manifest.source, SOURCE) && manifest.source_commit.len() == 40;
        (known && [DLL, ADDON].iter().all(intact))
            .then(|| ForkBuild { version: manifest.version.clone(), build: manifest.build() })
    }

    fn vulkan_settings(&self, context: &Context) -> Option<VulkanHdr> {
        context.version().map(|version| vulkan_hdr_settings(&self.efmr, Some(version)))
    }

    fn status(&self) -> Result<HdrStatus> {
        let context = self.context()?;
        let auto = match &context.game {
            Some(game) => self.environment.preferences(game)?.auto_hdr(),
            None => false,
        };
        let native = context.renodx();
        // Without a package Windows Auto HDR and EFMR's output can still be used.
        let available = self.environment.package().active().ok().map(|bundle| ForkBuild {
            version: bundle.manifest.version.clone(),
            build: bundle.manifest.build(),
        });
        let local = self.installed();
        let settings = self.vulkan_settings(&context);
        let is_usable = |settings: &VulkanHdr| !settings.read_only;
        let vulkan = settings.as_ref().is_some_and(|settings| is_usable(settings) && settings.enabled);
        let game_ready = context.game.as_ref().is_some_and(|game| game.is_file());
        let loader_ready = context.backend.is_some();
        let check = |id: &str, title: String, ok: bool, message: String| Check { id: id.to_owned(), title, ok, message };
        let text = |key: &str| t!(format!("backend.endfieldHdr.{key}"));
        let game_message = context.game.as_ref().map(|game| game.display().to_string());
        Ok(HdrStatus {
            mode: if native {
                HdrMode::Native
            } else if vulkan {
                HdrMode::Vulkan
            } else if auto {
                HdrMode::Auto
            } else {
                HdrMode::Off
            },
            native,
            auto,
            vulkan,
            conflict: (native || vulkan) && auto,
            can_use_native: game_ready
                && loader_ready
                && !context.is_vulkan()
                && (local.is_some() || available.is_some()),
            vulkan_hdr: VulkanHdrState {
                ready: context.efmr_version.is_some(),
                version: context.efmr_version.clone(),
                can_use: context.game.is_some() && settings.as_ref().is_some_and(is_usable),
                settings,
            },
            fork_updates: self
                .environment
                .package()
                .state(available.as_ref().and_then(|build| build.version.as_deref())),
            local,
            available,
            backend: context.backend,
            checks: vec![
                check("game", text("game"), game_ready, game_message.unwrap_or_else(|| text("gameRequired"))),
                check("loader", "EFMI".into(), loader_ready, text(if loader_ready { "loaderReady" } else { "loaderRequired" })),
                check(
                    "renderer",
                    "DirectX 11".into(),
                    loader_ready && !context.is_vulkan(),
                    text(if context.is_vulkan() { "dx11Required" } else { "dx11Hint" }),
                ),
            ],
            root: self.root.clone(),
            game_path: context.game,
        })
    }

    fn install_files(&self) -> Result<()> {
        let bundle = self.environment.package().active()?;
        let mut plans = Vec::new();
        for name in [DLL, ADDON] {
            plans.push(Replacement::write(name, bundle.read(name).ok_or_else(|| failure("bundleMissing"))?));
        }
        for (name, file) in bundle.files.iter().filter(|(name, _)| name.starts_with("licenses/")) {
            plans.push(Replacement::write(name, fs::read(file)?));
        }
        let manifest = js::stringify_pretty(&bundle.manifest) + "\n";
        plans.push(Replacement::write("component.json", manifest.into_bytes()));
        if !self.root.join("ReShade.ini").exists() {
            plans.push(Replacement::write("ReShade.ini", RESHADE_INI.as_bytes().to_vec()));
        }
        replace_files(&self.root, &plans)
    }

    /// One change at a time. A second one is refused instead of waiting.
    fn locked<R>(&self, work: impl FnOnce() -> Result<R>) -> Result<R> {
        let _busy = match self.busy.try_lock() {
            Err(TryLockError::WouldBlock) => return Err(failure("busy")),
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Ok(guard) => guard,
        };
        work()
    }

    /// Like [`locked`](Self::locked), and tells the pages when it is over, whatever came of it.
    fn change<R>(&self, work: impl FnOnce() -> Result<R>) -> Result<R> {
        let result = self.locked(work);
        self.environment.changed();
        result
    }

    fn install(&self) -> Result<HdrStatus> {
        self.change(|| {
            self.environment.assert_stopped()?;
            self.install_files()?;
            self.status()
        })
    }

    /// Installed files are replaced with the released ones, so the game has to be closed before anything
    /// is downloaded.
    fn update_fork(&self) -> Result<HdrForkUpdate> {
        self.change(|| {
            let applied = self.installed().is_some();
            if applied {
                self.environment.assert_stopped()?;
            }
            let package = self.environment.package();
            // With nothing shipped any release is newer.
            let current = package.active().ok().and_then(|bundle| bundle.manifest.version);
            let updated = package.update(current.as_deref())?.version;
            if applied {
                self.install_files()?;
            }
            Ok(HdrForkUpdate { status: self.status()?, updated, applied })
        })
    }

    fn set_mode(&self, mode: HdrMode) -> Result<HdrStatus> {
        self.change(|| {
            let context = self.context()?;
            let game = context.game.clone().filter(|game| mode != HdrMode::Native || game.is_file());
            let game = game.ok_or_else(|| failure("gameRequired"))?;
            self.environment.assert_stopped()?;
            if mode == HdrMode::Vulkan && context.efmr_version.is_none() {
                return Err(failure("vulkanRequired"));
            }
            if mode == HdrMode::Native {
                self.prepare_renodx(&context, &game)?;
            }
            let before = self.environment.preferences(&game)?;
            self.apply_mode(mode, &context, &game, &before)?;
            self.status()
        })
    }

    fn prepare_renodx(&self, context: &Context, game: &Path) -> Result<()> {
        if context.backend.is_none() {
            return Err(failure("loaderRequired"));
        }
        if context.is_vulkan() {
            return Err(failure("dx11Required"));
        }
        let folder = game.parent().unwrap_or(Path::new(""));
        let others = ["dxgi.dll", "d3d12.dll", "ReShade64.dll", "ReShade.ini", ADDON];
        if others.iter().any(|name| folder.join(name).exists()) {
            return Err(failure("reshadeConflict"));
        }
        if self.installed().is_none() { self.install_files() } else { Ok(()) }
    }

    /// Writes the mode everywhere, or puts back what was written when one place refuses.
    fn apply_mode(&self, mode: HdrMode, context: &Context, game: &Path, before: &Preferences) -> Result<()> {
        // The preference of the game controls only Endfield, also when the global switch is off.
        let preference = with_auto_hdr(before.app.as_deref(), mode == HdrMode::Auto);
        self.environment.set_preference(game, Some(&preference))?;
        let mut vulkan_before = None;
        let result = (|| {
            // The modes exclude each other, so any other choice switches EFMR's output off.
            let settings = self.vulkan_settings(context).filter(|settings| !settings.read_only);
            let is_on = settings.is_some_and(|settings| settings.enabled);
            let wanted = mode == HdrMode::Vulkan;
            if wanted || is_on {
                let change = VulkanHdrChange { enabled: Some(wanted), ..Default::default() };
                vulkan_before = set_vulkan_hdr(&self.efmr, &change, context.version())?;
            }
            let launcher = context.state.as_ref().map(|state| state.launcher.clone()).unwrap_or_default();
            self.save_state(mode, game, launcher)
        })();
        let Err(error) = result else { return Ok(()) };
        let restored = [
            vulkan_before.map_or(Ok(()), |previous| restore_vulkan_hdr(&self.efmr, &previous)),
            self.environment.set_preference(game, before.app.as_deref()),
        ];
        for failed in restored.iter().filter_map(|result| result.as_ref().err()) {
            warn!("[HDR] a setting could not be put back: {failed:#}");
        }
        Err(if restored.iter().all(Result::is_ok) { error } else { failure("rollbackFailed") })
    }

    fn set_vulkan(&self, change: &VulkanHdrChange) -> Result<VulkanHdr> {
        self.locked(|| {
            let version = self.context()?.efmr_version.ok_or_else(|| failure("vulkanRequired"))?;
            if change.enabled.is_some() {
                return Err(failure("invalidValue"));
            }
            set_vulkan_hdr(&self.efmr, change, Some(&version))?;
            Ok(vulkan_hdr_settings(&self.efmr, Some(&version)))
        })
    }

    fn prepare_launch(&self, launcher: Launcher) -> Result<()> {
        let context = self.context()?;
        if !context.renodx() || launcher == Launcher::Efmr {
            return Ok(());
        }
        if launcher != Launcher::Efmi {
            return Err(failure("useEfmi"));
        }
        if self.installed().is_none() {
            return Err(failure("repairRequired"));
        }
        if context.is_vulkan() {
            return Err(failure("dx11Required"));
        }
        let auto = context.game.as_ref().map(|game| self.environment.preferences(game)).transpose()?;
        if auto.is_some_and(|preferences| preferences.auto_hdr()) { Err(failure("hdrConflict")) } else { Ok(()) }
    }

    fn skipped(&self, launcher: Launcher) -> Result<Option<String>> {
        let context = self.context()?;
        let enabled = |settings: VulkanHdr| !settings.read_only && settings.enabled;
        Ok(if launcher != Launcher::Efmi && context.renodx() {
            Some(t!("backend.endfieldHdr.skippedRenodx"))
        } else if launcher != Launcher::Efmr && self.vulkan_settings(&context).is_some_and(enabled) {
            Some(t!("backend.endfieldHdr.skippedVulkan"))
        } else {
            None
        })
    }

    fn leave_launcher(&self) -> Result<()> {
        let Some(state) = self.state()? else { return Ok(()) };
        let LauncherRecord { launcher_config, previous, applied } = &state.launcher;
        let (Some(previous), Some(applied)) = (previous, applied) else { return Ok(()) };
        if let Some(file) = launcher_config.as_ref().filter(|file| file.exists()) {
            let mut config: Value = json_store::read(file)?;
            if let Some(importer) = config.pointer_mut("/Importers/EFMI/Importer").and_then(Value::as_object_mut) {
                let root = file.parent().unwrap_or(Path::new(""));
                restore_launcher_list(importer, previous, applied, root);
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                replace_files(root, &[Replacement::write(name, launcher_json(&config)?)])?;
            }
        }
        self.save_state(state.mode, &state.game_path, LauncherRecord::default())
    }
}

/// The Launcher indents its file by four spaces.
fn launcher_json(config: &Value) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    config.serialize(&mut serde_json::Serializer::with_formatter(&mut bytes, formatter))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Puts the Launcher's own fields back. A library list changed since then only loses the manager's entries,
/// and goes through the Launcher's own confirmation again.
fn restore_launcher_list(importer: &mut Map<String, Value>, previous: &Map<String, Value>, applied: &Map<String, Value>, root: &Path) {
    const LIST: &str = "extra_libraries";
    const ENABLED: &str = "extra_libraries_enabled";
    const SIGNATURE: &str = "extra_libraries_signature";
    const METHOD: &str = "xxmi_dll_inject_mode";
    fn lines(value: Option<&Value>) -> Vec<&str> {
        value.and_then(Value::as_str).unwrap_or_default().lines().map(str::trim).filter(|line| !line.is_empty()).collect()
    }
    // The Launcher may spell the same paths another way.
    let files = |value| lines(value).into_iter().map(|file| paths::comparable(root.join(file))).collect::<Vec<_>>();
    let mut restore = Vec::new();
    if files(importer.get(LIST)) == files(applied.get(LIST)) {
        restore.extend([LIST, ENABLED, SIGNATURE]);
    } else {
        // RenoDX and the runtime it was loaded with come first in the manager's list.
        let own: Vec<_> = lines(applied.get(LIST)).into_iter().take(2).map(|file| root.join(file)).collect();
        let is_own = |line: &str| own.iter().any(|file| paths::same(root.join(line), file));
        let kept: Vec<_> = lines(importer.get(LIST)).into_iter().filter(|line| !is_own(line)).collect();
        let kept = kept.join("\n");
        importer.shift_remove(SIGNATURE);
        if kept.is_empty() {
            importer.insert(ENABLED.into(), false.into());
        }
        importer.insert(LIST.into(), kept.into());
    }
    if importer.get(METHOD) == applied.get(METHOD) {
        restore.push(METHOD);
    }
    for key in restore {
        match previous.get(key) {
            Some(value) => importer.insert(key.to_owned(), value.clone()),
            None => importer.shift_remove(key),
        };
    }
}

fn service() -> &'static Service {
    static SERVICE: LazyLock<Service> = LazyLock::new(|| Service {
        root: paths::data_root().join("RenoDX").join("Endfield"),
        efmr: paths::data_root().join("EFMR"),
        environment: Box::new(Manager),
        busy: Mutex::new(()),
    });
    &SERVICE
}

pub fn status() -> Result<HdrStatus> {
    service().status()
}

/// Takes effect when the game starts next. Fails while it runs.
pub fn set_mode(mode: HdrMode) -> Result<HdrStatus> {
    service().set_mode(mode)
}

/// Tunes EFMR's output. The game reads it on F10, so it may be running. `enabled` is not taken here,
/// see [`set_mode`]. Returns the settings as they are now, and announces nothing.
pub fn set_vulkan(change: &VulkanHdrChange) -> Result<VulkanHdr> {
    service().set_vulkan(change)
}

/// Puts the RenoDX files in place, or repairs them. The user's own tuning stays.
pub fn install() -> Result<HdrStatus> {
    service().install()
}

/// Asks the fork for a newer build. A failure is part of the status.
pub fn check_updates(force: bool) -> Result<HdrStatus> {
    service().environment.package().check(force);
    status()
}

/// Takes the build the fork released last.
pub fn update_fork() -> Result<HdrForkUpdate> {
    service().update_fork()
}

/// Called before a launch: fails when RenoDX is chosen and this launch could not run it.
pub fn prepare_launch(launcher: Launcher) -> Result<()> {
    service().prepare_launch(launcher)
}

/// What a launch with EFMI loads ahead of the runtime: ReShade has to be there before the game makes
/// its device.
pub fn libraries() -> Vec<PathBuf> {
    let service = service();
    match service.state() {
        Ok(Some(state)) if state.mode == HdrMode::Native => vec![service.root.join(DLL)],
        _ => Vec::new(),
    }
}

/// What to say about the chosen HDR output when a launch goes without it: RenoDX loads only with EFMI,
/// EFMR's own HDR only when EFMR starts the game.
pub fn skipped(launcher: Launcher) -> Option<String> {
    service().skipped(launcher).unwrap_or_else(|error| {
        warn!("[HDR] {error:#}");
        None
    })
}

/// Called once at start. Earlier versions had the XXMI Launcher load RenoDX; its list goes back to what it
/// was before, so that it does not go on loading files of the manager.
pub fn leave_launcher() -> Result<()> {
    service().leave_launcher()
}

#[cfg(test)]
mod tests;
