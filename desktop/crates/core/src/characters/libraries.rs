//! Brings the libraries of every game into the layout by tabs ([`shelves`]): older ones are
//! sorted when the manager starts, and a new one gets its tabs and the game's characters when it
//! is first opened.

use std::{
    cell::Cell,
    collections::HashSet,
    sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError},
};

use super::{
    catalog, directories, editing, hidden,
    library::library_of,
    script_paths::{self, Found},
    shelf_migration::{self, STAGING, Sorting},
    shelves,
};
use crate::{
    games::{
        definitions::{self, ENDFIELD, NEVERNESS, SILVER_PALACE, WUTHERING_WAVES},
        endfield, running_programs, settings,
    },
    mods::{loaders, store},
    prelude::*,
    support::{
        jobs::{self, JobProgress, JobSpec},
        prefs,
    },
    view::categories,
};

/// Programs that hold the libraries as well, also before a game has started.
const LOADERS: [&str; 4] = ["EFMRLoader.exe", "EFFLoader.exe", "3DMigoto Loader.exe", "Aurora.exe"];

/// The programs that mean a game is open. Unreal games run as `<Project>-Win64-Shipping.exe`.
fn programs_of(game_id: &str) -> Vec<String> {
    let game_path = settings::game(game_id).map(|game| game.text("gamePath")).unwrap_or_default();
    let own = Path::new(&game_path).file_name().map(|name| name.to_string_lossy().into_owned());
    let hint = definitions::builtin_game(game_id).map_or("", |game| game.executable_hint);
    let unreal = match game_id {
        WUTHERING_WAVES => "Client-Win64-Shipping.exe",
        SILVER_PALACE => "SilverPalaceClient-Win64-Shipping.exe",
        NEVERNESS => "HTGame.exe",
        _ => "",
    };
    let named = hint.split('/').chain([unreal]).map(|name| name.trim().to_owned());
    own.into_iter().chain(named).filter(|name| !name.is_empty()).collect()
}

fn is_running(game_id: &str) -> Result<bool> {
    let programs = programs_of(game_id);
    let names: Vec<&str> = programs.iter().map(String::as_str).chain(LOADERS).collect();
    Ok(!running_programs::running_programs(&names)?.is_empty())
}

/// Every folder a game's loaders keep Mods in.
fn roots_of(game_id: &str) -> Vec<PathBuf> {
    let declared =
        definitions::game_loaders(game_id).iter().map(|loader| loaders::loader_mods_root(game_id, loader.id));
    let own = [settings::mods_path(game_id), settings::game_paths(game_id).folder_mods];
    let mut seen = HashSet::new();
    let roots = own.into_iter().flatten().chain(declared).filter(|root| !root.as_os_str().is_empty());
    roots.filter(|root| seen.insert(paths::comparable(root))).collect()
}

fn has_folders(root: &Path) -> Result<bool> {
    Ok(shelves::folders(&shelves::read(root)?).next().is_some())
}

/// Whether a sorting stopped midway: some of the folders are in none of their places.
pub(crate) fn is_interrupted(root: &Path) -> bool {
    root.join(STAGING).exists()
}

/// Libraries that were tried. What failed is left for the next start.
fn tried() -> MutexGuard<'static, HashSet<PathBuf>> {
    static TRIED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);
    TRIED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// EFMI still has the native runtime of before EFMR: its Mods and options move to EFMR first.
fn is_moving(game_id: &str) -> bool {
    let has_runtime = |mods: PathBuf| mods.parent().is_some_and(endfield::service::has_legacy_runtime);
    game_id == ENDFIELD && settings::game_paths(game_id).folder_mods.is_some_and(has_runtime)
}

/// The libraries of a game that still have to be sorted, unless that has to wait for the next start.
fn to_sort(game_id: &str) -> Result<Vec<PathBuf>> {
    if !library_of(game_id).folders_decide() || is_moving(game_id) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for root in roots_of(game_id) {
        if tried().contains(&root) {
            continue;
        }
        if is_interrupted(&root) || (!shelves::is_sorted(&root) && has_folders(&root)?) {
            found.push(root);
        }
    }
    Ok(found)
}

/// False when the game was started in the meantime.
fn sort_root(game_id: &str, root: &Path, roster: &[String]) -> Result<bool> {
    let found: Option<Found> = if is_interrupted(root) { None } else { Some(script_paths::scan(root, root)?) };
    if is_running(game_id)? {
        return Ok(false);
    }
    let is_item = |name: &str| catalog::mapping_entry(name, game_id).is_some();
    if let Some(sorted) = shelf_migration::sort_library(root, Sorting { game_id, roster, is_item: &is_item, found })? {
        info!(
            "[Library] {game_id}: sorted {} folders into tabs, removed {} empty ones: {}",
            sorted.items,
            sorted.removed.len(),
            root.display()
        );
    }
    Ok(true)
}

