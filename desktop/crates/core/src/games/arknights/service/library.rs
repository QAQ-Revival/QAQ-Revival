//! The library as a whole: where it is, bringing an older one over, and following Explorer.

use std::{
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::Duration,
};

use regex::Regex;

use super::{
    super::{
        GAME, component,
        deployment::{self, Deploy},
        files, layout, migration,
        names::{self, Names},
        settings_migration, story_index, upkeep,
    },
    BackupAction, LayoutBackup, LayoutRestored, LayoutStatus, Paths, Status, deploying,
    state::{self, Busy},
};
use crate::{
    characters::{catalog, directories, skins},
    desktop::notifications::{self, ALL_CHARACTERS, ModsChanged},
    games::settings,
    prelude::*,
    support::jobs::{self, JobHandle, JobProgress, JobSpec},
};

pub fn paths() -> Paths {
    let legacy = config::read(|config| config.text("arknightsLegacyDataRoot"));
    let root = if legacy.is_empty() { paths::data_root().join("Arknights") } else { paths::resolve(legacy) };
    let game = settings::game(GAME).unwrap_or_default();
    let configured = |field: &str| Some(game.text(field)).filter(|text| !text.trim().is_empty()).map(paths::resolve);
    Paths {
        library: configured("modFolderPath").unwrap_or_else(|| root.join("Mods")),
        destination: root.join("Resources"),
        bundle_root: root.join("PC-Bundles"),
        game: configured("gamePath"),
        root,
    }
}

/// The ids of an operator from all its names, `char_…`.
pub fn character_ids(character_name: &str) -> Vec<String> {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)char_[0-9]+_[a-z0-9]+").expect("a valid pattern"));
    let mut ids = Vec::new();
    for alias in catalog::alias_candidates(character_name, GAME, None) {
        for id in ID.find_iter(&alias) {
            if !ids.iter().any(|known| known == id.as_str()) {
                ids.push(id.as_str().to_owned());
            }
        }
    }
    ids
}

/// Fails for a Mod folder that is a link, or that overlaps the game or the manager's own folders.
/// Without `game` the configured one counts.
pub fn validate_library(library: &Path, game: Option<&Path>) -> Result<()> {
    let places = paths();
    let game = game.or(places.game.as_deref());
    ensure!(library.is_absolute(), t!("arknights.errors.invalidPath"));
    files::assert_outside_game(library, game)?;
    let around = game.and_then(Path::parent).is_some_and(|folder| files::inside(folder, library));
    ensure!(!around, t!("arknights.errors.gameWrite"));
    let overlaps = |folder: &PathBuf| files::inside(library, folder) || files::inside(folder, library);
    ensure!(![&places.destination, &places.bundle_root].into_iter().any(overlaps), t!("arknights.errors.overlap"));
    Ok(())
}

/// Creates the library, or starts bringing an older one over.
pub fn initialize() {
    let library = paths().library;
    let prepare = || -> Result<()> {
        validate_library(&library, None)?;
        // An older library is brought over before anything reads it.
        if migration::is_needed(&library) {
            bring_over();
            return Ok(());
        }
        std::fs::create_dir_all(&library)?;
        if !layout::is_current(&library) {
            layout::mark(&library, None)?;
        }
        if !state::with(|state| state.initialized.contains(&library)) {
            directories::ensure_default_character_folders(&library, GAME)?;
            state::with(|state| state.initialized.insert(library.clone()));
        }
        Ok(())
    };
    if let Err(error) = prepare() {
        deploying::failed(&error);
    }
}

/// The names filing and labels use. Reads the game's tables once for each game version.
pub fn names() -> Arc<Names> {
    #[cfg(test)]
    if let Some(names) = super::super::worker::fake::names() {
        return names;
    }
    let index = story_index::read();
    names::context((!index.stories.is_empty()).then_some(index))
}

/// Runs once for a library of the older layout, on its own thread and shown in the task list.
/// Everything that reads or changes the library waits for it through [`ready`].
fn bring_over() {
    /// Ends the wait of everyone else, whatever happened.
    struct Bringing(Option<Error>);
    impl Drop for Bringing {
        fn drop(&mut self) {
            if std::thread::panicking() {
                self.0.get_or_insert_with(|| crate::error::anyhow!("stopped"));
            }
            state::stop_bringing(self.0.as_ref());
        }
    }
    if !state::start_bringing() {
        return;
    }
    task::detach("arknights-layout", || {
        let places = paths();
        let mut bringing = Bringing(None);
        state::wait_for_operations();
        let job = JobSpec::new("arknights-layout", "downloads.jobs.kinds.arknightsLayout");
        bringing.0 = jobs::track(job, |job| convert_library(&places, job)).err();
        // Operators without a version get their empty folder before anyone reads the library.
        if bringing.0.is_none() {
            state::with(|state| state.initialized.remove(&places.library));
            initialize();
        }
        drop(bringing);
        let change = ModsChanged { full_refresh: true, ..ModsChanged::of(GAME, ALL_CHARACTERS) };
        notifications::notify_mods_changed(change);
    });
}

