//! The games whose Mods are Unreal packages: Neverness to Everness and Silver Palace.
//!
//! Both run on the player's Aurora. Its engine loads from `AuroraMods` and shows a folder with the prefix `AU GRP - `
//! as a group.

pub mod aurora;
pub mod deployment;
pub mod files;
mod quick_start;
pub mod service;
pub mod session;

pub use service::{PakClient, PakLoader, PakMods, PakSession, PakStatus};

use std::{
    collections::HashSet,
    sync::{Arc, LazyLock},
};

use super::{
    definitions::{NEVERNESS, SILVER_PALACE, is_pak_game},
    neverness, running_programs, settings, silver_palace,
};
use crate::{
    characters::{catalog, hidden, libraries, shelves},
    mods::{loaders, store},
    prelude::*,
    system,
};
use service::{Host, Service};

const FOLDER: &[&str] = &["AuroraMods", "AU GRP - QAQR"];

/// One line of what a loader needs before it can start a game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub message: String,
}

struct AuroraGame {
    game_id: &'static str,
    /// What Aurora calls the game.
    aurora: &'static str,
    describe: fn(&Path) -> Option<PakClient>,
}

impl Host for AuroraGame {
    fn client(&self) -> PakClient {
        settings::game_paths(self.game_id).game.and_then(|game| (self.describe)(&game)).unwrap_or_default()
    }
    fn loader(&self) -> (Option<PathBuf>, bool) {
        let picked = settings::game(self.game_id).map(|game| game.text("pakLoaderPath")).unwrap_or_default();
        match picked.trim() {
            "" => (aurora::find(), false),
            picked => (Some(picked.into()), true),
        }
    }
    fn mods_root(&self) -> PathBuf {
        loaders::loader_mods_root(self.game_id, "pak")
    }
    fn hidden(&self) -> Box<dyn Fn(&str) -> bool + '_> {
        let hidden = hidden::HiddenNames::of(self.game_id);
        Box::new(move |character| hidden.contains(character))
    }
    fn running(&self, names: &[&str]) -> Result<HashSet<String>> {
        let programs = running_programs::running_programs(names)?;
        Ok(programs.into_iter().map(|program| program.name.to_lowercase()).collect())
    }
    fn prepare(&self, client: &PakClient) -> Result<Vec<String>> {
        if running_programs::any_running(&[aurora::EXECUTABLE]) {
            bail!(t!("backend.pak.auroraRunning"));
        }
        aurora::select_game(self.aurora, &client.root)?;
        Ok(vec!["--quick-start".into()])
    }
    fn start(&self, loader: &Path, args: &[String]) -> Result<()> {
        system::launch::start_elevated(loader, loader.parent().unwrap_or(loader), args)
    }
    fn start_game(&self, client: &PakClient, cancel: CancelToken) {
        quick_start::request(self.game_id, &client.root, cancel);
    }
    fn changed(&self) {
        settings::notify_games_changed();
    }
}

static NEVERNESS_SERVICE: LazyLock<Arc<Service>> = LazyLock::new(|| {
    let describe = |game: &Path| {
        let neverness::paths::Client { root, region, version, paks, .. } = neverness::paths::describe(game)?;
        Some(PakClient { found: true, root, region, version, paks })
    };
    Service::new(
        NEVERNESS,
        neverness::paths::PROCESS,
        &neverness::paths::LAUNCHER_PROCESSES,
        deployment::Deployment::new(paths::data_root().join("NTE"), FOLDER),
        Box::new(AuroraGame { game_id: NEVERNESS, aurora: "nte", describe }),
    )
});

static SILVER_PALACE_SERVICE: LazyLock<Arc<Service>> = LazyLock::new(|| {
    let describe = |game: &Path| {
        let silver_palace::paths::Client { root, region, version, paks } = silver_palace::paths::describe(game)?;
        Some(PakClient { found: true, root, region, version, paks })
    };
    Service::new(
        SILVER_PALACE,
        silver_palace::paths::PROCESS,
        &silver_palace::paths::LAUNCHER_PROCESSES,
        deployment::Deployment::new(paths::data_root().join("SilverPalace"), FOLDER),
        Box::new(AuroraGame { game_id: SILVER_PALACE, aurora: "sp", describe }),
    )
});