fn sort(game_id: &str) -> Result<()> {
    let roster = catalog::default_characters(game_id);
    for root in to_sort(game_id)? {
        if is_running(game_id)? {
            break;
        }
        tried().insert(root.clone());
        match sort_root(game_id, &root, &roster) {
            Ok(true) => {}
            Ok(false) => break,
            // A folder that is in use now is left for the next start.
            Err(error) => warn!(
                "[Library] {game_id}: the library keeps its older layout until the next start: {}: {error:#}",
                root.display()
            ),
        }
    }
    match settings::mods_path(game_id) {
        Some(mods_path) => hidden::forget_groups(&mods_path, game_id),
        None => Ok(()),
    }
}

thread_local! {
    static SORTS: Cell<bool> = const { Cell::new(false) };
}

/// How many sortings are waiting or at work.
static WORKING: Mutex<usize> = Mutex::new(0);
static DONE: Condvar = Condvar::new();

fn working() -> MutexGuard<'static, usize> {
    WORKING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ends a sorting also when it panics, so that nobody waits for ever.
struct Working;

impl Drop for Working {
    fn drop(&mut self) {
        *working() -= 1;
        DONE.notify_all();
    }
}

/// Waits while folders are moving. Everything that reads or changes a library comes through here.
/// The sorting itself does not wait, nor does a thread that keeps the database from it.
pub fn settled() {
    if SORTS.get() || store::is_leased() {
        return;
    }
    let working = working();
    drop(DONE.wait_while(working, |working| *working > 0).unwrap_or_else(PoisonError::into_inner));
}

/// Sorts what has to be sorted on a thread of its own, one game after the other. Whoever asks for a
/// library waits from now on.
fn sort_all(game_ids: Vec<String>, before: impl FnOnce() + Send + 'static) {
    static ONE_BY_ONE: Mutex<()> = Mutex::new(());
    *working() += 1;
    let done = Working;
    task::detach("library-sort", move || {
        let _done = done;
        let _turn = ONE_BY_ONE.lock().unwrap_or_else(PoisonError::into_inner);
        SORTS.set(true);
        before();
        let is_waiting = |game_id: &String| {
            to_sort(game_id).map(|roots| !roots.is_empty()).unwrap_or_else(|error| {
                warn!("[Library] {game_id}: the library could not be checked: {error:#}");
                false
            })
        };
        let waiting: Vec<String> = game_ids.into_iter().filter(is_waiting).collect();
        if waiting.is_empty() {
            return;
        }
        let spec = JobSpec::new("library-sort", "downloads.jobs.kinds.librarySort");
        let sorted = jobs::track(spec, |job| {
            for (index, game_id) in waiting.iter().enumerate() {
                job.progress(JobProgress::default().of(index as u64, waiting.len() as u64));
                sort(game_id)?;
            }
            Ok(())
        });
        if let Err(error) = sorted {
            warn!("[Library] the libraries could not be sorted: {error:#}");
        }
    });
}

/// Gives a library without any folder its tabs and the game's characters.
fn prepare_empty(mods_path: &Path, game_id: &str) -> Result<()> {
    if shelves::is_sorted(mods_path) || has_folders(mods_path)? || is_interrupted(mods_path) {
        return Ok(());
    }
    shelves::create_tabs(mods_path, &catalog::default_characters(game_id))?;
    shelves::write_marker(mods_path, None)?;
    directories::ensure_default_character_folders(mods_path, game_id)?;
    Ok(())
}

/// Prepares and sorts the libraries of all games, the current one first, while the program goes on.
/// Call it once when every loader is registered, before anything reads a library.
pub fn initialize() {
    let active = settings::active_game_id();
    let mut games = config::read(|config| config.games().iter().map(|game| game.id()).collect::<Vec<_>>());
    games.sort_by_key(|game_id| *game_id != active);
    let all = games.clone();
    sort_all(games, move || {
        for game_id in all.iter().filter(|game_id| library_of(game_id).folders_decide()) {
            let Some(root) = settings::mods_path(game_id).filter(|root| root.exists()) else { continue };
            if let Err(error) = prepare_empty(&root, game_id) {
                warn!("[Library] {game_id}: the tabs could not be made: {error:#}");
            }
        }
    });
}

/// Gets the library of a game ready to be shown.
pub fn open(mods_path: &Path, game_id: &str) -> Result<()> {
    if !library_of(game_id).folders_decide() {
        return Ok(());
    }
    settled();
    if !shelves::is_sorted(mods_path) {
        sort_all(vec![game_id.to_owned()], || ());
        settled();
        prepare_empty(mods_path, game_id)?;
    }
    file_former_places(game_id);
    Ok(())
}

/// Puts the folders the user had filed by hand, when that was a preference of the page, where they
/// were shown. Once.
fn file_former_places(game_id: &str) {
    let key = categories::former_places_key(game_id);
    let Some(saved) = prefs::json::<Map<String, Value>>(&key) else { return };
    prefs::remove(&key);
    for (name, place) in categories::former_places(&saved) {
        if let Err(error) = editing::place_character(game_id, &name, &place) {
            warn!("[Library] {name} stays where it is: {error:#}");
        }
    }
}
