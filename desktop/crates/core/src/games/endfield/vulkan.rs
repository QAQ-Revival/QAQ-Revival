//! EFMI's renderer: DX11, or Vulkan over a D3D12 bridge. What is in use is read from the DLL on disk.

use std::{
    collections::BTreeMap,
    fs,
    sync::{LazyLock, Mutex, TryLockError},
};

use super::{
    present_method::{self, PresentMethod, Vendor},
    vulkan_packages::{Files, OfficialUpdates, Packages, ReleaseFiles},
};
use crate::{
    games::{definitions::ENDFIELD, running_programs::running_programs, settings},
    install::{
        component_packages::{Component, component_package},
        component_updates::{ComponentPackage, PackageUpdates},
        mi_forks::{Bundle, FORK_MARK, Replacement, RuntimeBackend, contains_wide, file_sha256, replace_files, runtime_backend, sha256},
        xxmi::{self, COMPONENTS_CHANGED, ComponentSource, ComponentsChanged, ImporterPart, Variant},
    },
    prelude::*,
};

const RUNTIME: &str = "d3d11.dll";
const ENDFIELD_PROGRAM: &str = "Endfield.exe";

/// Whose build the runtime on disk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeChannel {
    Official,
    /// QAQ-Revival's repaired build.
    Fork,
    /// An older build of the fork.
    Outdated,
    /// The runtime this folder held before it became EFMR.
    Native,
    Other,
}

/// One line of a list of requirements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// `game`, `mi`, `present`, `loader` or `renderer`.
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkBuild {
    pub version: Option<String>,
    /// The short source commit.
    pub build: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanStatus {
    pub backend: RuntimeBackend,
    /// Whether the backend is not DX11.
    pub enabled: bool,
    /// Nothing while DX11 is in use.
    pub channel: Option<RuntimeChannel>,
    /// Every check passed.
    pub ready: bool,
    pub checks: Vec<Check>,
    /// The DLL on disk is in no version the manager holds, so replacing it cannot be undone.
    pub confirm_replace: bool,
    pub official_version: String,
    /// The repaired build at hand, if any.
    pub fork: Option<ForkBuild>,
    pub updates: OfficialUpdates,
    pub fork_updates: PackageUpdates,
    pub mi_root: Option<PathBuf>,
    pub game_path: Option<PathBuf>,
}

/// The result of a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendChange {
    pub backend: RuntimeBackend,
    pub channel: Option<RuntimeChannel>,
    /// False when nothing had to change.
    pub restart_required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanForkUpdate {
    pub status: VulkanStatus,
    /// The version downloaded.
    pub updated: String,
    /// The build in use was replaced with it.
    pub applied: bool,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.efmiVulkan.{key}")))
}

/// Endfield's program, as the user set it.
pub(super) fn endfield_path() -> Option<PathBuf> {
    settings::game_paths(ENDFIELD).game
}

/// Tells the pages that a component of Endfield changed.
pub(super) fn announce(source: ComponentSource) {
    COMPONENTS_CHANGED.emit(ComponentsChanged { game_id: ENDFIELD.to_owned(), source: Some(source) });
    settings::notify_games_changed();
}

/// What the service asks of the rest of the manager.
trait Environment: Send + Sync {
    /// EFMI's folder once it is installed.
    fn importer(&self) -> Option<PathBuf>;
    fn game(&self) -> Option<PathBuf>;
    fn package(&self) -> &dyn ComponentPackage;
    fn present(&self) -> PresentMethod;
    /// Whether the DX11 runtime in EFMI's folder is in no version the manager holds.
    fn is_unknown_runtime(&self) -> bool;
    fn dx11_runtime(&self, variant: Variant) -> Result<(Variant, Vec<u8>)>;
    fn assert_stopped(&self) -> Result<()>;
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
        component_package(Component::XxmiRuntimeVulkan)
    }
    fn present(&self) -> PresentMethod {
        present_method::read()
    }
    fn is_unknown_runtime(&self) -> bool {
        let components = xxmi::status(ENDFIELD).map(|status| status.components).unwrap_or_default();
        components.iter().any(|component| component.id == ImporterPart::Runtime && component.confirm_replace)
    }
    fn dx11_runtime(&self, variant: Variant) -> Result<(Variant, Vec<u8>)> {
        xxmi::dx11_runtime(ENDFIELD, variant)
    }
    fn assert_stopped(&self) -> Result<()> {
        assert_endfield_stopped()
    }
    fn changed(&self) {
        announce(ComponentSource::Vulkan);
    }
}

