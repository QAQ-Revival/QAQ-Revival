//! The runtime and Core of the 3DMigoto importers: what is installed, which releases there are, installing, updating
//! and switching between the official and QAQ-Revival's repaired builds. The files are in the importer's folder, the
//! parent of the game's Mods folder.

use std::{fs, sync::LazyLock};

pub use crate::games::importers::service::importer_root;

use super::{
    component_packages::{Component, component_package},
    component_updates::{ComponentPackage, PackageUpdates},
    mi_forks::{self, Bundle, Replacement},
    official_packages::{OfficialPackage, official_package},
    variants::{OfficialRuntime, Variants},
};
use crate::{
    games::{
        definitions::{self, ENDFIELD},
        importer_launch::RUNTIME,
        importers::{files, profiles::profile},
        running_programs::running_programs,
        settings, updates,
    },
    prelude::*,
    support::task::{Solo, SoloGuard},
};

/// Sent when the files of a loader changed, or an operation on them began or ended.
pub static COMPONENTS_CHANGED: Topic<ComponentsChanged> = Topic::new();
/// How far a download of the importer's packages is.
pub static IMPORTER_PROGRESS: Topic<ImporterProgress> = Topic::new();

/// The services that install and update files a game loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ComponentSource {
    /// The runtime and Core of the game's importer.
    #[serde(rename = "mi")]
    Importer,
    Efmr,
    /// EFMI's Vulkan runtime.
    Vulkan,
    Eff,
    /// RenoDX and ReShade for Endfield.
    Hdr,
    /// `wwmi-dx12` and ReShade for Wuthering Waves.
    Dx12,
    Aurora,
    Dlss5,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentsChanged {
    pub game_id: String,
    /// Nothing when any of them may have changed.
    pub source: Option<ComponentSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImporterStage {
    Download,
    Install,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImporterProgress {
    pub game_id: String,
    /// `XXMI` for the runtime, or the importer's name.
    pub package: String,
    pub stage: ImporterStage,
    pub downloaded: u64,
    /// Zero while the size is not known.
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImporterPart {
    Runtime,
    Core,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Official,
    /// QAQ-Revival's repaired build.
    Fork,
}

/// What the files on disk are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalKind {
    Official,
    Fork,
    /// An older build of the fork.
    Outdated,
    /// EFMI's Vulkan runtime, which the renderer switch replaces.
    Vulkan,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBuild {
    pub kind: LocalKind,
    pub version: Option<String>,
    /// The short source commit of a repaired build.
    pub build: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairedBuild {
    pub version: Option<String>,
    /// The short source commit.
    pub build: String,
}

/// An official release beside what is installed. The stored checks of both managers hold it, and the earlier one
/// writes null for a text it does not have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfficialRelease {
    /// `XXMI` or the importer's name.
    pub id: String,
    #[serde(deserialize_with = "text_or_nothing")]
    pub installed: String,
    /// Empty before a check found one.
    #[serde(deserialize_with = "text_or_nothing")]
    pub latest: String,
    pub update_available: bool,
    #[serde(deserialize_with = "text_or_nothing")]
    pub error: String,
    pub source: String,
}

fn text_or_nothing<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<String, D::Error> {
    Ok(Option::deserialize(reader)?.unwrap_or_default())
}

/// The runtime or the Core, with both builds of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterComponent {
    pub id: ImporterPart,
    pub name: String,
    pub source: String,
    pub local: LocalBuild,
    /// The version of the official build at hand.
    pub official: Option<String>,
    pub fork: Option<RepairedBuild>,
    /// There is a repaired build of it for this game.
    pub switchable: bool,
    pub can_use_official: bool,
    pub can_use_fork: bool,
    pub can_update_official: bool,
    /// The files on disk are in no version the manager holds, so a switch cannot bring them back.
    pub confirm_replace: bool,
    /// Why a switch is not possible.
    pub reason: Option<String>,
    /// To say once after a switch: the versions of the pair it made differ.
    pub note: Option<String>,
    pub updates: OfficialRelease,
    pub fork_updates: Option<PackageUpdates>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterStatus {
    /// `EFMI`, `WWMI`, `GIMI`, `ZZMI` or `SRMI`.
    pub importer: String,
    /// Missing while the game has no Mods folder.
    pub root: Option<PathBuf>,
    pub installed: bool,
    /// Empty while nothing is installed.
    pub components: Vec<ImporterComponent>,
    pub busy: bool,
}

/// The official release an update brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialUpdate {
    pub version: String,
}

/// The repaired build an update brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkUpdate {
    pub version: String,
    /// The repaired build in use was replaced with it.
    pub applied: bool,
}

/// Set for the length of an installation, switch or update of an importer.
static OPERATING: Solo = Solo::new();

/// Whether such an operation is under way. Changes of the other loaders are refused meanwhile.
pub fn is_busy() -> bool {
    OPERATING.is_busy()
}

/// The folder of a game's importer once its files are in it.
pub fn installation(game_id: &str) -> Option<PathBuf> {
    IMPORTERS.installation(game_id)
}

/// The DX11 runtime of a variant, or of the other one where there is none.
pub fn dx11_runtime(game_id: &str, variant: Variant) -> Result<(Variant, Vec<u8>)> {
    IMPORTERS.variants.dx11_runtime(game_id, variant)
}

/// What is installed for a game, beside what the last check found.
pub fn status(game_id: &str) -> Result<ImporterStatus> {
    IMPORTERS.status(game_id)
}

/// Asks for new official packages and repaired builds. A failure is part of the status.
pub fn check(game_id: &str, force: bool) -> Result<ImporterStatus> {
    IMPORTERS.check(game_id, force)
}

/// Puts the importer into its folder: the official Core, and the repaired runtime where there is one. An existing
/// installation keeps its variants and gets what is missing or newer.
pub fn install(game_id: &str) -> Result<()> {
    operate(game_id, || IMPORTERS.install(game_id))
}

/// Uses the other build of a part. `confirmed` allows replacing files the manager cannot bring back.
pub fn change(game_id: &str, part: ImporterPart, variant: Variant, confirmed: bool) -> Result<()> {
    operate(game_id, || IMPORTERS.change(game_id, part, variant, confirmed))
}

/// Takes the latest official release. In use, it replaces the files at once; beside a repaired build it is kept.
pub fn update_official(game_id: &str, part: ImporterPart) -> Result<OfficialUpdate> {
    let entry = IMPORTERS.entry(game_id, part)?;
    operate(game_id, || IMPORTERS.update_official(game_id, &entry))
}

/// Takes the repaired build released last, in place of an older one in use. The official one in use stays as it is.
pub fn update_fork(game_id: &str, part: ImporterPart) -> Result<ForkUpdate> {
    let entry = IMPORTERS.entry(game_id, part)?;
    ensure!(entry.switchable, t!("settings.mi.unsupported"));
    operate(game_id, || IMPORTERS.update_fork(game_id, &entry))
}

/// Runs one change of an importer at a time, whichever game it is for.
fn operate<T>(game_id: &str, action: impl FnOnce() -> Result<T>) -> Result<T> {
    /// Tells the pages that it is over, also after a panic.
    struct Ended<'a>(&'a str, Option<SoloGuard<'static>>);
    impl Drop for Ended<'_> {
        fn drop(&mut self) {
            drop(self.1.take());
            announce(self.0);
        }
    }
    let turn = OPERATING.begin().ok_or_else(|| Error::msg(t!("settings.mi.busy")))?;
    let mut ended = Ended(game_id, Some(turn));
    announce(game_id);
    let result = action();
    // The status counts as unknown while an operation runs, so the turn ends before it is read again.
    drop(ended.1.take());
    updates::refresh_importer(game_id);
    result
}

