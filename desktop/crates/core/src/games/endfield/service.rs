//! The services of Endfield's loaders, and what they do when the manager starts.

use std::sync::{LazyLock, Mutex, PoisonError};

use super::{
    better,
    eff::{EffFolders, EffHost, EffLaunch, EffService, start_loader},
    eff_packages::{EffPackages, fetch_from_network},
    efmr::{EfmrHost, EfmrService},
    efmr_migration::{self, MigrationHost},
    hdr,
    present_method::{self, PresentMethod, Vendor},
    vulkan,
};
use crate::{
    games::{definitions::ENDFIELD, settings},
    install::{
        component_packages::{Component, component_package},
        mi_forks::{RuntimeBackend, runtime_backend},
        xxmi::{COMPONENTS_CHANGED, ComponentSource, ComponentsChanged},
    },
    mods::loaders::{self, LoaderService},
    persist::relocate::{Relocation, relocate_mod},
    prelude::*,
    system::{files, launch},
};

const EFMR: &str = "efmr";
const EFF: &str = "eff";

pub fn efmr() -> &'static EfmrService {
    static SERVICE: LazyLock<EfmrService> =
        LazyLock::new(|| EfmrService::new(paths::data_root().join("EFMR"), component_package(Component::Efmr), Endfield));
    &SERVICE
}

pub fn eff() -> &'static EffService {
    static SERVICE: LazyLock<EffService> = LazyLock::new(|| {
        let root = paths::data_root().join("EFF");
        let legacy = paths::profile_dir().join("eff");
        let folders = EffFolders {
            state_file: root.join("state.json"),
            backups: root.join("backup"),
            legacy_state_file: legacy.join("state.json"),
            legacy_backups: legacy.join("backup"),
            root,
        };
        let packages = EffPackages::new(folders.root.join("packages"), Box::new(fetch_from_network));
        EffService::new(folders, packages, component_package(Component::Eff), Endfield)
    });
    &SERVICE
}

/// Whether EFMR is the game's loader, rather than EFMI.
pub fn is_efmr_current() -> bool {
    settings::primary_loader(ENDFIELD).is_some_and(|loader| loader.id == EFMR)
}

fn game_path() -> Option<PathBuf> {
    settings::game_paths(ENDFIELD).game
}

/// The folder of EFMI, which holds its Mods.
fn efmi_root() -> Option<PathBuf> {
    settings::game_paths(ENDFIELD).folder_mods?.parent().map(Path::to_owned)
}

/// The graphics card. It does not change while the manager runs; an unknown one is asked for again.
fn graphics() -> PresentMethod {
    static KNOWN: Mutex<Option<PresentMethod>> = Mutex::new(None);
    if let Some(known) = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        return known;
    }
    let found = present_method::read();
    if found.vendor != Vendor::Unknown {
        *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(found.clone());
    }
    found
}

fn changed(source: ComponentSource) {
    COMPONENTS_CHANGED.emit(ComponentsChanged { game_id: ENDFIELD.into(), source: Some(source) });
    settings::notify_games_changed();
}

struct Endfield;

impl EfmrHost for Endfield {
    fn game_path(&self) -> Option<PathBuf> {
        game_path()
    }
    fn graphics(&self) -> PresentMethod {
        graphics()
    }
    fn assert_stopped(&self) -> Result<()> {
        vulkan::assert_endfield_stopped()
    }
    fn start_loader(&self, program: &Path, folder: &Path, arguments: &[String]) -> Result<()> {
        launch::start_elevated(program, folder, arguments)
    }
    fn has_legacy_runtime(&self) -> bool {
        efmi_root().is_some_and(|root| has_legacy_runtime(&root))
    }
    fn is_current(&self) -> bool {
        is_efmr_current()
    }
    fn is_enabled(&self) -> bool {
        loaders::primary_enabled(ENDFIELD)
    }
    fn changed(&self) {
        changed(ComponentSource::Efmr);
    }
}

impl EffHost for Endfield {
    fn game_path(&self) -> Option<PathBuf> {
        game_path()
    }
    fn is_vulkan(&self) -> bool {
        let bridge = || std::fs::read(efmi_root()?.join("d3d11.dll")).ok().map(|bytes| runtime_backend(&bytes));
        is_efmr_current() || bridge() == Some(RuntimeBackend::Vulkan)
    }
    fn assert_stopped(&self) -> Result<()> {
        vulkan::assert_endfield_stopped()
    }
    fn start_loader(&self, launch: &EffLaunch) -> Result<()> {
        start_loader(launch, |program, folder, arguments| launch::start_elevated(program, folder, arguments))
    }
    fn trash(&self, folder: &Path) -> Result<()> {
        files::move_path_to_recycle_bin(folder, "eff-mod")
    }
    fn item_folder(&self, library: &Path, name: &str) -> Result<PathBuf> {
        loaders::item_folder(ENDFIELD, library, name)
    }
    fn changed(&self) {
        changed(ComponentSource::Eff);
    }
}