fn convert_library(places: &Paths, job: &JobHandle) -> Result<()> {
    let names = names();
    let result = migration::migrate(migration::Options {
        library: &places.library,
        root: &places.root,
        destination: Some(&places.destination),
        names: &names,
        progress: &mut |done, total| {
            job.progress(JobProgress::phase("downloads.jobs.phases.layout").of(done as u64, total as u64));
            Ok(())
        },
    })?;
    for failure in &result.failed {
        job.log(format!("{}: {}", failure.name, failure.error));
    }
    // Presets and other lists follow the new names. The library counts as brought over only
    // after that.
    settings_migration::convert(&result.packages, &places.root)?;
    layout::mark(&places.library, None)?;
    if !result.packages.is_empty() {
        // Parts cut from a package are new to the deployment. What goes wrong here is said by the
        // next one.
        let deploy = || {
            let plan = deployment::prepare(deploying::enabled_entries()?, None)?;
            deployment::deploy(Deploy::new(&places.library, &places.destination, places.game.as_deref()), &plan)
        };
        if let Err(error) = deploy() {
            job.log(error.to_string());
        }
    }
    Ok(())
}

/// Waits until the library can be read. A migration that failed is tried again by whoever asks next.
pub fn ready() -> Result<()> {
    const PAUSE: Duration = Duration::from_secs(15);
    let library = paths().library;
    let recent = state::with(|state| state.bring_failed.is_some_and(|time| time.elapsed() < PAUSE));
    if !recent && migration::is_needed(&library) {
        initialize();
    }
    state::wait_for_library();
    let error = state::with(|state| state.bring_error.clone());
    ensure!(!migration::is_needed(&library), t!("arknights.errors.layout", error = error));
    Ok(())
}

/// Takes over what was changed in Explorer since the library was last read. True when something
/// was, so that an inventory read before is out of date.
pub fn tend() -> bool {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    follow_explorer().unwrap_or_else(|error| {
        warn!("Arknights library: {error:#}");
        false
    })
}

fn follow_explorer() -> Result<bool> {
    let library = paths().library;
    if state::is_busy() || !layout::is_current(&library) {
        return Ok(false);
    }
    let found = layout::inventory(&library)?;
    if !upkeep::is_needed(&library, &found)? {
        return Ok(false);
    }
    // Names are only needed to file something new. Reading them can take a while.
    let names = names();
    let Some(_busy) = Busy::upkeep() else { return Ok(false) };
    let mut changed = upkeep::tidy(&library, &layout::inventory(&library)?, &names)?;
    if changed.as_ref().is_some_and(|changed| changed.renamed) {
        let next = upkeep::tidy(&library, &layout::inventory(&library)?, &names)?;
        changed = Some(next.unwrap_or_default());
    }
    let Some(changed) = changed else { return Ok(false) };
    settings_migration::follow(&changed.moved)?;
    for failure in &changed.failed {
        warn!("Arknights library: {}: {}", failure.name, failure.error);
    }
    // What went wrong is kept with the state of the deployment.
    let _ = deploying::sync(deploying::Sync::default());
    Ok(true)
}

pub fn status() -> Status {
    let places = paths();
    let (sync, filing, error) =
        state::with(|state| (state.sync.clone(), state.bringing, state.bring_error.clone()));
    let filled = |text: String| Some(text).filter(|text| !text.is_empty());
    Status {
        layout: LayoutStatus { filing, error: filled(error), backup: layout_backup(&places) },
        component: component::state(),
        sync,
        migration_error: filled(config::read(|config| config.text("arknightsMigrationError"))),
        game_path: places.game,
        root: places.root,
        library: places.library,
        destination: places.destination,
        bundle_root: places.bundle_root,
    }
}

/// The older layout is kept for going back to an older manager until the user removes it.
fn layout_backup(places: &Paths) -> Option<LayoutBackup> {
    migration::backup_info(&places.root)
}

/// Nothing after [`BackupAction::Remove`].
pub fn change_layout_backup(action: BackupAction) -> Result<Option<LayoutRestored>> {
    let _busy = Busy::operation()?;
    let places = paths();
    match action {
        BackupAction::Remove => {
            migration::remove_backup(&places.root)?;
            Ok(None)
        }
        BackupAction::Restore => {
            ensure!(!component::is_running().unwrap_or(false), t!("arknights.errors.gameRunning"));
            let restored = migration::restore(&places.library, &places.root)?;
            settings_migration::restore(&places.root)?;
            Ok(Some(restored))
        }
    }
}

/// The folder of a Mod by its name, which has to be in the library.
pub fn resolve_mod(character_name: &str, mod_name: &str) -> Result<PathBuf> {
    let character_name = skins::assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    let mod_name = skins::assert_safe_path_segment(mod_name, &t!("backend.validation.modName"))?;
    let places = paths();
    let found = directories::resolve_existing_mod(&character_name, &mod_name, GAME)?.map(|found| found.mod_path);
    let found = found.filter(|path| path.exists() && files::inside(path, &places.library));
    let found = found.with_context(|| t!("arknights.errors.modMissing"))?;
    files::assert_outside_game(&found, places.game.as_deref())?;
    Ok(found)
}