fn announce(game_id: &str) {
    COMPONENTS_CHANGED.emit(ComponentsChanged { game_id: game_id.into(), source: Some(ComponentSource::Importer) });
}

type Lookup<K, V> = Box<dyn Fn(K) -> V + Send + Sync>;

/// The importers of the games, with where their files are and come from.
struct Importers {
    root: Box<dyn Fn(&str) -> Result<PathBuf> + Send + Sync>,
    official: Lookup<&'static str, Option<&'static OfficialPackage>>,
    fork: Lookup<ImporterPart, &'static dyn ComponentPackage>,
    /// The first of these programs that runs.
    running: Lookup<&'static [&'static str], Result<Option<String>>>,
    variants: Variants,
}

/// The package of the runtime. Those of the Cores have the names of their importers.
const RUNTIME_PACKAGE: &str = "XXMI";

static IMPORTERS: LazyLock<Importers> = LazyLock::new(|| Importers {
    root: Box::new(importer_root),
    official: Box::new(official_package),
    fork: Box::new(fork_package),
    running: Box::new(|names| {
        // The XXMI Launcher writes into the same folder, for those who still open it.
        let names: Vec<&str> = names.iter().copied().chain(["XXMI Launcher.exe"]).collect();
        Ok(running_programs(&names)?.into_iter().next().map(|program| program.name))
    }),
    variants: Variants {
        installation: Box::new(|game_id| installed_in(importer_root(game_id).ok()?, game_id)),
        official_runtime: Box::new(|| downloaded_runtime(official_package(RUNTIME_PACKAGE)?)),
        runtime: Box::new(|| fork_package(ImporterPart::Runtime).active()),
        core: Box::new(|| fork_package(ImporterPart::Core).active()),
    },
});