/// EFMR installs itself before it becomes the game's loader.
struct EfmrLoader;

impl LoaderService for EfmrLoader {
    fn activate(&self) -> Result<()> {
        efmr().prepare_launch()
    }
}

/// Puts the loaders to work and finishes moves of earlier versions in the background. Call it once, after
/// the games are read.
pub fn initialize() -> Result<()> {
    loaders::register(ENDFIELD, EFF, eff())?;
    loaders::register(ENDFIELD, better::ID, better::Better::new()?)?;
    loaders::register(ENDFIELD, EFMR, EfmrLoader)?;
    if let Err(error) = hdr::leave_launcher() {
        warn!("[HDR] Leaving the XXMI Launcher's settings is left for the next start: {error:#}");
    }
    task::detach("eff-sync", || {
        if let Err(error) = eff().sync() {
            warn!("[EFF] Managed data migration pending: {error:#}");
        }
    });
    task::detach("efmr-start", || {
        if let Err(error) = choose_loader() {
            warn!("[EFMR] Start-up check pending: {error:#}");
        }
    });
    Ok(())
}

/// Whether EFMI's folder still has the native runtime of before EFMR.
pub(crate) fn has_legacy_runtime(efmi: &Path) -> bool {
    efmr_migration::has_legacy_runtime(efmi)
}

struct Move;

impl MigrationHost for Move {
    fn assert_stopped(&self) -> Result<()> {
        vulkan::assert_endfield_stopped()
    }
    fn install(&self) -> Result<()> {
        efmr().prepare_launch()
    }
    fn relocate(&self, from_mods: &Path, to_mods: &Path, from_dir: &Path, to_dir: &Path) -> Result<()> {
        relocate_mod(&Relocation { game_id: ENDFIELD, from_mods, to_mods, from_dir, to_dir })
    }
    fn restore_dx11(&self) -> Result<()> {
        vulkan::set_backend(RuntimeBackend::Dx11, false).map(|_| ())
    }
    fn is_done(&self) -> bool {
        settings::game(ENDFIELD).is_some_and(|game| game.flag("efmrMigrated", false))
    }
    fn finish(&self) -> Result<()> {
        settings::update_game(ENDFIELD, |game| {
            let disabled: Vec<String> = game.get("disabledLoaders");
            game.set("efmrMigrated", true);
            game.set("primaryLoader", EFMR);
            game.set("loaderPicked", true);
            game.set("disabledLoaders", disabled.into_iter().filter(|id| id != EFMR).collect::<Vec<_>>());
        })
        .map(|_| ())
    }
}

/// Moves those who ran the native runtime inside EFMI over to EFMR, and leaves EFMR where it cannot run.
fn choose_loader() -> Result<()> {
    if settings::game(ENDFIELD).is_none() {
        return Ok(());
    }
    if let (Some(efmi), mods) = (efmi_root(), settings::game_paths(ENDFIELD).folder_mods) {
        match efmr_migration::migrate(&Move, &efmi, mods.as_deref(), &efmr().root) {
            Ok(Some(migrated)) => {
                info!("[EFMR] Native runtime users moved over: {} Mods", migrated.mods.len());
                settings::notify_games_changed();
                return Ok(());
            }
            Ok(None) => {}
            Err(error) => warn!("[EFMR] Moving the native runtime out of EFMI is left for the next start: {error:#}"),
        }
    }
    let falls_back = |vendor| {
        let picked = settings::game(ENDFIELD).is_some_and(|game| game.flag("loaderPicked", false));
        efmr_migration::falls_back_to_efmi(is_efmr_current(), picked, vendor)
    };
    // Only a default choice needs the startup check. A manual switch prepares its own files.
    if !falls_back(Vendor::Other) {
        return Ok(());
    }
    if falls_back(present_method::vendor()) {
        settings::update_game(ENDFIELD, |game| game.set("primaryLoader", "efmi"))?;
    } else if is_efmr_current() && loaders::primary_enabled(ENDFIELD) && !efmr().is_installed() {
        // Make the settings available before the first game launch.
        efmr().prepare_launch()?;
    }
    Ok(())
}
