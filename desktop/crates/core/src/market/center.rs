//! The download list: attachments of posts and MEGA shares in one.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
};

use super::{
    archive_downloads::{self, ArchiveDownloads, AttachmentRequest},
    cache_sources,
    download_task::{Cleared, DOWNLOADS, DownloadAction, DownloadEvent, DownloadStatus, DownloadTask, Provider, now},
    downloads::{Control, DownloadSpec, TransferProgress, transfer},
    mega::task_manager::{self as mega, MegaDownloads, MegaRequest, Worker},
    settings,
    sites::{
        browser::BrowserDownload,
        content,
        definitions::Source,
        post::{Post, PostRef},
        sessions,
    },
};
use crate::{
    games::settings::active_game_id,
    mods::{loaders, source_links::register_source_resolver},
    prelude::*,
    system::files::move_path_to_recycle_bin,
};

struct Center {
    archive: ArchiveDownloads<System>,
    mega: MegaDownloads<System>,
}

static CENTER: LazyLock<Center> = LazyLock::new(|| Center {
    archive: ArchiveDownloads::new(paths::profile_dir(), System),
    mega: MegaDownloads::new(paths::profile_dir(), System),
});

/// When bytes began to arrive, by task. Only this run of the program counts.
static STARTED: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Mutex::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds since when the task has been downloading.
fn timed(mut task: DownloadTask) -> DownloadTask {
    let mut started = lock(&STARTED);
    match task.status {
        DownloadStatus::Downloading => {
            started.entry(task.task_id.clone()).or_insert_with(now);
        }
        DownloadStatus::Paused => {}
        _ => {
            started.remove(&task.task_id);
        }
    }
    task.started_at = started.get(&task.task_id).copied();
    task
}

fn announce(task: DownloadTask) {
    DOWNLOADS.emit(DownloadEvent::Changed(Box::new(timed(task))));
}

/// The managers' way to the rest of the program.
struct System;

impl archive_downloads::Host for System {
    fn post(&self, source: Source, post: &PostRef) -> Result<Post> {
        content::get_post(source, post)
    }
    fn transfer(
        &self,
        source: Source,
        spec: &DownloadSpec,
        control: &Control,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> Result<PathBuf> {
        // The archives serve everyone; a site gives its files to its own session.
        let client = if source.is_archive() { None } else { Some(sessions::client(source)?) };
        transfer(spec, &settings::ensure_cache_dir()?, client.as_ref(), control, progress)
    }
    fn partial_path(&self, spec: &DownloadSpec) -> PathBuf {
        spec.path_in(&settings::cache_dir())
    }
    fn cache_dir(&self) -> Result<PathBuf> {
        settings::ensure_cache_dir()
    }
    fn remove(&self, path: &Path) -> Result<()> {
        move_path_to_recycle_bin(path, "delete downloaded file")
    }
    fn changed(&self, task: DownloadTask) {
        announce(task);
    }
}

fn worker_file() -> PathBuf {
    let name = "mega-worker/QAQRMegaWorker.exe";
    match paths::repository() {
        Some(repository) => repository.join("app/resources").join(name),
        None => paths::resources_dir().join(name),
    }
}

impl mega::Host for System {
    fn has_worker(&self) -> bool {
        worker_file().is_file()
    }
    fn start_worker(&self) -> Result<Worker> {
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let program = worker_file();
        let mut command = Command::new(&program);
        if let Some(folder) = program.parent() {
            command.current_dir(folder);
        }
        // What it writes to the error stream may contain a share's key, so nobody reads it.
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().with_context(|| program.display().to_string())?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            bail!(t!("backend.megaTaskManager.workerExitedEarly"));
        };
        let child = Mutex::new(child);
        Ok(Worker {
            input: Box::new(input),
            output: Box::new(output),
            kill: Box::new(move || {
                if let Err(error) = lock(&child).kill() {
                    warn!("the MEGA worker did not stop: {error}");
                }
            }),
        })
    }
    fn cache_dir(&self) -> Result<PathBuf> {
        settings::ensure_cache_dir()
    }
    fn remove(&self, folder: &Path) -> Result<()> {
        move_path_to_recycle_bin(folder, "delete mega download")
    }
    fn changed(&self, task: DownloadTask) {
        announce(task);
    }
}

fn provider(task_id: &str) -> Provider {
    if task_id.starts_with("mega:") { Provider::Mega } else { Provider::Archive }
}

/// Reads the saved lists and lets installs find the page of a downloaded file. Call it once at start.
pub fn initialize() {
    register_source_resolver(|file| CENTER.archive.source_url_for(file)).forget();
    register_source_resolver(|file| CENTER.mega.source_url_for(file)).forget();
    register_source_resolver(cache_sources::source_url_for).forget();
}

/// Stops what runs and saves the lists. Call it once before the program ends.
pub fn shutdown() {
    CENTER.archive.shutdown();
    CENTER.mega.shutdown();
}