struct Service {
    packages: Packages,
    environment: Box<dyn Environment>,
    busy: Mutex<()>,
}

/// The runtime in EFMI's folder. The channel of a running game is whatever it loaded from there.
struct Local {
    backend: RuntimeBackend,
    channel: Option<RuntimeChannel>,
}

impl Service {
    /// The repaired build at hand, nothing when it is damaged or missing.
    fn fork(&self) -> Option<Bundle> {
        let bundle = self.environment.package().active().ok()?;
        let is_vulkan = bundle.manifest.other.get("backend").and_then(Value::as_str) == Some("vulkan");
        (is_vulkan && bundle.files.contains_key(RUNTIME)).then_some(bundle)
    }

    fn local(&self, root: &Path, fork: Option<&Bundle>) -> Result<Local> {
        let file = root.join(RUNTIME);
        if !file.is_file() {
            return Ok(Local { backend: RuntimeBackend::Dx11, channel: None });
        }
        let bytes = fs::read(&file)?;
        let digest = sha256(&bytes);
        let is_official = |release: ReleaseFiles| release.files.get(RUNTIME) == Some(&digest);
        let backend = runtime_backend(&bytes);
        let channel = match backend {
            RuntimeBackend::Dx11 => None,
            // The start-up migration moves it to EFMR; until then it is shown as it is, and a switch to DX11
            // replaces it.
            RuntimeBackend::VulkanNative => Some(RuntimeChannel::Native),
            RuntimeBackend::Vulkan => Some(if fork.is_some_and(|fork| fork.manifest.files.get(RUNTIME) == Some(&digest)) {
                RuntimeChannel::Fork
            } else if is_official(self.packages.selected()) || self.packages.pending().is_some_and(is_official) {
                RuntimeChannel::Official
            } else if contains_wide(&bytes, FORK_MARK) {
                RuntimeChannel::Outdated
            } else {
                RuntimeChannel::Other
            }),
        };
        Ok(Local { backend, channel })
    }

    fn status(&self) -> Result<VulkanStatus> {
        let (root, game) = (self.environment.importer(), self.environment.game());
        let fork = self.fork();
        let local = match &root {
            Some(root) => self.local(root, fork.as_ref())?,
            None => Local { backend: RuntimeBackend::Dx11, channel: None },
        };
        let enabled = local.backend != RuntimeBackend::Dx11;
        let text = |key: &str| t!(format!("backend.efmiVulkan.{key}"));
        let found = |path: &Option<PathBuf>, missing: &str| {
            path.as_ref().map_or_else(|| text(missing), |path| path.display().to_string())
        };
        let check = |id: &str, title: &str, ok: bool, message: String| Check { id: id.into(), title: text(title), ok, message };
        let PresentMethod { vendor, value, .. } = self.environment.present();
        let present = match (vendor, value) {
            (Vendor::Unknown, _) => "presentUnknown",
            (Vendor::Other, _) => "presentOtherVendor",
            (Vendor::Nvidia, Some(0)) => "presentNative",
            (Vendor::Nvidia, Some(1)) => "presentLayered",
            (Vendor::Nvidia, _) => "presentAuto",
        };
        let checks = vec![
            check("game", "gameTitle", game.as_ref().is_some_and(|game| game.is_file()), found(&game, "gameRequired")),
            check("mi", "miTitle", root.is_some(), found(&root, "miRequired")),
            check("present", "presentTitle", vendor == Vendor::Nvidia && value != Some(0), text(present)),
        ];
        let version = fork.as_ref().and_then(|fork| fork.manifest.version.clone());
        Ok(VulkanStatus {
            backend: local.backend,
            enabled,
            channel: local.channel,
            ready: checks.iter().all(|check| check.ok),
            checks,
            confirm_replace: root.is_some() && !enabled && self.environment.is_unknown_runtime(),
            official_version: self.packages.selected().version,
            fork_updates: self.environment.package().state(version.as_deref()),
            fork: fork.map(|fork| ForkBuild { version, build: fork.manifest.build() }),
            updates: self.packages.state(),
            mi_root: root,
            game_path: game,
        })
    }

