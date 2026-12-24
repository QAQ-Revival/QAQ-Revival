//! Downloads of MEGA shares, `mega-downloads.json`.
//!
//! Each running download has a worker process, `QAQRMegaWorker.exe`. It gets one line of JSON with
//! the share and the folder, then a line for each pause, resume or cancel, and answers with a line
//! per state. It keeps its place in the folder, so a stopped download goes on where it was. The
//! share holds the key and never appears in a command line, an event or a log.

use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Write},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, Instant},
};

use super::links::{parse_mega_link, unlock_mega_link};
use crate::{
    json_store,
    market::{
        download_task::{Cleared, DownloadAction, DownloadStatus, DownloadTask, Provider, now, read_records},
        lenient,
        post_links::{self, shown_text},
        sites::post::MegaKind,
    },
    mods::source_links::public_page,
    prelude::*,
};

const RUNNING_LIMIT: usize = 2;
const PROGRESS_SAVE: Duration = Duration::from_secs(10);
/// A worker that says nothing for this long is stuck.
const SILENCE: Duration = Duration::from_secs(180);
/// How long a canceled worker may take to put its files in order.
const FAREWELL: Duration = Duration::from_secs(15);
const LINE_LIMIT: u64 = 1024 * 1024;

/// A share picked for download: by the token of a post, or as text the user entered.
#[derive(Clone, Debug, Default)]
pub struct MegaPick {
    pub token: String,
    pub url: String,
    /// For a share without its key in the link.
    pub key: String,
    pub password: String,
}

#[derive(Clone, Debug, Default)]
pub struct MegaRequest {
    pub links: Vec<MegaPick>,
    /// Shown in the list.
    pub name: String,
}

/// A worker that was started.
pub struct Worker {
    pub input: Box<dyn Write + Send>,
    /// Ends when the worker does.
    pub output: Box<dyn Read + Send>,
    pub kill: Box<dyn Fn() + Send + Sync>,
}

/// The outside of the manager, replaced by tests.
pub trait Host: Send + Sync + 'static {
    fn has_worker(&self) -> bool;
    fn start_worker(&self) -> Result<Worker>;
    /// The download folder, ready to be written to.
    fn cache_dir(&self) -> Result<PathBuf>;
    fn remove(&self, folder: &Path) -> Result<()>;
    fn changed(&self, task: DownloadTask);
}

/// A task as it is stored. The Electron manager reads and writes the same records.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    task_id: String,
    url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    source_url: String,
    name: String,
    provider: Provider,
    directory: PathBuf,
    status: DownloadStatus,
    percent: f64,
    #[serde(deserialize_with = "lenient::number")]
    downloaded: u64,
    #[serde(deserialize_with = "lenient::number")]
    total: u64,
    speed: f64,
    current_file: String,
    #[serde(deserialize_with = "lenient::number")]
    files_completed: u64,
    #[serde(deserialize_with = "lenient::number")]
    files_total: u64,
    #[serde(deserialize_with = "lenient::number")]
    files_scanned: u64,
    error: String,
    #[serde(deserialize_with = "lenient::text")]
    code: String,
    created_at: i64,
    updated_at: i64,
    #[serde(flatten)]
    others: Map<String, Value>,
}

impl Record {
    fn view(&self) -> DownloadTask {
        DownloadTask {
            task_id: self.task_id.clone(),
            provider: Provider::Mega,
            name: shown_text(&self.name),
            status: self.status,
            downloaded: self.downloaded,
            total: self.total,
            percent: self.percent,
            speed: self.speed,
            path: Some(self.directory.clone()),
            can_import: self.status == DownloadStatus::Completed,
            error: shown_text(&self.error),
            current_file: shown_text(&self.current_file),
            files_completed: self.files_completed,
            files_total: self.files_total,
            files_scanned: self.files_scanned,
            created_at: self.created_at,
            updated_at: self.updated_at,
            ..Default::default()
        }
    }

    fn restore(mut self) -> Option<Self> {
        if !self.task_id.starts_with("mega:") || !self.directory.is_absolute() {
            return None;
        }
        if self.status.is_running() {
            self.status = DownloadStatus::Paused;
        }
        Some(self)
    }

    /// The folder is one this manager made for the task, `MEGA\<id>`. Only such a folder is ever deleted.
    fn owns_folder(&self) -> bool {
        let named = |folder: Option<&Path>| folder.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
        let id = self.task_id.strip_prefix("mega:").filter(|id| !id.is_empty()).map(str::to_owned);
        id.is_some()
            && named(Some(&self.directory)) == id
            && named(self.directory.parent()).is_some_and(|name| name.eq_ignore_ascii_case("mega"))
    }