fn fork_package(part: ImporterPart) -> &'static dyn ComponentPackage {
    component_package(match part {
        ImporterPart::Runtime => Component::XxmiRuntime,
        ImporterPart::Core => Component::EfmiCore,
    })
}

fn installed_in(root: PathBuf, game_id: &str) -> Option<PathBuf> {
    files::is_installed(&root, game_id).then_some(root)
}

fn downloaded_runtime(package: &OfficialPackage) -> Option<OfficialRuntime> {
    let bundle = package.active().ok()?;
    Some(OfficialRuntime { bytes: bundle.read(RUNTIME)?, version: bundle.manifest.version? })
}

fn importer_of(game_id: &str) -> Result<&'static str> {
    definitions::importer(game_id).ok_or_else(|| Error::msg(t!("settings.mi.unsupported")))
}

impl Importers {
    fn installation(&self, game_id: &str) -> Option<PathBuf> {
        (self.variants.installation)(game_id)
    }

    fn package(&self, name: &'static str) -> Result<&'static OfficialPackage> {
        (self.official)(name).ok_or_else(|| Error::msg(t!("settings.mi.unsupported")))
    }

    fn components(&self, game_id: &str) -> Vec<ImporterComponent> {
        if self.installation(game_id).is_none() {
            return Vec::new();
        }
        self.variants.components(game_id).unwrap_or_else(|error| {
            warn!("[{game_id}] the importer could not be read: {error:#}");
            Vec::new()
        })
    }

    /// A part of an installed importer.
    fn entry(&self, game_id: &str, part: ImporterPart) -> Result<ImporterComponent> {
        let parts = self.variants.components(game_id)?;
        parts.into_iter().find(|entry| entry.id == part).ok_or_else(|| Error::msg(t!("settings.mi.unsupported")))
    }

    fn kind_of(&self, game_id: &str, part: ImporterPart) -> Option<LocalKind> {
        self.entry(game_id, part).ok().map(|entry| entry.local.kind)
    }

    /// What is on disk beside what the packages found last.
    fn read(&self, game_id: &str) -> Result<ImporterStatus> {
        let importer = importer_of(game_id)?;
        let root = (self.root)(game_id).ok();
        let mut components = self.components(game_id);
        for component in &mut components {
            let (id, installed) = match component.id {
                // Beside a repaired runtime the official one is what was downloaded.
                ImporterPart::Runtime if component.local.kind == LocalKind::Official => {
                    (RUNTIME_PACKAGE, component.local.version.clone())
                }
                ImporterPart::Runtime => (RUNTIME_PACKAGE, component.official.clone()),
                ImporterPart::Core => (importer, root.as_ref().and_then(|root| files::installed_version(root, game_id))),
            };
            let state = self.package(id)?.state(installed.as_deref());
            component.updates = OfficialRelease {
                id: id.into(),
                installed: installed.unwrap_or_default(),
                latest: state.latest.unwrap_or_default(),
                update_available: state.update_available,
                error: state.error.unwrap_or_default(),
                source: state.source,
            };
            if component.switchable {
                let held = component.fork.as_ref().and_then(|fork| fork.version.as_deref());
                component.fork_updates = Some((self.fork)(component.id).state(held));
            }
        }
        let installed = self.installation(game_id).is_some();
        Ok(ImporterStatus { importer: importer.into(), root, installed, components, busy: is_busy() })
    }

    fn status(&self, game_id: &str) -> Result<ImporterStatus> {
        let mut status = self.read(game_id)?;
        let installed = status.components.iter().map(|component| component.updates.clone()).collect();
        let merged = updates::merge_installed(updates::checked_components(game_id), installed);
        for component in &mut status.components {
            if let Some(release) = merged.iter().find(|release| release.id == component.updates.id) {
                component.updates = release.clone();
            }
        }
        Ok(status)
    }

    fn check(&self, game_id: &str, force: bool) -> Result<ImporterStatus> {
        let importer = importer_of(game_id)?;
        if !is_busy() {
            let (runtime, core) = (self.package(RUNTIME_PACKAGE)?, self.package(importer)?);
            let parts = self.components(game_id);
            std::thread::scope(|scope| {
                scope.spawn(|| runtime.check(force));
                scope.spawn(|| core.check(force));
                for part in parts.iter().filter(|part| part.switchable) {
                    let package = (self.fork)(part.id);
                    scope.spawn(move || package.check(force));
                }
            });
        }
        self.read(game_id)
    }

    fn assert_closed(&self, game_id: &str) -> Result<()> {
        let programs = profile(game_id).map_or(&[][..], |profile| profile.programs);
        match (self.running)(programs)? {
            Some(name) => bail!(t!("settings.mi.closeForUpdate", name = name)),
            None => Ok(()),
        }
    }

    /// Downloads with the progress in the list of jobs and on the settings page.
    fn download(&self, job: &JobHandle, game_id: &str, name: &'static str) -> Result<Bundle> {
        let report = |stage, downloaded, total| {
            let (game_id, package) = (game_id.to_owned(), name.to_owned());
            IMPORTER_PROGRESS.emit(ImporterProgress { game_id, package, stage, downloaded, total });
        };
        report(ImporterStage::Download, 0, 0);
        let bundle = self.package(name)?.download(|done, total| {
            let total = total.unwrap_or(0);
            job.progress(JobProgress::phase("settings.mi.progress.download").value("name", name).of(done, total).bytes());
            report(ImporterStage::Download, done, total);
        })?;
        report(ImporterStage::Install, 0, 0);
        Ok(bundle)
    }

    /// Puts the repair back over a Core just replaced, if it is made for that version. Over another one it is the
    /// user's call.
    fn repair_again(&self, game_id: &str, version: &str) -> Result<()> {
        let fork = self.entry(game_id, ImporterPart::Core)?.fork.and_then(|fork| fork.version);
        if fork.is_some_and(|fork| fork.starts_with(&format!("{version}."))) {
            self.variants.change(game_id, ImporterPart::Core, Variant::Fork, true)?;
        }
        Ok(())
    }

    fn install(&self, game_id: &str) -> Result<()> {
        let importer = importer_of(game_id)?;
        let root = (self.root)(game_id)?;
        mi_forks::ensure_plain(&root)?;
        self.assert_closed(game_id)?;
        let existed = self.installation(game_id).is_some();
        let is_official = existed && self.kind_of(game_id, ImporterPart::Runtime) == Some(LocalKind::Official);
        let (runtime, core) = (self.package(RUNTIME_PACKAGE)?, self.package(importer)?);
        std::thread::scope(|scope| {
            scope.spawn(|| runtime.check(false));
            core.check(false);
        });
        let spec = JobSpec::new("xxmi-install", "downloads.jobs.kinds.xxmiInstall").value("name", importer);
        jobs::track(spec, |job| {
            let core = self.download(job, game_id, importer)?;
            let runtime = self.download(job, game_id, RUNTIME_PACKAGE)?;
            self.assert_closed(game_id)?;
            let is_repaired = existed && self.kind_of(game_id, ImporterPart::Core) == Some(LocalKind::Fork);
            files::install_core(&root, game_id, &core)?;
            if is_official || !root.join(RUNTIME).is_file() {
                deploy_runtime(&root, &runtime)?;
            }
            if !existed {
                let with_runtime = settings::game(game_id).is_none_or(|game| !game.flag("wuwaDx12Enabled", false));
                self.variants.prefer_forks(game_id, with_runtime)?;
            } else if is_repaired {
                self.repair_again(game_id, core.manifest.version.as_deref().unwrap_or_default())?;
            }
            Ok(())
        })?;
        settings::notify_games_changed();
        Ok(())
    }

    fn change(&self, game_id: &str, part: ImporterPart, variant: Variant, confirmed: bool) -> Result<()> {
        importer_of(game_id)?;
        self.assert_closed(game_id)?;
        let is_missing = || (self.variants.official_runtime)().is_none();
        if part == ImporterPart::Runtime && variant == Variant::Official && is_missing() {
            jobs::track(official_job(RUNTIME_PACKAGE), |job| self.download(job, game_id, RUNTIME_PACKAGE))?;
            // It took a while, and the game may run by now.
            self.assert_closed(game_id)?;
        }
        self.variants.change(game_id, part, variant, confirmed)?;
        if game_id == ENDFIELD && part == ImporterPart::Runtime {
            settings::notify_games_changed();
        }
        Ok(())
    }

    fn update_official(&self, game_id: &str, entry: &ImporterComponent) -> Result<OfficialUpdate> {
        let name = if entry.id == ImporterPart::Runtime { RUNTIME_PACKAGE } else { importer_of(game_id)? };
        let root = (self.root)(game_id)?;
        let deploys = entry.id == ImporterPart::Core || entry.local.kind == LocalKind::Official;
        let assert_closed = || if deploys { self.assert_closed(game_id) } else { Ok(()) };
        assert_closed()?;
        self.package(name)?.check(true);
        jobs::track(official_job(name), |job| {
            let bundle = self.download(job, game_id, name)?;
            assert_closed()?;
            let version = bundle.manifest.version.clone().unwrap_or_default();
            if entry.id == ImporterPart::Core {
                files::install_core(&root, game_id, &bundle)?;
                if entry.local.kind == LocalKind::Fork {
                    self.repair_again(game_id, &version)?;
                }
            } else if deploys {
                deploy_runtime(&root, &bundle)?;
            }
            Ok(OfficialUpdate { version })
        })
    }

    fn update_fork(&self, game_id: &str, entry: &ImporterComponent) -> Result<ForkUpdate> {
        let is_used = matches!(entry.local.kind, LocalKind::Fork | LocalKind::Outdated);
        if is_used {
            self.assert_closed(game_id)?;
        }
        let held = entry.fork.as_ref().and_then(|fork| fork.version.as_deref());
        let installed = (self.fork)(entry.id).update(held)?;
        // It took a while, and the game may run by now. The download stays then, and the page offers it.
        let apply = || {
            self.assert_closed(game_id)?;
            self.variants.change(game_id, entry.id, Variant::Fork, false)
        };
        let applied = is_used
            && apply().inspect_err(|error| warn!("[{game_id}] the new repair is not in use yet: {error:#}")).is_ok();
        Ok(ForkUpdate { version: installed.version, applied })
    }
}

fn official_job(name: &str) -> JobSpec {
    JobSpec::new("xxmi-update", "downloads.jobs.kinds.officialUpdate").value("name", name)
}

fn deploy_runtime(root: &Path, bundle: &Bundle) -> Result<()> {
    let bytes = bundle.read(RUNTIME).ok_or_else(mi_forks::missing_bundle)?;
    if fs::read(root.join(RUNTIME)).is_ok_and(|own| own == bytes) {
        return Ok(());
    }
    mi_forks::replace_files(root, &[Replacement::write(RUNTIME, bytes)])
}

#[cfg(test)]
mod tests;