fn service(game_id: &str) -> Result<&'static Arc<Service>> {
    match game_id {
        NEVERNESS => Ok(&NEVERNESS_SERVICE),
        SILVER_PALACE => Ok(&SILVER_PALACE_SERVICE),
        _ => bail!(t!("backend.pak.unsupported")),
    }
}

pub fn status(game_id: &str) -> Result<PakStatus> {
    Ok(service(game_id)?.status())
}

/// Starts the game with its enabled Mods. The answer is what to say about Mods that were left out.
pub fn launch(game_id: &str) -> Result<Option<String>> {
    let _operation = aurora::OPERATION.begin().with_context(|| t!("backend.pak.busy"))?;
    service(game_id)?.launch()
}

/// Takes the Mods out of the game's folder.
pub fn restore(game_id: &str) -> Result<PakStatus> {
    service(game_id)?.restore()
}

pub(crate) fn loader(game_id: &str) -> Result<PakLoader> {
    Ok(service(game_id)?.loader())
}

pub(crate) fn install_aurora(game_id: &str) -> Result<()> {
    let operation = aurora::OPERATION.begin().with_context(|| t!("backend.pak.busy"))?;
    let before = loader(game_id)?;
    aurora::install(Some(&before.path))?;
    if before.custom {
        settings::update_game(game_id, |game| game.set("pakLoaderPath", ""))?;
    }
    drop(operation);
    crate::install::external::AURORA.changed();
    Ok(())
}

/// Uses this loader, or the one that is found when there is none.
pub fn select_loader(game_id: &str, file: Option<&Path>) -> Result<PakStatus> {
    let _operation = aurora::OPERATION.begin().with_context(|| t!("backend.pak.busy"))?;
    let service = service(game_id)?;
    if let Some(file) = file
        && !(file.is_file() && file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")))
    {
        bail!(t!("backend.pak.loaderInvalid"));
    }
    settings::update_game(game_id, |game| game.set("pakLoaderPath", file.unwrap_or(Path::new(""))))?;
    Ok(service.status())
}

/// Refuses a folder without packages for a game that loads nothing else.
pub fn assert_packages(game_id: &str, folder: &Path) -> Result<()> {
    if is_pak_game(game_id) && !files::has_packages(folder) {
        bail!(t!("backend.pak.packagesMissing"));
    }
    Ok(())
}

/// Takes the Mods of a run that ended with the manager closed out of the game, and moves the Mods of earlier versions
/// into the library.
pub fn initialize() {
    task::detach("pak-recovery", || {
        for service in [&*NEVERNESS_SERVICE, &*SILVER_PALACE_SERVICE] {
            if let Err(error) = service.recover() {
                warn!("[Pak] Mods of the last run are still in the game: {error:#}");
            }
        }
        if let Err(error) = migrate_neverness() {
            warn!("[Pak] Moving the older Pak Mods is left for the next start: {error:#}");
        }
    });
}

/// Once: the Pak Mods of earlier versions move out of the game's folder into the library.
fn migrate_neverness() -> Result<()> {
    use neverness::{migration, paths as client};
    let Some(game) = settings::game(NEVERNESS).filter(|game| !game.flag("pakMigrated", false)) else { return Ok(()) };
    let found = client::describe(Path::new(&game.text("gamePath")));
    let target = loaders::loader_mods_root(NEVERNESS, "pak");
    let sources = migration::legacy_folders(&game, found.as_ref(), &paths::data_root().join("NEMI"));
    if !sources.is_empty() && !running_programs::running_programs(&[client::PROCESS])?.is_empty() {
        return Ok(());
    }
    let moved = |from: &Path, to: &Path| {
        if let Err(error) = store::move_owner(from, to) {
            warn!("[Pak] {}: {error:#}", to.display());
        }
    };
    libraries::settled();
    let folder_of = |name: &str| Ok(shelves::new_root(&target, &catalog::display_name(name, NEVERNESS), None)?);
    let count = migration::migrate_mods(&sources, folder_of, moved)?;
    if let Some(client) = &found {
        migration::remove_legacy_plugin(&client.win64);
    }
    // The enabled ones were in the game, so this is not over before its folder is known.
    settings::update_game(NEVERNESS, |game| game.set("pakMigrated", found.is_some()))?;
    if count > 0 {
        info!("[Pak] {count} Neverness to Everness Mods moved into {}", target.display());
    }
    Ok(())
}