    /// Takes over what the worker said.
    fn apply(&mut self, message: &Value, status: DownloadStatus) {
        self.status = status;
        let count = |name: &str, value: &mut u64| {
            if !message[name].is_null() {
                *value = lenient::as_count(&message[name]);
            }
        };
        count("downloaded", &mut self.downloaded);
        count("total", &mut self.total);
        count("filesCompleted", &mut self.files_completed);
        count("filesTotal", &mut self.files_total);
        count("filesScanned", &mut self.files_scanned);
        for (name, value) in [("percent", &mut self.percent), ("speed", &mut self.speed)] {
            if let Some(number) = message[name].as_f64() {
                *value = number;
            }
        }
        for (name, value) in
            [("currentFile", &mut self.current_file), ("error", &mut self.error), ("code", &mut self.code)]
        {
            if !message[name].is_null() {
                *value = lenient::as_text(&message[name]);
            }
        }
    }
}

struct Running {
    input: Mutex<Box<dyn Write + Send>>,
    kill: Box<dyn Fn() + Send + Sync>,
    canceled: Mutex<Option<Instant>>,
}

impl Running {
    /// Fails silently: a worker that closed its input is about to end, which is noticed elsewhere.
    fn say(&self, message: &Value) {
        let mut input = self.input.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(input, "{message}").and_then(|()| input.flush());
    }

    fn control(&self, action: &str) {
        if action == "cancel" {
            self.canceled.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(Instant::now);
        }
        self.say(&json!({ "action": action }));
    }

    fn is_overdue(&self) -> bool {
        self.canceled.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|since| since.elapsed() >= FAREWELL)
    }
}

struct State {
    tasks: Vec<Record>,
    running: HashMap<String, Arc<Running>>,
    /// Tasks taken off the list whose worker has not ended yet.
    leaving: HashSet<String>,
    broken: Option<String>,
    stopping: bool,
    progress_saved: Instant,
}

struct Inner<H> {
    host: H,
    file: PathBuf,
    state: Mutex<State>,
    /// A worker ended.
    ended: Condvar,
    writing: Mutex<()>,
}

pub struct MegaDownloads<H: Host>(Arc<Inner<H>>);

