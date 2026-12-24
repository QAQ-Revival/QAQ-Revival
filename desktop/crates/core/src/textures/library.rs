//! Settings > Texture memory: scans the Mods of a game's loaders, compares the estimate with the
//! graphics card and runs backed-up conversions.
//!
//! A page names textures from the last scan. Only those the scan judged convertible, inside a
//! loader's Mod folder, are ever written.

use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

use super::{
    gpu_memory::{self, GpuMemory},
    optimize::{ConverterStatus, Item, Optimizer, Restored, RunSummary},
    scan::{self, Cache, CharacterUse, ModFolder, ModUse, Problems, Scope, Steps, Texture, Totals},
    texconv::Texconv,
};
use crate::{
    games::definitions::{ENDFIELD, LoaderDefinition, ModState, builtin_game, game_loader},
    install::mi_forks::{RuntimeBackend, runtime_backend},
    mods::loaders,
    prelude::*,
    support::jobs::{self, JobProgress, JobSpec},
};

/// How many marked textures a page gets.
const MAX_ITEMS: usize = 500;
const MAX_RANKED: usize = 12;

/// Sent for every file a conversion reaches.
pub static TEXTURES_PROGRESS: Topic<TextureProgress> = Topic::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureProgress {
    pub game_id: String,
    pub run_id: String,
    pub done: usize,
    pub total: usize,
    /// The file being converted, nothing at the end.
    pub current: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct TextureReport {
    pub scope: Scope,
    pub duration_ms: u64,
    pub totals: Totals,
    pub problems: Problems,
    /// The characters and Mods that take the most.
    pub by_character: Vec<CharacterUse>,
    pub by_mod: Vec<ModUse>,
    /// The marked textures, convertible ones first.
    pub items: Vec<Texture>,
    /// How many more marked textures there are than `items` holds.
    pub truncated: usize,
    pub gpu: Option<GpuMemory>,
    pub converter: ConverterStatus,
    pub runs: Vec<RunSummary>,
}

struct Scanned {
    roots: Vec<PathBuf>,
    textures: HashMap<PathBuf, Texture>,
}

struct Game {
    optimizer: Optimizer,
    /// Held for the length of a scan.
    cache: Mutex<Cache>,
    /// The last scan, until something changed the files.
    scanned: Mutex<Option<Arc<Scanned>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn games() -> &'static Mutex<HashMap<&'static str, Arc<Game>>> {
    static GAMES: OnceLock<Mutex<HashMap<&'static str, Arc<Game>>>> = OnceLock::new();
    GAMES.get_or_init(Mutex::default)
}

fn game(game_id: &str) -> Result<Arc<Game>> {
    let definition = builtin_game(game_id).filter(|game| !game.loaders.is_empty());
    let id = definition.with_context(|| t!("settings.textures.errors.unknownGame"))?.id;
    let game = lock(games())
        .entry(id)
        .or_insert_with(|| {
            let backups = paths::data_root().join("Manager").join("TextureBackups").join(id);
            Arc::new(Game {
                optimizer: Optimizer::new(backups, Box::new(Texconv::bundled())),
                cache: Mutex::default(),
                scanned: Mutex::default(),
            })
        })
        .clone();
    Ok(game)
}

fn is_any_busy() -> bool {
    lock(games()).values().any(|game| game.optimizer.is_busy())
}

/// The runtime EFMI has, which lies beside its Mods.
fn efmi_backend() -> Option<RuntimeBackend> {
    let mods = loaders::loader_mods_root(ENDFIELD, "efmi");
    let bytes = fs::read(mods.parent()?.join("d3d11.dll")).ok()?;
    (!bytes.is_empty()).then(|| runtime_backend(&bytes))
}

fn folders(root: &Path) -> impl Iterator<Item = (String, PathBuf)> + use<> {
    let entries = fs::read_dir(root).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    entries.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).filter(|entry| !entry.0.starts_with('.'))
}

fn is_switched_on(loader: &LoaderDefinition, name: &str, path: &Path) -> bool {
    match loader.mod_state {
        ModState::FolderPrefix { prefix } => !name.to_uppercase().starts_with(&prefix.to_uppercase()),
        ModState::MarkerFile { file, .. } => path.join(file).exists(),
    }
}

/// Every Mod of every loader the game shows, and the folders they are in.
fn game_mods(game_id: &str) -> (Vec<PathBuf>, Vec<ModFolder>) {
    let (mut roots, mut mods) = (Vec::new(), Vec::new());
    for shown in loaders::describe(game_id) {
        let Some(loader) = game_loader(game_id, &shown.id) else { continue };
        let root = loaders::loader_mods_root(game_id, loader.id);
        if root.as_os_str().is_empty() {
            continue;
        }
        for (character, path) in folders(&root) {
            mods.extend(folders(&path).map(|(name, path)| ModFolder {
                loader: loader.id.to_owned(),
                loader_label: loader.label.to_owned(),
                character: character.clone(),
                enabled: shown.enabled && is_switched_on(loader, &name, &path),
                name,
                path,
            }));
        }
        roots.push(root);
    }
    (roots, mods)
}

pub fn scan(game_id: &str, scope: Scope) -> Result<TextureReport> {
    let game = game(game_id)?;
    let backend = OnceLock::new();
    let (library, roots, gpu) = std::thread::scope(|threads| {
        let gpu = threads.spawn(gpu_memory::read);
        let (roots, mods) = game_mods(game_id);
        let library = scan::scan(&mods, scope, &mut lock(&game.cache), &|| *backend.get_or_init(efmi_backend));
        (library, roots, gpu.join().unwrap_or_default())
    });
    info!("[Textures] Scanned {game_id}: {} files in {} ms", library.textures.len(), library.duration_ms);
    let mut items: Vec<Texture> = library.textures.iter().filter(|texture| !texture.flags.is_empty()).cloned().collect();
    items.sort_by_cached_key(|texture| {
        let outcome = texture.outcome(Steps::default());
        (outcome.plan.is_none(), std::cmp::Reverse(outcome.saving), std::cmp::Reverse(texture.vram))
    });
    let truncated = items.len().saturating_sub(MAX_ITEMS);
    items.truncate(MAX_ITEMS);
    let textures = library.textures.into_iter().map(|texture| (texture.path.clone(), texture)).collect();
    *lock(&game.scanned) = Some(Arc::new(Scanned { roots, textures }));
    Ok(TextureReport {
        scope,
        duration_ms: library.duration_ms,
        totals: library.totals,
        problems: library.problems,
        by_character: library.by_character.into_iter().take(MAX_RANKED).collect(),
        by_mod: library.by_mod.into_iter().take(MAX_RANKED).collect(),
        items,
        truncated,
        gpu,
        converter: game.optimizer.status(),
        runs: game.optimizer.runs(),
    })
}

/// Converts textures of the last scan. `steps` decides again what becomes of each.
pub fn optimize(game_id: &str, files: &[PathBuf], steps: Steps) -> Result<(RunSummary, Vec<RunSummary>)> {
    ensure!(!is_any_busy(), t!("settings.textures.errors.busy"));
    let game = game(game_id)?;
    let scanned = lock(&game.scanned).clone().with_context(|| t!("settings.textures.errors.rescan"))?;
    let items = select(&scanned.textures, files, steps);
    ensure!(!items.is_empty(), t!("settings.textures.errors.nothingSelected"));
    let total = items.len();
    let stop = Arc::downgrade(&game);
    // It is in the task list, where it can also be stopped; each file it reaches is a line there.
    let spec = JobSpec::new("texture-convert", "downloads.jobs.kinds.textureConvert").on_cancel(move || {
        if let Some(game) = stop.upgrade() {
            game.optimizer.cancel();
        }
    });
    let run = jobs::track(spec, |job| {
        game.optimizer.run(&items, &scanned.roots, |run_id, done, current| {
            TEXTURES_PROGRESS.emit(TextureProgress {
                game_id: game_id.to_owned(),
                run_id: run_id.to_owned(),
                done,
                total,
                current: current.map(Path::to_path_buf),
            });
            job.progress(JobProgress::phase("downloads.jobs.phases.convert").of(done as u64, total as u64));
            if let Some(current) = current {
                job.log(current.to_string_lossy());
            }
        })
    });
    *lock(&game.scanned) = None;
    let run = run?;
    info!("[Textures] Converted {} files for {game_id} (run {})", run.replaced, run.run_id);
    Ok((run, game.optimizer.runs()))
}

/// The scanned textures a run may convert.
fn select(textures: &HashMap<PathBuf, Texture>, files: &[PathBuf], steps: Steps) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new();
    let chosen = files.iter().filter(|file| seen.insert(*file)).filter_map(|file| textures.get(file));
    chosen
        .filter_map(|texture| {
            let plan = texture.outcome(steps).plan?;
            Some(Item { path: texture.path.clone(), size: texture.size, modified: texture.modified, plan })
        })
        .collect()
}

/// Stops the conversion under way, which puts back what it changed. False when there is none.
pub fn cancel() -> bool {
    let games: Vec<_> = lock(games()).values().cloned().collect();
    games.iter().any(|game| game.optimizer.cancel())
}

/// Puts the originals of a run back. Returns the runs left.
pub fn restore(game_id: &str, run_id: &str) -> Result<(Restored, Vec<RunSummary>)> {
    ensure!(!is_any_busy(), t!("settings.textures.errors.busy"));
    let game = game(game_id)?;
    let spec = JobSpec::new("texture-restore", "downloads.jobs.kinds.textureRestore");
    let restored = jobs::track(spec, |_| game.optimizer.restore(run_id))?;
    *lock(&game.scanned) = None;
    Ok((restored, game.optimizer.runs()))
}

/// Deletes the originals of a run. Returns the runs left.
pub fn discard(game_id: &str, run_id: &str) -> Result<Vec<RunSummary>> {
    let game = game(game_id)?;
    game.optimizer.discard(run_id)?;
    Ok(game.optimizer.runs())
}