    /// One change at a time. A second one is refused instead of waiting.
    fn change<R>(&self, work: impl FnOnce() -> Result<R>) -> Result<R> {
        let busy = match self.busy.try_lock() {
            Err(TryLockError::WouldBlock) => return Err(failure("operationInProgress")),
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Ok(guard) => guard,
        };
        let result = work()?;
        drop(busy);
        self.environment.changed();
        Ok(result)
    }

    fn fork_files(&self) -> Result<Files> {
        let fork = self.fork().ok_or_else(|| failure("forkMissing"))?;
        let libraries = fork.files.iter().filter(|(name, _)| is_library(name));
        libraries.map(|(name, file)| Ok((name.clone(), fs::read(file)?))).collect()
    }

    /// The libraries beside a runtime that some known release brought along, by their digests. Only copies
    /// the manager recognises are removed again.
    fn known_libraries(&self) -> BTreeMap<String, Vec<String>> {
        let fork = self.fork().map(|fork| fork.manifest.files);
        let releases = [Some(self.packages.selected().files), self.packages.pending().map(|release| release.files), fork];
        let mut known: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, digest) in releases.into_iter().flatten().flatten() {
            if name != RUNTIME && is_library(&name) {
                known.entry(name).or_default().push(digest);
            }
        }
        known
    }

    /// Writes the DX11 runtime and takes the libraries of the Vulkan one away.
    fn remove_bridge(&self, root: &Path, runtime: Vec<u8>) -> Result<()> {
        let mut plans = vec![Replacement::write(RUNTIME, runtime)];
        for (name, digests) in self.known_libraries() {
            let file = root.join(&name);
            if file.is_file() && file_sha256(&file).is_some_and(|digest| digests.contains(&digest)) {
                plans.push(Replacement::remove(name));
            }
        }
        self.environment.assert_stopped()?;
        replace_files(root, &plans)
    }

    fn set_backend(&self, backend: RuntimeBackend, confirmed: bool) -> Result<BackendChange> {
        if backend == RuntimeBackend::VulkanNative {
            return Err(failure("invalidValue"));
        }
        self.change(|| {
            let state = self.status()?;
            if state.backend == backend {
                return Ok(BackendChange { backend, channel: state.channel, restart_required: false });
            }
            if backend == RuntimeBackend::Dx11 {
                let root = require(&state, &["mi"])?;
                let repaired = matches!(state.channel, Some(RuntimeChannel::Fork | RuntimeChannel::Native));
                let variant = if repaired { Variant::Fork } else { Variant::Official };
                let (variant, runtime) = self.environment.dx11_runtime(variant)?;
                self.remove_bridge(root, runtime)?;
                let channel = match variant {
                    Variant::Fork => RuntimeChannel::Fork,
                    Variant::Official => RuntimeChannel::Official,
                };
                return Ok(BackendChange { backend, channel: Some(channel), restart_required: true });
            }
            let root = require(&state, &["game", "mi"])?;
            if state.confirm_replace && !confirmed {
                return Err(failure("confirmRequired"));
            }
            let channel = if state.fork.is_some() { RuntimeChannel::Fork } else { RuntimeChannel::Official };
            self.apply(root, &self.files(channel)?)?;
            Ok(BackendChange { backend, channel: Some(channel), restart_required: true })
        })
    }

    fn files(&self, channel: RuntimeChannel) -> Result<Files> {
        match channel {
            RuntimeChannel::Fork => self.fork_files(),
            _ => self.packages.ensure(&self.packages.selected()),
        }
    }

    fn apply(&self, root: &Path, files: &Files) -> Result<()> {
        self.environment.assert_stopped()?;
        let plans: Vec<_> = files.iter().map(|(name, bytes)| Replacement::write(name, bytes.clone())).collect();
        replace_files(root, &plans)
    }

    fn set_channel(&self, channel: RuntimeChannel) -> Result<BackendChange> {
        if !matches!(channel, RuntimeChannel::Official | RuntimeChannel::Fork) {
            return Err(failure("invalidValue"));
        }
        self.change(|| {
            let state = self.status()?;
            if state.backend != RuntimeBackend::Vulkan {
                return Err(failure("notEnabled"));
            }
            let restart_required = state.channel != Some(channel);
            if restart_required {
                self.apply(require(&state, &["mi"])?, &self.files(channel)?)?;
            }
            Ok(BackendChange { backend: state.backend, channel: Some(channel), restart_required })
        })
    }

    fn check_updates(&self, force: bool) -> Result<VulkanStatus> {
        std::thread::scope(|scope| {
            scope.spawn(|| self.environment.package().check(force));
            self.packages.check_updates()
        })?;
        self.status()
    }

    /// A repaired build in use is replaced with the released one, so the game has to be closed before
    /// anything is downloaded. The upstream's build is left in place.
    fn update_fork(&self) -> Result<VulkanForkUpdate> {
        self.change(|| {
            let state = self.status()?;
            let applied = matches!(state.channel, Some(RuntimeChannel::Fork | RuntimeChannel::Outdated));
            if applied {
                self.environment.assert_stopped()?;
            }
            let current = state.fork.as_ref().and_then(|fork| fork.version.clone());
            let updated = self.environment.package().update(current.as_deref())?.version;
            if applied {
                self.apply(require(&state, &["mi"])?, &self.fork_files()?)?;
            }
            Ok(VulkanForkUpdate { status: self.status()?, updated, applied })
        })
    }

    fn update(&self) -> Result<VulkanStatus> {
        self.change(|| {
            let state = self.status()?;
            let release = self.packages.pending().filter(|_| state.updates.update_available);
            let release = release.ok_or_else(|| failure("alreadyCurrent"))?;
            let files = self.packages.ensure(&release)?;
            if state.channel == Some(RuntimeChannel::Official) {
                self.apply(require(&state, &["mi"])?, &files)?;
            }
            self.packages.commit(release)?;
            self.status()
        })
    }
}