/// The list as it is now.
#[derive(Clone, Debug, Default)]
pub struct DownloadList {
    /// Newest first.
    pub tasks: Vec<DownloadTask>,
    /// Why saved tasks are missing. Their file is left as it is and new downloads of that kind fail
    /// with the same message.
    pub errors: Vec<String>,
}

pub fn list() -> DownloadList {
    let mut list = DownloadList::default();
    for saved in [CENTER.archive.tasks(), CENTER.mega.tasks()] {
        match saved {
            Ok(tasks) => list.tasks.extend(tasks.into_iter().map(timed)),
            Err(error) => list.errors.push(error.to_string()),
        }
    }
    list.tasks.sort_by_key(|task| std::cmp::Reverse(task.created_at));
    list
}

pub fn download_attachment(request: &AttachmentRequest) -> Result<DownloadTask> {
    CENTER.archive.download(request)
}

pub fn download_mega(request: &MegaRequest) -> Result<Vec<DownloadTask>> {
    CENTER.mega.download(request)
}

/// Takes over a download the user started in the browser of a site. False when it is not a file a
/// Mod can be made of.
pub fn adopt_browser_download(
    source: Source,
    game_id: &str,
    source_url: &str,
    download: Arc<dyn BrowserDownload>,
) -> Result<bool> {
    CENTER.archive.adopt_browser_download(source, game_id, source_url, download)
}

/// Pauses, resumes, stops or repeats a download.
pub fn control(task_id: &str, action: DownloadAction) -> Result<()> {
    match provider(task_id) {
        Provider::Archive => CENTER.archive.control(task_id, action),
        Provider::Mega => CENTER.mega.control(task_id, action),
    }
}

/// Takes a task off the list and, if asked, moves its files to the recycle bin. A download that
/// still runs is stopped.
pub fn delete(task_id: &str, delete_files: bool) -> Result<()> {
    match provider(task_id) {
        Provider::Archive => CENTER.archive.delete(task_id, delete_files)?,
        Provider::Mega => CENTER.mega.delete(task_id, delete_files)?,
    }
    lock(&STARTED).remove(task_id);
    DOWNLOADS.emit(DownloadEvent::Removed(vec![task_id.to_owned()]));
    Ok(())
}

/// Takes every ended task off the list. Running and paused ones stay.
pub fn clear(delete_files: bool) -> Result<Cleared> {
    let mut cleared = Cleared::default();
    let mut problem = None;
    for result in [CENTER.archive.clear(delete_files), CENTER.mega.clear(delete_files)] {
        match result {
            Ok(part) => {
                cleared.removed.extend(part.removed);
                cleared.failed.extend(part.failed);
            }
            Err(error) => problem = Some(error),
        }
    }
    if !cleared.removed.is_empty() {
        DOWNLOADS.emit(DownloadEvent::Removed(cleared.removed.clone()));
    }
    match problem {
        Some(error) => Err(error),
        None => Ok(cleared),
    }
}

/// The file of a finished attachment, or the folder of a MEGA download.
pub fn location(task_id: &str) -> Result<PathBuf> {
    match provider(task_id) {
        Provider::Archive => CENTER.archive.finished_file(task_id),
        Provider::Mega => CENTER.mega.folder(task_id),
    }
}

/// A finished download, ready for the import scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSource {
    pub paths: Vec<PathBuf>,
    /// Empty leaves the choice to the import.
    pub loader: String,
}

/// What to scan to install a finished download, as often as wanted: after a failed import, or to
/// another loader, character or way of importing. `loader` replaces the one picked for the
/// download, an empty one leaves it to the import.
pub fn import_source(task_id: &str, loader: Option<&str>) -> Result<ImportSource> {
    let loader = match loader {
        Some(loader) => loader.to_owned(),
        None => list().tasks.into_iter().find(|task| task.task_id == task_id).map(|task| task.loader).unwrap_or_default(),
    };
    let known = || loaders::describe(&active_game_id()).iter().any(|known| known.id == loader);
    ensure!(loader.is_empty() || known(), t!("downloads.reinstall.errors.loader"));
    let paths = match provider(task_id) {
        Provider::Archive => CENTER.archive.import_paths(task_id)?,
        Provider::Mega => CENTER.mega.import_paths(task_id)?,
    };
    Ok(ImportSource { paths, loader })
}

/// What cleaning the download folder has to know.
#[derive(Clone, Debug)]
pub struct DownloadUse {
    /// Something is being fetched.
    pub busy: bool,
    /// The files and folders the lists name. Nothing when a saved list cannot be read: it could
    /// name anything in the folder.
    pub referenced: Option<Vec<PathBuf>>,
}

pub fn download_use() -> DownloadUse {
    let referenced = || {
        let mut paths = CENTER.archive.referenced_paths()?;
        paths.extend(CENTER.mega.referenced_paths()?);
        Ok::<_, Error>(paths)
    };
    DownloadUse {
        busy: CENTER.archive.is_busy() || CENTER.mega.is_busy(),
        referenced: referenced().ok(),
    }
}