impl<H: Host> Clone for MegaDownloads<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<H: Host> MegaDownloads<H> {
    pub fn new(profile: &Path, host: H) -> Self {
        let file = profile.join("mega-downloads.json");
        let (tasks, broken) = match read_records::<Record>(&file) {
            Ok(records) => (records.into_iter().filter_map(Record::restore).collect(), None),
            Err(error) => {
                error!("MEGA downloads: {error:#}");
                (Vec::new(), Some(t!("backend.megaTaskManager.storageReadFailed", path = file.display())))
            }
        };
        let state = State {
            tasks,
            running: HashMap::new(),
            leaving: HashSet::new(),
            broken,
            stopping: false,
            progress_saved: Instant::now(),
        };
        Self(Arc::new(Inner {
            host,
            file,
            state: Mutex::new(state),
            ended: Condvar::new(),
            writing: Mutex::new(()),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn usable(&self) -> Result<MutexGuard<'_, State>> {
        let state = self.state();
        match &state.broken {
            Some(message) => bail!(message.clone()),
            None => Ok(state),
        }
    }

    fn save(&self) -> Result<()> {
        let _writing = self.0.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let text = {
            let mut state = self.usable()?;
            state.progress_saved = Instant::now();
            serde_json::to_string(&state.tasks)?
        };
        json_store::write_text(&self.0.file, &text)
    }

    fn save_in_background(&self) {
        if let Err(error) = self.save() {
            error!("MEGA downloads were not saved: {error:#}");
        }
    }

    /// Changes a task and tells about it, unless it is leaving the list or the program ends.
    fn change(&self, task_id: &str, change: impl FnOnce(&mut Record)) {
        let view = {
            let mut state = self.state();
            if state.stopping || state.leaving.contains(task_id) {
                return;
            }
            let Some(record) = state.tasks.iter_mut().find(|record| record.task_id == task_id) else { return };
            change(record);
            record.updated_at = now();
            record.view()
        };
        self.0.host.changed(view);
    }

    fn record(&self, task_id: &str) -> Result<Record> {
        match self.state().tasks.iter().find(|record| record.task_id == task_id) {
            Some(record) => Ok(record.clone()),
            None => bail!(t!("backend.megaTaskManager.taskMissing")),
        }
    }

    /// Starts waiting tasks while there is room.
    fn pump(&self) {
        loop {
            let (task_id, worker) = {
                let mut state = self.state();
                if state.stopping || state.running.len() >= RUNNING_LIMIT {
                    return;
                }
                let waits = |record: &&Record| {
                    record.status == DownloadStatus::Queued && !state.running.contains_key(&record.task_id)
                };
                let Some(record) = state.tasks.iter().find(waits).cloned() else { return };
                let started = std::fs::create_dir_all(&record.directory).map_err(Error::from);
                match started.and_then(|()| self.0.host.start_worker()) {
                    Ok(Worker { input, output, kill }) => {
                        let running =
                            Arc::new(Running { input: Mutex::new(input), kill, canceled: Mutex::new(None) });
                        state.running.insert(record.task_id.clone(), running.clone());
                        (record.task_id, Ok((record.url, record.directory, running, output)))
                    }
                    Err(error) => (record.task_id, Err(error)),
                }
            };
            match worker {
                Ok((url, directory, running, output)) => {
                    self.change(&task_id, |record| {
                        record.status = DownloadStatus::Checking;
                        record.error.clear();
                        record.code.clear();
                    });
                    self.save_in_background();
                    running.say(&json!({ "url": url, "directory": directory }));
                    let manager = self.clone();
                    task::detach("mega download", move || manager.follow(&task_id, &running, output));
                }
                Err(error) => {
                    self.change(&task_id, |record| {
                        record.status = DownloadStatus::Error;
                        record.error = error.to_string();
                    });
                    self.save_in_background();
                }
            }
        }
    }

    /// Reads what the worker says until it ends.
    fn follow(&self, task_id: &str, running: &Running, output: Box<dyn Read + Send>) {
        let (sender, lines) = mpsc::channel();
        task::detach("mega output", move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match output.by_ref().take(LINE_LIMIT).read_until(b'\n', &mut line) {
                    Ok(length) if length > 0 => {}
                    _ => break,
                }
                let complete = line.len() < LINE_LIMIT as usize || line.ends_with(b"\n");
                if sender.send(complete.then_some(line)).is_err() || !complete {
                    break;
                }
            }
        });
        let mut heard = Instant::now();
        let mut failure = None;
        loop {
            match lines.recv_timeout(Duration::from_millis(500)) {
                Ok(Some(line)) => {
                    heard = Instant::now();
                    self.hear(task_id, &line);
                }
                Ok(None) => {
                    failure = Some(t!("backend.megaTaskManager.invalidWorkerResponse"));
                    (running.kill)();
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if running.is_overdue() {
                (running.kill)();
            }
            let waits = {
                let state = self.state();
                let paused = |record: &Record| record.task_id == task_id && record.status == DownloadStatus::Paused;
                state.stopping || state.tasks.iter().any(paused)
            };
            if waits {
                heard = Instant::now();
            } else if heard.elapsed() >= SILENCE {
                failure = Some(t!("backend.megaTaskManager.workerUnresponsive"));
                (running.kill)();
                break;
            }
        }
        self.finish(task_id, failure);
    }

    fn hear(&self, task_id: &str, line: &[u8]) {
        let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
        // Anything that is not of the protocol is ignored; an unexpected end is still an error.
        let Ok(message) = serde_json::from_slice::<Value>(line) else { return };
        let status = match message["status"].as_str() {
            Some("checking") => DownloadStatus::Checking,
            Some("downloading") => DownloadStatus::Downloading,
            Some("paused") => DownloadStatus::Paused,
            Some("canceled") => DownloadStatus::Canceled,
            Some("error") => DownloadStatus::Error,
            Some("completed") => DownloadStatus::Completed,
            _ => return,
        };
        self.change(task_id, |record| {
            if record.status == DownloadStatus::Canceled {
                return;
            }
            let paused = record.status == DownloadStatus::Paused && status == DownloadStatus::Downloading;
            record.apply(&message, if paused { DownloadStatus::Paused } else { status });
        });
        let due = self.state().progress_saved.elapsed() >= PROGRESS_SAVE;
        if due || status.is_ended() || status == DownloadStatus::Paused {
            self.save_in_background();
        }
    }

    fn finish(&self, task_id: &str, failure: Option<String>) {
        let unfinished = {
            let mut state = self.state();
            state.running.remove(task_id);
            let status = state.tasks.iter().find(|record| record.task_id == task_id).map(|record| record.status);
            !state.stopping && (failure.is_some() || status.is_some_and(DownloadStatus::is_running))
        };
        if unfinished {
            self.change(task_id, |record| {
                record.status = DownloadStatus::Error;
                record.speed = 0.;
                record.error = failure.unwrap_or_else(|| t!("backend.megaTaskManager.workerExitedEarly"));
            });
            self.save_in_background();
        }
        self.state().leaving.remove(task_id);
        self.0.ended.notify_all();
        self.pump();
    }

    /// Queues the shares, each in a folder of its own. A share of the same post that is already in
    /// the list and not ended is not queued again.
    pub fn download(&self, request: &MegaRequest) -> Result<Vec<DownloadTask>> {
        drop(self.usable()?);
        ensure!(self.0.host.has_worker(), t!("backend.megaTaskManager.downloadCoreMissing"));
        ensure!((1..=50).contains(&request.links.len()), t!("backend.megaTaskManager.invalidLinkCount"));
        // Each share with the page it is from, which is nothing when several pages have it.
        let mut shares: Vec<(String, Option<String>)> = Vec::new();
        for pick in &request.links {
            let shared = if pick.token.is_empty() { None } else { post_links::resolve(&pick.token) };
            ensure!(pick.token.is_empty() || shared.is_some(), t!("backend.megaRevival.invalidLink"));
            let input = shared.as_ref().map_or(&pick.url, |shared| &shared.url);
            let mut link = parse_mega_link(input, &pick.key)?;
            if link.needs_password {
                link = unlock_mega_link(&link.url, &pick.password)?;
            }
            ensure!(!link.needs_key, t!("backend.megaTaskManager.decryptionKeyMissing"));
            let is_container = link.url.to_ascii_lowercase().starts_with("mega://elc");
            ensure!(
                !(link.kind == MegaKind::Encrypted && is_container),
                t!("backend.megaTaskManager.containerUnsupported")
            );
            let page = shared.and_then(|shared| public_page(&shared.source_url, None));
            match shares.iter_mut().find(|(url, _)| *url == link.url) {
                Some((_, known)) if *known != page => *known = None,
                Some(_) => {}
                None => shares.push((link.url, page)),
            }
        }
        let base = paths::resolve(self.0.host.cache_dir()?.join("MEGA"));
        std::fs::create_dir_all(&base)?;
        let name = Some(request.name.trim()).filter(|name| !name.is_empty()).map(str::to_owned);
        let name = shown_text(&name.unwrap_or_else(|| t!("backend.megaTaskManager.downloadTaskName")));
        let name: String = name.chars().take(300).collect();
        let queued: Vec<DownloadTask> = {
            let mut state = self.state();
            let queue = |(url, page): (String, Option<String>)| {
                let same = |record: &&Record| {
                    record.url == url
                        && public_page(&record.source_url, None) == page
                        && record.status.can_cancel()
                        && !state.leaving.contains(&record.task_id)
                };
                if let Some(record) = state.tasks.iter().find(same) {
                    return record.view();
                }
                let id = uuid::Uuid::new_v4().to_string();
                let record = Record {
                    task_id: format!("mega:{id}"),
                    url,
                    source_url: page.unwrap_or_default(),
                    name: name.clone(),
                    provider: Provider::Mega,
                    directory: base.join(id),
                    created_at: now(),
                    ..Default::default()
                };
                let view = record.view();
                state.tasks.push(record);
                view
            };
            shares.into_iter().map(queue).collect()
        };
        self.save()?;
        for task in &queued {
            self.0.host.changed(task.clone());
        }
        self.pump();
        Ok(queued)
    }

    pub fn control(&self, task_id: &str, action: DownloadAction) -> Result<()> {
        let record = self.record(task_id)?;
        let running = self.state().running.get(task_id).cloned();
        let tell = |action: &str| {
            if let Some(running) = &running {
                running.control(action);
            }
        };
        match action {
            DownloadAction::Pause if record.status.is_running() => {
                self.change(task_id, |record| {
                    record.status = DownloadStatus::Paused;
                    record.speed = 0.;
                });
                tell("pause");
                self.save()
            }
            DownloadAction::Resume if record.status == DownloadStatus::Paused => {
                self.change(task_id, |record| {
                    record.status =
                        if running.is_some() { DownloadStatus::Downloading } else { DownloadStatus::Queued };
                    record.error.clear();
                });
                tell("resume");
                self.pump();
                self.save()
            }
            DownloadAction::Cancel => {
                self.change(task_id, |record| {
                    record.status = DownloadStatus::Canceled;
                    record.speed = 0.;
                    record.error = t!("backend.megaTaskManager.canceledWithResume");
                });
                tell("cancel");
                self.save()
            }
            DownloadAction::Retry if matches!(record.status, DownloadStatus::Error | DownloadStatus::Canceled) => {
                ensure!(running.is_none(), t!("backend.megaTaskManager.workerStopping"));
                self.change(task_id, |record| {
                    record.status = DownloadStatus::Queued;
                    record.error.clear();
                    record.code.clear();
                });
                self.pump();
                self.save()
            }
            _ => bail!(t!("backend.archiveDownloads.operationUnavailable")),
        }
    }

    /// The folders of other tasks, which must stay when this one's is deleted.
    fn protected_folders(&self, without: &HashSet<&str>) -> HashSet<String> {
        let state = self.state();
        let others = state.tasks.iter().filter(|record| !without.contains(record.task_id.as_str()));
        others.map(|record| paths::comparable(&record.directory)).collect()
    }

    fn remove_folder_of(&self, record: &Record, protected: &HashSet<String>) -> Result<()> {
        if record.owns_folder() && !protected.contains(&paths::comparable(&record.directory)) && record.directory.exists()
        {
            self.0.host.remove(&paths::resolve(&record.directory))?;
        }
        Ok(())
    }

    /// Takes a task off the list. Its folder stays unless `delete_files` is set; when that cannot
    /// be deleted the task stays too.
    pub fn delete(&self, task_id: &str, delete_files: bool) -> Result<()> {
        let record = self.record(task_id)?;
        let running = {
            let mut state = self.state();
            let running = state.running.get(task_id).cloned();
            if running.is_some() {
                state.leaving.insert(task_id.to_owned());
            }
            running
        };
        if let Some(running) = &running {
            running.control("cancel");
        }
        if delete_files {
            if running.is_some() {
                let wait = self.0.ended.wait_timeout_while(self.state(), FAREWELL * 2, |state| {
                    state.running.contains_key(task_id)
                });
                drop(wait);
            }
            if let Err(error) = self.remove_folder_of(&record, &self.protected_folders(&HashSet::from([task_id]))) {
                self.state().leaving.remove(task_id);
                if record.status.is_running() {
                    self.change(task_id, |record| {
                        record.status = DownloadStatus::Canceled;
                        record.speed = 0.;
                        record.error.clear();
                    });
                    self.save_in_background();
                }
                return Err(error);
            }
        }
        self.state().tasks.retain(|record| record.task_id != task_id);
        self.save()
    }

    /// Takes every ended task off the list.
    pub fn clear(&self, delete_files: bool) -> Result<Cleared> {
        let targets: Vec<Record> = {
            let state = self.usable()?;
            let ended =
                |record: &&Record| record.status.is_ended() && !state.running.contains_key(&record.task_id);
            state.tasks.iter().filter(ended).cloned().collect()
        };
        let mut cleared = Cleared::default();
        let protected = self.protected_folders(&targets.iter().map(|record| record.task_id.as_str()).collect());
        for record in targets {
            match if delete_files { self.remove_folder_of(&record, &protected) } else { Ok(()) } {
                Ok(()) => cleared.removed.push(record.task_id),
                Err(error) => cleared.failed.push((record.task_id, error.to_string())),
            }
        }
        if !cleared.removed.is_empty() {
            self.state().tasks.retain(|record| !cleared.removed.contains(&record.task_id));
            self.save()?;
        }
        Ok(cleared)
    }

    pub fn tasks(&self) -> Result<Vec<DownloadTask>> {
        let state = self.usable()?;
        let shown = state.tasks.iter().filter(|record| !state.leaving.contains(&record.task_id));
        Ok(shown.map(Record::view).collect())
    }

    /// The folder of a download, finished or not.
    pub fn folder(&self, task_id: &str) -> Result<PathBuf> {
        match self.record(task_id).ok().filter(|record| record.directory.exists()) {
            Some(record) => Ok(record.directory),
            None => bail!(t!("backend.megaTaskManager.downloadDirectoryMissing")),
        }
    }

    /// What the import scan gets for a finished download.
    pub fn import_paths(&self, task_id: &str) -> Result<Vec<PathBuf>> {
        let record = self.record(task_id).ok().filter(|record| record.status == DownloadStatus::Completed);
        let Some(record) = record else { bail!(t!("backend.megaTaskManager.waitForDownload")) };
        ensure!(record.directory.exists(), t!("backend.archiveDownloads.downloadedFileMissing"));
        check_tree(&record.directory, 0, &mut 0)?;
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&record.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if !is_worker_file(&name.to_string_lossy()) {
                files.push(entry.path());
            }
        }
        ensure!(!files.is_empty(), t!("backend.megaTaskManager.importableFilesMissing"));
        // A loose Mod stays whole, with its scripts, textures and buffers.
        let is_loose = |file: &PathBuf| {
            let extension = file.extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase());
            extension.is_some_and(|extension| ["ini", "buf", "ib", "vb", "dds"].contains(&extension.as_str()))
        };
        Ok(if files.iter().any(is_loose) { vec![record.directory] } else { files })
    }

    /// The page a finished download came from, for its folder and for everything in it: an import
    /// may take the whole folder, an archive or a Mod further down.
    pub fn source_url_for(&self, file: &Path) -> Option<String> {
        let state = self.state();
        let mut owners = state.tasks.iter().filter(|record| paths::is_inside(file, &record.directory));
        let record = owners.next()?;
        if owners.next().is_some()
            || record.status != DownloadStatus::Completed
            || !record.owns_folder()
            || state.leaving.contains(&record.task_id)
        {
            return None;
        }
        let page = public_page(&record.source_url, None)?;
        let mut current = paths::resolve(&record.directory);
        let below = paths::resolve(file).components().skip(current.components().count()).map(|part| part.as_os_str().to_owned()).collect::<Vec<_>>();
        if !std::fs::symlink_metadata(&current).ok()?.is_dir() {
            return None;
        }
        for part in below {
            if is_worker_file(&part.to_string_lossy()) {
                return None;
            }
            current.push(part);
            if std::fs::symlink_metadata(&current).ok()?.is_symlink() {
                return None;
            }
        }
        Some(page)
    }

    /// The folders the list still names.
    pub fn referenced_paths(&self) -> Result<Vec<PathBuf>> {
        Ok(self.usable()?.tasks.iter().map(|record| record.directory.clone()).collect())
    }

    pub fn is_busy(&self) -> bool {
        let state = self.state();
        !state.running.is_empty() || !state.leaving.is_empty()
    }

    /// Stops the workers and saves the list with everything unfinished paused.
    pub fn shutdown(&self) {
        let running: Vec<_> = {
            let mut state = self.state();
            if std::mem::replace(&mut state.stopping, true) {
                return;
            }
            let leaving = std::mem::take(&mut state.leaving);
            state.tasks.retain(|record| !leaving.contains(&record.task_id));
            for record in &mut state.tasks {
                if record.status.is_running() {
                    record.status = DownloadStatus::Paused;
                    record.speed = 0.;
                }
            }
            state.running.values().cloned().collect()
        };
        for running in running {
            running.control("cancel");
        }
        if self.state().broken.is_none() {
            self.save_in_background();
        }
    }
}

/// What the worker keeps for itself beside the files.
fn is_worker_file(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(".resume-") || name.ends_with(".part") || name.ends_with(".tmp")
}

/// Refuses a folder with links, which could lead anywhere, and one too large to scan.
fn check_tree(folder: &Path, depth: u32, count: &mut u32) -> Result<()> {
    *count += 1;
    ensure!(depth <= 40 && *count <= 20_000, t!("backend.megaTaskManager.downloadDirectoryTooLarge"));
    let info = std::fs::symlink_metadata(folder)?;
    ensure!(!info.is_symlink(), t!("backend.megaTaskManager.downloadDirectoryLinked"));
    if info.is_dir() {
        for entry in std::fs::read_dir(folder)? {
            check_tree(&entry?.path(), depth + 1, count)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::sites::{definitions::Source, post::{MegaShare, Post}};
    use std::io::{PipeWriter, pipe};

    /// A worker the test speaks for.
    struct Child {
        requests: BufReader<Box<dyn Read + Send>>,
        output: Arc<Mutex<Option<PipeWriter>>>,
    }

    impl Child {
        fn request(&mut self) -> Value {
            let mut line = String::new();
            self.requests.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        }
        fn say(&self, message: Value) {
            writeln!(self.output.lock().unwrap().as_mut().unwrap(), "{message}").unwrap();
        }
        fn exit(&self) {
            self.output.lock().unwrap().take();
        }
    }

    struct Fake {
        folder: PathBuf,
        children: mpsc::Sender<Child>,
        locked: Mutex<Option<PathBuf>>,
        events: Mutex<Vec<DownloadTask>>,
    }

    impl Host for Arc<Fake> {
        fn has_worker(&self) -> bool {
            true
        }
        fn start_worker(&self) -> Result<Worker> {
            let ((requests, input), (output, answers)) = (pipe()?, pipe()?);
            let answers = Arc::new(Mutex::new(Some(answers)));
            let child = Child { requests: BufReader::new(Box::new(requests)), output: answers.clone() };
            self.children.send(child).unwrap();
            let kill = Box::new(move || drop(answers.lock().unwrap().take()));
            Ok(Worker { input: Box::new(input), output: Box::new(output), kill })
        }
        fn cache_dir(&self) -> Result<PathBuf> {
            Ok(self.folder.clone())
        }
        fn remove(&self, folder: &Path) -> Result<()> {
            ensure!(self.locked.lock().unwrap().as_deref() != Some(folder), "directory busy");
            Ok(std::fs::remove_dir_all(folder)?)
        }
        fn changed(&self, task: DownloadTask) {
            self.events.lock().unwrap().push(task);
        }
    }

    struct Fixture {
        manager: MegaDownloads<Arc<Fake>>,
        fake: Arc<Fake>,
        children: mpsc::Receiver<Child>,
        profile: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let profile = tempfile::tempdir().unwrap();
        let (sender, children) = mpsc::channel();
        let folder = profile.path().join("downloads");
        let fake =
            Arc::new(Fake { folder, children: sender, locked: Mutex::default(), events: Mutex::default() });
        Fixture { manager: MegaDownloads::new(profile.path(), fake.clone()), fake, children, profile }
    }

    fn file() -> String {
        format!("https://mega.nz/file/AbcdEF12#{}", "a".repeat(43))
    }
    fn folder() -> String {
        format!("https://mega.nz/folder/BbcdEF12#{}", "b".repeat(22))
    }

    impl Fixture {
        fn download(&self, links: &[String]) -> Result<Vec<DownloadTask>> {
            let links = links.iter().map(|url| MegaPick { url: url.clone(), ..Default::default() }).collect();
            self.manager.download(&MegaRequest { links, name: "模组测试".into() })
        }
        fn child(&self) -> Child {
            self.children.recv_timeout(Duration::from_secs(5)).unwrap()
        }
        fn wait(&self, what: impl Fn(&Self) -> bool) {
            for _ in 0..1000 {
                if what(self) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("never happened: {:?}", self.manager.tasks());
        }
        fn status(&self, id: &str) -> Option<DownloadStatus> {
            self.manager.tasks().unwrap().iter().find(|task| task.task_id == id).map(|task| task.status)
        }
        fn complete(&self, id: &str, child: &Child) {
            child.say(json!({ "status": "completed", "percent": 100 }));
            child.exit();
            self.wait(|f| f.status(id) == Some(DownloadStatus::Completed) && !f.manager.state().running.contains_key(id));
        }
        fn restarted(&self) -> MegaDownloads<Arc<Fake>> {
            MegaDownloads::new(self.profile.path(), self.fake.clone())
        }
    }

    #[test]
    fn a_share_is_queued_once_and_its_worker_follows_the_controls() {
        let f = fixture();
        let tasks = f.download(&[file(), file(), folder()]).unwrap();
        assert_eq!(tasks.len(), 2);
        let (mut child, _other) = (f.child(), f.child());
        let request = child.request();
        assert_eq!(request["url"], file());
        assert_eq!(request["directory"], json!(tasks[0].path));
        assert!(tasks[0].path.as_ref().unwrap().starts_with(f.fake.folder.join("MEGA")));
        let id = &tasks[0].task_id;
        child.say(json!({ "status": "downloading", "downloaded": 500, "total": 1000, "percent": 50 }));
        f.wait(|f| f.manager.tasks().unwrap()[0].percent == 50.);
        f.manager.control(id, DownloadAction::Pause).unwrap();
        assert_eq!(child.request(), json!({ "action": "pause" }));
        child.say(json!({ "status": "downloading", "percent": 60 }));
        f.wait(|f| f.manager.tasks().unwrap()[0].percent == 60.);
        assert_eq!(f.status(id), Some(DownloadStatus::Paused));
        f.manager.control(id, DownloadAction::Resume).unwrap();
        assert_eq!(child.request(), json!({ "action": "resume" }));
        assert_eq!(f.restarted().tasks().unwrap()[0].status, DownloadStatus::Paused);
        f.complete(id, &child);
        let shown = format!("{:?}{:?}", f.manager.tasks(), f.fake.events.lock().unwrap());
        assert!(!shown.contains("mega.nz") && !shown.contains("AbcdEF12"));
        assert!(f.download(&["https://mega.nz/file/AbcdEF12".into()]).unwrap_err().to_string().contains("缺少"));
        f.manager.shutdown();
    }

    #[test]
    fn a_worker_that_ends_early_leaves_a_task_that_can_be_repeated() {
        let f = fixture();
        let id = f.download(&[file()]).unwrap().remove(0).task_id;
        f.child().exit();
        f.wait(|f| f.status(&id) == Some(DownloadStatus::Error) && !f.manager.is_busy());
        f.manager.control(&id, DownloadAction::Retry).unwrap();
        let child = f.child();
        f.complete(&id, &child);
    }

    #[test]
    fn a_damaged_list_is_left_alone() {
        let f = fixture();
        let state = f.profile.path().join("mega-downloads.json");
        std::fs::write(&state, "broken").unwrap();
        let manager = f.restarted();
        assert!(manager.tasks().unwrap_err().to_string().contains("原文件已保留"));
        assert!(manager.download(&MegaRequest::default()).is_err());
        manager.shutdown();
        assert_eq!(std::fs::read_to_string(state).unwrap(), "broken");
    }

    #[test]
    fn an_import_gets_archives_or_a_whole_loose_mod() {
        let f = fixture();
        let task = f.download(&[folder()]).unwrap().remove(0);
        let child = f.child();
        assert!(f.manager.import_paths(&task.task_id).is_err());
        let folder = task.path.unwrap();
        for name in ["mod.zip", ".resume-test.json", "partial.zip.part"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        f.complete(&task.task_id, &child);
        assert_eq!(f.manager.import_paths(&task.task_id).unwrap(), [folder.join("mod.zip")]);
        std::fs::write(folder.join("mod.ini"), "[TextureOverride]").unwrap();
        assert_eq!(f.manager.import_paths(&task.task_id).unwrap(), [folder]);
    }

    #[test]
    fn deleting_waits_for_the_worker_and_keeps_a_task_whose_folder_is_in_use() {
        let f = fixture();
        let tasks = f.download(&[file(), folder()]).unwrap();
        let (one, two) = (&tasks[0], &tasks[1]);
        let (first, mut second) = (f.child(), f.child());
        f.complete(&one.task_id, &first);
        let folder = |task: &DownloadTask| task.path.clone().unwrap();
        *f.fake.locked.lock().unwrap() = Some(paths::resolve(folder(one)));
        assert!(f.manager.delete(&one.task_id, true).is_err());
        assert!(f.manager.clear(true).unwrap().failed[0].1.contains("busy"));
        *f.fake.locked.lock().unwrap() = None;
        f.manager.delete(&one.task_id, true).unwrap();
        assert!(!folder(one).exists());

        second.request();
        std::thread::scope(|scope| {
            let manager = f.manager.clone();
            let delete = scope.spawn(move || manager.delete(&two.task_id, true));
            assert_eq!(second.request(), json!({ "action": "cancel" }));
            assert!(folder(two).exists() && f.manager.tasks().unwrap().is_empty());
            second.exit();
            delete.join().unwrap().unwrap();
        });
        assert!(!folder(two).exists());
    }

    #[test]
    fn a_task_deleted_without_its_files_stays_deleted_when_the_program_ends() {
        let f = fixture();
        let task = f.download(&[file()]).unwrap().remove(0);
        let _child = f.child();
        let kept = task.path.unwrap().join("keep.txt");
        std::fs::write(&kept, "data").unwrap();
        f.manager.delete(&task.task_id, false).unwrap();
        f.manager.shutdown();
        assert!(f.restarted().tasks().unwrap().is_empty());
        assert!(kept.exists());
    }

    #[test]
    fn a_finished_share_names_the_post_it_came_from() {
        let f = fixture();
        let shared = |page: &str| {
            let mut post = Post::new(Source::Pawchive, "patreon", "12");
            post.url = page.into();
            post.mega_links = vec![MegaShare {
                token: String::new(),
                url: folder(),
                kind: MegaKind::Folder,
                needs_key: false,
                needs_password: false,
            }];
            let token = post_links::present(post).mega_links.remove(0).token;
            let links = vec![MegaPick { token, ..Default::default() }];
            f.manager.download(&MegaRequest { links, ..Default::default() }).unwrap().remove(0)
        };
        let page = "https://pawchive.pw/patreon/user/10/post/12";
        let (first, second) = (shared(page), shared(&format!("{page}3")));
        assert_ne!(first.task_id, second.task_id, "the same share of another post");
        let base = first.path.clone().unwrap();
        let nested = base.join("pack/nested/mod.ini");
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, "fixture").unwrap();
        assert_eq!(f.manager.source_url_for(&nested), None);
        for task in [&first, &second] {
            f.complete(&task.task_id, &f.child());
        }
        let restarted = f.restarted();
        for path in [&base, &base.join("pack"), &nested] {
            assert_eq!(restarted.source_url_for(path).as_deref(), Some(page));
        }
        assert_eq!(restarted.source_url_for(&base.join("pack/missing.zip")), None);
        assert_eq!(restarted.source_url_for(&base.with_extension("copy")), None);
        let expired = MegaPick { token: "expired".into(), ..Default::default() };
        assert!(f.manager.download(&MegaRequest { links: vec![expired], ..Default::default() }).is_err());
    }
}