fn is_library(name: &str) -> bool {
    name.to_lowercase().ends_with(".dll")
}

/// EFMI's folder, or an error that names the requirements among `ids` that are not met.
fn require<'a>(state: &'a VulkanStatus, ids: &[&str]) -> Result<&'a Path> {
    let missing = state.checks.iter().filter(|check| ids.contains(&check.id.as_str()) && !check.ok);
    let missing: Vec<_> = missing.map(|check| format!("{}：{}", check.title, check.message)).collect();
    ensure!(missing.is_empty(), missing.join("\n"));
    state.mi_root.as_deref().ok_or_else(|| failure("miRequired"))
}

fn service() -> &'static Service {
    static SERVICE: LazyLock<Service> = LazyLock::new(|| Service {
        packages: Packages::open(
            paths::components_dir().join("efmi-vulkan"),
            paths::profile_dir().join("efmi-vulkan").join("packages"),
        ),
        environment: Box::new(Manager),
        busy: Mutex::new(()),
    });
    &SERVICE
}

pub fn status() -> Result<VulkanStatus> {
    service().status()
}

/// `VulkanNative` cannot be chosen; that runtime is EFMR's now. `confirmed` allows replacing an unknown DLL.
pub fn set_backend(backend: RuntimeBackend, confirmed: bool) -> Result<BackendChange> {
    service().set_backend(backend, confirmed)
}

/// `Official` or `Fork`.
pub fn set_channel(channel: RuntimeChannel) -> Result<BackendChange> {
    service().set_channel(channel)
}

/// Asks the upstream and the fork for newer builds. A failure is part of the status.
pub fn check_updates(force: bool) -> Result<VulkanStatus> {
    service().check_updates(force)
}

/// Takes the upstream's newest release.
pub fn update() -> Result<VulkanStatus> {
    service().update()
}

/// Takes the repaired build the fork released last.
pub fn update_fork() -> Result<VulkanForkUpdate> {
    service().update_fork()
}

/// Fails while Endfield or the XXMI Launcher runs. The Launcher writes into the same folder, for those
/// who still open it.
pub fn assert_endfield_stopped() -> Result<()> {
    match running_programs(&[ENDFIELD_PROGRAM, "XXMI Launcher.exe"])?.first() {
        None => Ok(()),
        Some(program) => {
            let is_game = program.name.eq_ignore_ascii_case(ENDFIELD_PROGRAM);
            let name = if is_game { t!("backend.efmiVulkan.gameTitle") } else { "XXMI Launcher".into() };
            Err(Error::msg(t!("backend.efmiVulkan.closeGameFirst", name = name)))
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
