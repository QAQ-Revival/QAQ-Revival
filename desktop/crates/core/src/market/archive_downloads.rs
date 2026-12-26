//! Downloads of post attachments, `attachment-downloads.json`.
//!
//! Two run at a time. A download that is interrupted by the end of the program is paused at the
//! next start and goes on from the bytes it has.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::{
    archive_media::allowed_file_url,
    download_task::{Cleared, DownloadAction, DownloadFault, DownloadStatus, DownloadTask, Provider, now, read_records},
    downloads::{Control, DownloadSpec, TransferProgress},
    post_links::{attachment_id, shown_text},
    sites::{
        browser::{BrowserDownload, BrowserDownloadState},
        definitions::{Source, site_url},
        post::{Post, PostRef},
    },
};
use crate::{
    json_store,
    mods::source_links::{file_stamp, public_page},
    prelude::*,
};

const RUNNING_LIMIT: usize = 2;
/// Progress alone is saved this rarely; every other change is saved at once.
const PROGRESS_SAVE: Duration = Duration::from_secs(10);

/// An attachment picked in a post.
#[derive(Clone, Debug)]
pub struct AttachmentRequest {
    pub source: Source,
    pub post: PostRef,
    /// [`PostFile::path`](super::sites::post::PostFile::path) of the shown post.
    pub file: String,
    /// The loader to install to, empty for the one that fits. It is checked when the file is imported.
    pub loader: String,
}

/// The outside of the manager, replaced by tests.
pub trait Host: Send + Sync + 'static {
    /// The post with its addresses.
    fn post(&self, source: Source, post: &PostRef) -> Result<Post>;
    fn transfer(
        &self,
        source: Source,
        spec: &DownloadSpec,
        control: &Control,
        progress: &mut dyn FnMut(TransferProgress),
    ) -> Result<PathBuf>;
    /// Where [`transfer`](Self::transfer) keeps an unfinished file.
    fn partial_path(&self, spec: &DownloadSpec) -> PathBuf;
    /// The download folder, ready to be written to.
    fn cache_dir(&self) -> Result<PathBuf>;
    fn remove(&self, path: &Path) -> Result<()>;
    fn changed(&self, task: DownloadTask);
}

/// A task as it is stored. The Electron manager reads and writes the same records.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    task_id: String,
    source: Option<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    game_id: Option<String>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    post: Option<StoredRef>,
    source_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    attachment_key: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<DownloadSpec>,
    /// Runs inside the browser of its site.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    browser: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_path: Option<PathBuf>,
    status: DownloadStatus,
    percent: f64,
    downloaded: u64,
    total: u64,
    speed: f64,
    resumed_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    partial_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archive_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archive_stamp: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    loader: String,
    error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<Value>,
    created_at: i64,
    updated_at: i64,
    #[serde(flatten)]
    others: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredRef {
    #[serde(deserialize_with = "crate::market::lenient::text")]
    service: String,
    #[serde(deserialize_with = "crate::market::lenient::text")]
    user: String,
    #[serde(deserialize_with = "crate::market::lenient::text")]
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    game_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

impl Record {
    fn can_import(&self) -> bool {
        pattern!(r"(?i)\.(zip|rar|7z|mp4|ini)$").is_match(&self.name)
            || (self.game_id.as_deref() == Some(crate::games::definitions::ENDFIELD)
                && pattern!(r"(?i)\.bem$").is_match(&self.name))
    }

    fn view(&self) -> DownloadTask {
        DownloadTask {
            task_id: self.task_id.clone(),
            provider: Provider::Archive,
            source: self.source,
            game_id: self.game_id.clone().unwrap_or_default(),
            loader: self.loader.clone(),
            name: shown_text(&self.name),
            status: self.status,
            downloaded: self.downloaded,
            total: self.total,
            percent: self.percent,
            speed: self.speed,
            resumed_bytes: self.resumed_bytes,
            path: self.archive_path.clone(),
            can_import: self.can_import(),
            error: shown_text(&self.error),
            fault: self.code.as_ref().and_then(|code| DownloadFault::deserialize(code).ok()),
            created_at: self.created_at,
            updated_at: self.updated_at,
            ..Default::default()
        }
    }

    /// The finished file is still the one that was downloaded.
    fn has_its_archive(&self) -> bool {
        let Some(path) = self.archive_path.as_ref().filter(|path| path.is_absolute()) else { return false };
        file_stamp(path).is_some_and(|stamp| self.archive_stamp.as_ref().is_none_or(|known| *known == stamp))
    }

    /// Checks a saved record and brings it to a state it can be continued from.
    fn restore(mut self) -> Option<Self> {
        let source = self.source.filter(|_| self.task_id.starts_with("attachment:"))?;
        if self.browser {
            if source.is_archive() || (!self.source_url.is_empty() && !site_url(&self.source_url, source)) {
                return None;
            }
            if !self.status.is_ended() {
                self.status = DownloadStatus::Error;
                self.error = t!("backend.archiveDownloads.restartInterrupted");
            }
        } else {
            if !allowed_file_url(&self.download.as_ref()?.url, source) {
                return None;
            }
            if self.status.is_running() {
                self.status = DownloadStatus::Paused;
            }
        }
        let post = self.post.as_ref();
        let page = [Some(&self.source_url), post.and_then(|post| post.url.as_ref()), post.map(|post| &post.id)];
        let page = page.into_iter().flatten().find(|page| !page.is_empty());
        self.source_url = page.and_then(|page| public_page(page, Some(source.id()))).unwrap_or_default();
        Some(self)
    }
}

/// The task a click led to, for the same clicks that wait meanwhile.
type Pending = Arc<Mutex<Option<String>>>;

struct State {
    tasks: Vec<Record>,
    running: HashMap<String, Control>,
    browser: HashMap<String, Arc<dyn BrowserDownload>>,
    pending: HashMap<String, Pending>,
    /// The saved list could not be read. It is left alone and nothing works until it is repaired.
    broken: Option<String>,
    stopping: bool,
    progress_saved: Instant,
}

struct Inner<H> {
    host: H,
    file: PathBuf,
    state: Mutex<State>,
    /// A transfer or a browser download ended.
    ended: Condvar,
    writing: Mutex<()>,
}

pub struct ArchiveDownloads<H: Host>(Arc<Inner<H>>);

impl<H: Host> Clone for ArchiveDownloads<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<H: Host> ArchiveDownloads<H> {
    pub fn new(profile: &Path, host: H) -> Self {
        let file = profile.join("attachment-downloads.json");
        let (tasks, broken) = match read_records::<Record>(&file) {
            Ok(records) => (records.into_iter().filter_map(Record::restore).collect(), None),
            Err(error) => {
                error!("attachment downloads: {error:#}");
                (Vec::new(), Some(t!("backend.archiveDownloads.storageReadFailed")))
            }
        };
        let state = State {
            tasks,
            running: HashMap::new(),
            browser: HashMap::new(),
            pending: HashMap::new(),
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
        // Taken first, so that an older list never replaces a newer one.
        let _writing = self.0.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let text = {
            let mut state = self.usable()?;
            state.progress_saved = Instant::now();
            serde_json::to_string(&state.tasks)?
        };
        json_store::write_text(&self.0.file, &text)
    }

    /// Changes a task and tells about it. Nothing happens when it is gone or the program ends.
    fn change(&self, task_id: &str, change: impl FnOnce(&mut Record)) {
        let view = {
            let mut state = self.state();
            if state.stopping {
                return;
            }
            let Some(record) = state.tasks.iter_mut().find(|record| record.task_id == task_id) else { return };
            change(record);
            record.updated_at = now();
            record.view()
        };
        self.0.host.changed(view);
    }

    fn change_and_save(&self, task_id: &str, change: impl FnOnce(&mut Record)) -> Result<()> {
        self.change(task_id, change);
        if self.state().stopping { Ok(()) } else { self.save() }
    }

    /// For changes nobody waits for: the list in memory is right even when the disk is full.
    fn change_in_background(&self, task_id: &str, change: impl FnOnce(&mut Record)) {
        if let Err(error) = self.change_and_save(task_id, change) {
            error!("attachment downloads were not saved: {error:#}");
        }
    }

    fn record(&self, task_id: &str) -> Result<Record> {
        let state = self.state();
        match state.tasks.iter().find(|record| record.task_id == task_id) {
            Some(record) => Ok(record.clone()),
            None => bail!(t!("backend.archiveDownloads.taskMissing")),
        }
    }

    /// Starts waiting tasks while there is room.
    fn pump(&self) {
        let mut started = Vec::new();
        {
            let mut state = self.state();
            if state.stopping {
                return;
            }
            let waits = |record: &&Record| {
                !record.browser
                    && record.status == DownloadStatus::Queued
                    && !state.running.contains_key(&record.task_id)
            };
            let room = RUNNING_LIMIT.saturating_sub(state.running.len());
            let waiting: Vec<String> =
                state.tasks.iter().filter(waits).map(|record| record.task_id.clone()).take(room).collect();
            for task_id in waiting {
                let control = Control::default();
                state.running.insert(task_id.clone(), control.clone());
                started.push((task_id, control));
            }
        }
        for (task_id, control) in started {
            let manager = self.clone();
            task::detach("attachment download", move || manager.run(&task_id, &control));
        }
    }

    fn run(&self, task_id: &str, control: &Control) {
        let record = self.record(task_id).ok().filter(|record| record.status == DownloadStatus::Queued);
        if let Some((source, spec)) = record.and_then(|record| Some((record.source?, record.download?))) {
            self.change_in_background(task_id, |record| {
                record.status = DownloadStatus::Checking;
                record.error.clear();
                record.code = None;
            });
            let result = self.0.host.transfer(source, &spec, control, &mut |progress| {
                self.change(task_id, |record| {
                    // The user's pause stands until he resumes, whatever still arrives.
                    if record.status != DownloadStatus::Paused {
                        record.status = DownloadStatus::Downloading;
                        record.speed = progress.speed;
                    }
                    record.downloaded = progress.downloaded;
                    record.total = progress.total;
                    record.percent = progress.percent;
                    record.resumed_bytes = progress.resumed_bytes;
                    record.partial_path = Some(progress.path);
                });
                let due = self.state().progress_saved.elapsed() >= PROGRESS_SAVE;
                if due && let Err(error) = self.save() {
                    warn!("attachment downloads were not saved: {error:#}");
                }
            });
            self.change_in_background(task_id, |record| {
                record.speed = 0.;
                match result {
                    Ok(path) => {
                        record.status = DownloadStatus::Completed;
                        record.percent = 100.;
                        record.archive_stamp = file_stamp(&path);
                        record.archive_path = Some(path);
                    }
                    Err(error) => {
                        let canceled = is_canceled(&error);
                        record.status = if canceled { DownloadStatus::Canceled } else { DownloadStatus::Error };
                        record.error = error.to_string();
                        record.code = DownloadFault::of(&error).and_then(|fault| serde_json::to_value(fault).ok());
                    }
                }
            });
        }
        self.state().running.remove(task_id);
        self.0.ended.notify_all();
        self.pump();
    }

    /// Looks the attachment up again in its post and queues it. A click on a file that is already
    /// in the list leads to its task.
    pub fn download(&self, request: &AttachmentRequest) -> Result<DownloadTask> {
        drop(self.usable()?);
        let AttachmentRequest { source, post, file, loader } = request;
        let page = public_page(&post.url, Some(source.id()));
        let key = json!([source, post.service, post.user, post.id, post.game_id, page, file]).to_string();
        let pending = self.state().pending.entry(key.clone()).or_default().clone();
        let result = {
            let mut outcome = pending.lock().unwrap_or_else(PoisonError::into_inner);
            // Another click was first and has just finished.
            match outcome.as_ref().and_then(|task_id| self.record(task_id).ok()) {
                Some(record) => Ok(record.view()),
                None => self.queue(*source, post, file, loader).inspect(|task| *outcome = Some(task.task_id.clone())),
            }
        };
        let mut state = self.state();
        // The list's reference and this one. More means that another click still waits.
        if Arc::strong_count(&pending) <= 2 {
            state.pending.remove(&key);
        }
        drop(state);
        result
    }

    fn queue(&self, source: Source, reference: &PostRef, file: &str, loader: &str) -> Result<DownloadTask> {
        let post = self.0.host.post(source, reference)?;
        let attachment_key = if allowed_file_url(file, source) { attachment_id(file) } else { file.to_owned() };
        let files = post.file.iter().chain(&post.attachments);
        let candidates: Vec<_> = files.filter(|file| attachment_id(&file.path) == attachment_key).collect();
        // An archive may list the same file twice. Another address under the same name is not
        // necessarily the same file.
        let addresses: HashSet<&str> = candidates.iter().map(|candidate| candidate.url.as_str()).collect();
        let unavailable = || t!("backend.archiveDownloads.attachmentUnavailable");
        if file.starts_with("ambiguous:") || addresses.len() > 1 {
            return Err(coded("AMBIGUOUS_ATTACHMENT", unavailable()));
        }
        let found = candidates.first().filter(|candidate| {
            !candidate.preview_only && !candidate.is_image && allowed_file_url(&candidate.url, source)
        });
        let Some(found) = found else { bail!(unavailable()) };

        let source_url = public_page(&post.url, Some(source.id())).unwrap_or_default();
        let loader = if pattern!("^[a-z0-9-]{1,32}$").is_match(loader) { loader } else { "" };
        let stored = StoredRef {
            service: post.service.clone(),
            user: post.user.clone(),
            id: post.id.clone(),
            game_id: post.game_id.clone(),
            url: None,
        };
        let same_file = |record: &Record| {
            record.download.as_ref().is_some_and(|download| download.url == found.url)
                || (!source_url.is_empty() && record.source_url == source_url && record.attachment_key == attachment_key)
        };
        let is_this = |record: &&Record| {
            same_file(record)
                && record.source == Some(source)
                && record.post.as_ref().is_some_and(|post| {
                    (&post.id, &post.service, &post.user) == (&stored.id, &stored.service, &stored.user)
                })
                && (record.source_url.is_empty() || record.source_url == source_url)
                && !matches!(record.status, DownloadStatus::Error | DownloadStatus::Canceled)
                && (record.status != DownloadStatus::Completed || record.has_its_archive())
        };
        let records = self.state().tasks.clone();
        let mut matches = records.iter().filter(is_this);
        if let (Some(existing), None) = (matches.next(), matches.next()) {
            let new_loader = !loader.is_empty() && existing.loader != loader;
            if new_loader || (!source_url.is_empty() && existing.source_url.is_empty()) {
                self.change_and_save(&existing.task_id, |record| {
                    if !loader.is_empty() {
                        record.loader = loader.to_owned();
                    }
                    record.source_url = source_url.clone();
                })?;
            }
            return Ok(self.record(&existing.task_id)?.view());
        }

        let name = shown_text(&found.name);
        let record = Record {
            task_id: format!("attachment:{}", uuid::Uuid::new_v4()),
            source: Some(source),
            game_id: post.game_id.clone(),
            download: Some(DownloadSpec {
                url: found.url.clone(),
                // Two posts can share one file. Each task keeps its own copy, or one would delete
                // or replace what the other continues.
                object_key: records.iter().any(same_file).then(|| uuid::Uuid::new_v4().to_string()),
                file_name: name.clone(),
                file_size: found.size,
                reject_html: true,
                ..Default::default()
            }),
            post: Some(stored),
            source_url,
            attachment_key,
            name,
            loader: loader.to_owned(),
            created_at: now(),
            ..Default::default()
        };
        let view = self.add(record)?;
        self.pump();
        Ok(view)
    }

    fn add(&self, record: Record) -> Result<DownloadTask> {
        let view = record.view();
        self.state().tasks.push(record);
        if let Err(error) = self.save() {
            self.state().tasks.retain(|record| record.task_id != view.task_id);
            return Err(error);
        }
        self.0.host.changed(view.clone());
        Ok(view)
    }

    /// Takes over a download the user started in the browser of a site. False when it is not a
    /// file a Mod can be made of; the browser drops it then.
    pub fn adopt_browser_download(
        &self,
        source: Source,
        game_id: &str,
        source_url: &str,
        download: Arc<dyn BrowserDownload>,
    ) -> Result<bool> {
        drop(self.usable()?);
        let name = browser_file_name(&download.file_name());
        if source.is_archive()
            || !site_url(source_url, source)
            || !pattern!(r"(?i)\.(zip|rar|7z|ini|pak|mp4|bem)$").is_match(&name)
            || download.mime_type().to_ascii_lowercase().contains("text/html")
        {
            return Ok(false);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let folder = self.0.host.cache_dir()?.join("sites").join(&id);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join(&name);
        download.set_save_path(&path);
        let task_id = format!("attachment:{id}");
        self.add(Record {
            task_id: task_id.clone(),
            source: Some(source),
            game_id: Some(game_id.to_owned()),
            source_url: public_page(source_url, Some(source.id())).unwrap_or_default(),
            browser: true,
            save_path: Some(path.clone()),
            name,
            status: DownloadStatus::Downloading,
            total: download.total_bytes(),
            created_at: now(),
            ..Default::default()
        })?;
        self.state().browser.insert(task_id.clone(), download.clone());

        let previous = Mutex::new((0, Instant::now()));
        let (manager, watched, id) = (self.clone(), Arc::downgrade(&download), task_id.clone());
        download.on_update(Box::new(move |state| {
            let Some(download) = watched.upgrade() else { return };
            let (received, total) = (download.received_bytes(), download.total_bytes());
            let mut previous = previous.lock().unwrap_or_else(PoisonError::into_inner);
            let speed = received.saturating_sub(previous.0) as f64 / previous.1.elapsed().as_secs_f64().max(0.001);
            *previous = (received, Instant::now());
            manager.change(&id, |record| {
                let interrupted = state == BrowserDownloadState::Interrupted;
                record.status = match () {
                    () if interrupted => DownloadStatus::Error,
                    () if download.is_paused() => DownloadStatus::Paused,
                    () => DownloadStatus::Downloading,
                };
                record.error =
                    if interrupted { t!("backend.archiveDownloads.browserDownloadInterrupted") } else { String::new() };
                record.speed = if record.status == DownloadStatus::Downloading { speed } else { 0. };
                (record.downloaded, record.total) = (received, total);
                record.percent = if total > 0 { received as f64 / total as f64 * 100. } else { 0. };
            });
        }));
        let manager = self.clone();
        download.on_done(Box::new(move |state| {
            manager.change_in_background(&task_id, |record| {
                record.speed = 0.;
                record.status = match state {
                    BrowserDownloadState::Completed => DownloadStatus::Completed,
                    BrowserDownloadState::Canceled => DownloadStatus::Canceled,
                    _ => DownloadStatus::Error,
                };
                if state == BrowserDownloadState::Completed {
                    record.error.clear();
                    record.percent = 100.;
                    record.archive_stamp = file_stamp(&path);
                    record.archive_path = Some(path.clone());
                } else {
                    record.error = t!("backend.archiveDownloads.browserDownloadIncomplete");
                }
            });
            manager.state().browser.remove(&task_id);
            manager.0.ended.notify_all();
        }));
        Ok(true)
    }

    pub fn control(&self, task_id: &str, action: DownloadAction) -> Result<()> {
        let record = self.record(task_id)?;
        if record.browser {
            return self.control_browser(&record, action);
        }
        let running = self.state().running.get(task_id).cloned();
        match action {
            DownloadAction::Pause if record.status.is_running() => {
                if let Some(control) = &running {
                    control.pause();
                }
                self.change_and_save(task_id, |record| {
                    record.status = DownloadStatus::Paused;
                    record.speed = 0.;
                })
            }
            DownloadAction::Resume if record.status == DownloadStatus::Paused => {
                self.change_and_save(task_id, |record| {
                    record.status =
                        if running.is_some() { DownloadStatus::Downloading } else { DownloadStatus::Queued };
                    record.error.clear();
                })?;
                if let Some(control) = &running {
                    control.resume();
                }
                self.pump();
                Ok(())
            }
            DownloadAction::Cancel if record.status.can_cancel() => {
                if let Some(control) = &running {
                    control.cancel(false);
                }
                self.change_and_save(task_id, |record| {
                    record.status = DownloadStatus::Canceled;
                    record.speed = 0.;
                    record.error = t!("backend.archiveDownloads.downloadCanceled");
                })
            }
            DownloadAction::Retry
                if running.is_none() && matches!(record.status, DownloadStatus::Error | DownloadStatus::Canceled) =>
            {
                self.change_and_save(task_id, |record| {
                    record.status = DownloadStatus::Queued;
                    record.error.clear();
                    record.code = None;
                })?;
                self.pump();
                Ok(())
            }
            _ => bail!(t!("backend.archiveDownloads.operationUnavailable")),
        }
    }

    fn control_browser(&self, record: &Record, action: DownloadAction) -> Result<()> {
        let download = self.state().browser.get(&record.task_id).cloned();
        let set = |status: DownloadStatus| {
            self.change_and_save(&record.task_id, |record| {
                record.status = status;
                record.speed = 0.;
                record.error.clear();
            })
        };
        match (action, download) {
            (DownloadAction::Pause, Some(download)) if record.status == DownloadStatus::Downloading => {
                download.pause();
                set(DownloadStatus::Paused)
            }
            (DownloadAction::Resume | DownloadAction::Retry, Some(download)) if download.can_resume() => {
                download.resume();
                set(DownloadStatus::Downloading)
            }
            // The site may want a login or a click again, so there is nothing to repeat here.
            (DownloadAction::Resume | DownloadAction::Retry, _) if !record.status.is_running() => {
                bail!(t!("backend.market.downloads.reopenSourceDetail"))
            }
            (DownloadAction::Cancel, Some(download)) => {
                download.cancel();
                set(DownloadStatus::Canceled)
            }
            _ => bail!(t!("backend.archiveDownloads.browserOperationUnsupported")),
        }
    }

    /// The file of a task, finished or not.
    fn file_of(&self, record: &Record) -> Option<PathBuf> {
        let named = [&record.archive_path, &record.partial_path, &record.save_path].into_iter().flatten().next();
        match named {
            Some(path) => Some(path.clone()),
            None if record.browser => None,
            None => Some(self.0.host.partial_path(record.download.as_ref()?)),
        }
    }

    /// The files other tasks name, which must stay when this one's are deleted.
    fn protected_files(&self, without: &HashSet<&str>) -> HashSet<String> {
        let tasks = self.state().tasks.clone();
        let others = tasks.iter().filter(|record| !without.contains(record.task_id.as_str()));
        others.filter_map(|record| self.file_of(record)).map(paths::comparable).collect()
    }

    fn remove_file_of(&self, record: &Record, protected: &HashSet<String>) -> Result<()> {
        let Some(file) = self.file_of(record).map(paths::resolve) else { return Ok(()) };
        if protected.contains(&paths::comparable(&file)) {
            return Ok(());
        }
        match std::fs::symlink_metadata(&file) {
            Ok(info) if !info.is_file() => return Ok(()),
            Ok(_) => self.0.host.remove(&file)?,
            Err(_) => {}
        }
        // A browser download has a folder of its own, `sites\<id>`.
        if let (true, Some(folder), Some(id)) =
            (record.browser, file.parent(), record.task_id.strip_prefix("attachment:"))
            && folder.ends_with(Path::new("sites").join(id))
        {
            // Fails when something else is in it, which is as it should be.
            let _ = std::fs::remove_dir(folder);
        }
        Ok(())
    }

    /// Takes a task off the list. Its file stays unless `delete_files` is set; when the file cannot
    /// be deleted the task stays too.
    pub fn delete(&self, task_id: &str, delete_files: bool) -> Result<()> {
        let record = self.record(task_id)?;
        let (running, browser) = {
            let state = self.state();
            (state.running.get(task_id).cloned(), state.browser.get(task_id).cloned())
        };
        if let Some(control) = running {
            control.cancel(true);
        }
        if let Some(download) = browser {
            download.cancel();
        }
        if delete_files {
            // A browser that never reports the end must not hold this forever.
            let wait = self.0.ended.wait_timeout_while(self.state(), Duration::from_secs(30), |state| {
                state.running.contains_key(task_id) || state.browser.contains_key(task_id)
            });
            drop(wait);
            // The transfer may have named its file only now.
            let record = self.record(task_id).unwrap_or(record);
            self.remove_file_of(&record, &self.protected_files(&HashSet::from([task_id])))?;
        }
        let mut state = self.state();
        state.tasks.retain(|record| record.task_id != task_id);
        state.browser.remove(task_id);
        drop(state);
        self.save()
    }

    /// Takes every ended task off the list.
    pub fn clear(&self, delete_files: bool) -> Result<Cleared> {
        let targets: Vec<Record> = {
            let state = self.usable()?;
            let ended = |record: &&Record| {
                record.status.is_ended()
                    && !state.running.contains_key(&record.task_id)
                    && !state.browser.contains_key(&record.task_id)
            };
            state.tasks.iter().filter(ended).cloned().collect()
        };
        let mut cleared = Cleared::default();
        if delete_files {
            let protected = self.protected_files(&targets.iter().map(|record| record.task_id.as_str()).collect());
            for record in &targets {
                match self.remove_file_of(record, &protected) {
                    Ok(()) => cleared.removed.push(record.task_id.clone()),
                    Err(error) => cleared.failed.push((record.task_id.clone(), error.to_string())),
                }
            }
        } else {
            cleared.removed = targets.into_iter().map(|record| record.task_id).collect();
        }
        if !cleared.removed.is_empty() {
            self.state().tasks.retain(|record| !cleared.removed.contains(&record.task_id));
            self.save()?;
        }
        Ok(cleared)
    }

    pub fn tasks(&self) -> Result<Vec<DownloadTask>> {
        Ok(self.usable()?.tasks.iter().map(Record::view).collect())
    }

    /// What the import scan gets for a finished download.
    pub fn import_paths(&self, task_id: &str) -> Result<Vec<PathBuf>> {
        let state = self.state();
        let record = state.tasks.iter().find(|record| record.task_id == task_id);
        let finished = record.filter(|record| record.status == DownloadStatus::Completed && record.can_import());
        let Some(path) = finished.and_then(|record| record.archive_path.clone()) else {
            bail!(t!("backend.archiveDownloads.waitForImportableDownload"));
        };
        ensure!(path.exists(), t!("backend.archiveDownloads.downloadedFileMissing"));
        Ok(vec![path])
    }

    /// The finished file, to show it in its folder.
    pub fn finished_file(&self, task_id: &str) -> Result<PathBuf> {
        let file = self.record(task_id).ok().and_then(|record| record.archive_path);
        match file.filter(|file| file.exists()) {
            Some(file) => Ok(file),
            None => bail!(t!("backend.archiveDownloads.downloadedFileNotReady")),
        }
    }

    /// The page a finished file came from. A path several tasks finished to says nothing.
    pub fn source_url_for(&self, file: &Path) -> Option<String> {
        let state = self.state();
        let mut matches = state.tasks.iter().filter(|record| {
            record.status == DownloadStatus::Completed
                && record.archive_path.as_ref().is_some_and(|path| paths::same(path, file))
                && record.has_its_archive()
        });
        let record = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        public_page(&record.source_url, record.source.map(Source::id))
    }

    /// The files the list still names.
    pub fn referenced_paths(&self) -> Result<Vec<PathBuf>> {
        let tasks = self.usable()?.tasks.clone();
        Ok(tasks.iter().filter_map(|record| self.file_of(record)).collect())
    }

    pub fn is_busy(&self) -> bool {
        let state = self.state();
        !state.running.is_empty() || !state.browser.is_empty()
    }

    /// Saves the list with everything unfinished paused. Nothing changes after this.
    pub fn shutdown(&self) {
        {
            let mut state = self.state();
            if std::mem::replace(&mut state.stopping, true) || state.broken.is_some() {
                return;
            }
            for record in &mut state.tasks {
                if record.status.is_running() {
                    record.status = DownloadStatus::Paused;
                    record.speed = 0.;
                }
            }
            for control in state.running.values() {
                control.cancel(true);
            }
        }
        if let Err(error) = self.save() {
            error!("attachment downloads were not saved: {error:#}");
        }
    }
}

/// The name a browser gives a download, made safe. The end of a long name is kept, with the
/// extension.
fn browser_file_name(name: &str) -> String {
    let safe = |letter: char| if letter < ' ' || r#"<>:"/\|?*"#.contains(letter) { '_' } else { letter };
    let mut length = 0;
    let end: Vec<char> = name
        .chars()
        .rev()
        .take_while(|letter| {
            length += letter.len_utf16();
            length <= 180
        })
        .map(safe)
        .collect();
    end.into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::{archive_media::media_file, post_links};
    use std::sync::mpsc;

    /// A transfer waiting for the test to say how it goes.
    struct Run {
        url: String,
        control: Control,
        progress: mpsc::Sender<TransferProgress>,
        end: mpsc::Sender<Result<PathBuf>>,
    }

    struct Fake {
        folder: PathBuf,
        post: Mutex<Post>,
        runs: mpsc::Sender<Run>,
        locked: Mutex<Option<PathBuf>>,
        events: Mutex<Vec<DownloadTask>>,
    }

    impl Host for Arc<Fake> {
        fn post(&self, _: Source, _: &PostRef) -> Result<Post> {
            // Long enough for a second click to arrive.
            std::thread::sleep(Duration::from_millis(30));
            Ok(self.post.lock().unwrap().clone())
        }
        fn transfer(
            &self,
            _: Source,
            spec: &DownloadSpec,
            control: &Control,
            progress: &mut dyn FnMut(TransferProgress),
        ) -> Result<PathBuf> {
            assert!(spec.reject_html);
            let ((progress_in, progress_out), (end_in, end_out)) = (mpsc::channel(), mpsc::channel());
            let run = Run { url: spec.url.clone(), control: control.clone(), progress: progress_in, end: end_in };
            self.runs.send(run).map_err(|_| Error::msg("the test is over"))?;
            loop {
                while let Ok(state) = progress_out.try_recv() {
                    progress(state);
                }
                match end_out.recv_timeout(Duration::from_millis(5)) {
                    Ok(result) => return result,
                    Err(mpsc::RecvTimeoutError::Disconnected) => bail!("dropped"),
                    Err(mpsc::RecvTimeoutError::Timeout) => control.token().check()?,
                }
            }
        }
        fn partial_path(&self, spec: &DownloadSpec) -> PathBuf {
            spec.path_in(&self.folder)
        }
        fn cache_dir(&self) -> Result<PathBuf> {
            Ok(self.folder.clone())
        }
        fn remove(&self, path: &Path) -> Result<()> {
            ensure!(self.locked.lock().unwrap().as_deref() != Some(path), "file is locked");
            Ok(std::fs::remove_file(path)?)
        }
        fn changed(&self, task: DownloadTask) {
            self.events.lock().unwrap().push(task);
        }
    }

    struct Fixture {
        manager: ArchiveDownloads<Arc<Fake>>,
        fake: Arc<Fake>,
        runs: mpsc::Receiver<Run>,
        folder: tempfile::TempDir,
    }

    const PAGE: &str = "https://pawchive.pw/patreon/user/2/post/1";

    fn attachment(name: &str) -> Value {
        json!({ "name": name, "path": format!("/aa/{name}") })
    }

    fn post(names: &[&str]) -> Post {
        let mut post = Post::new(Source::Pawchive, "patreon", "1");
        post.user = "2".into();
        post.url = PAGE.into();
        post.file = media_file(&attachment("cover.png"), Source::Pawchive);
        post.attachments = names.iter().filter_map(|name| media_file(&attachment(name), Source::Pawchive)).collect();
        post
    }

    fn fixture(post: Post) -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        let (sender, runs) = mpsc::channel();
        let fake = Arc::new(Fake {
            folder: folder.path().join("cache"),
            post: Mutex::new(post),
            runs: sender,
            locked: Mutex::default(),
            events: Mutex::default(),
        });
        std::fs::create_dir_all(&fake.folder).unwrap();
        Fixture { manager: ArchiveDownloads::new(folder.path(), fake.clone()), fake, runs, folder }
    }

    impl Fixture {
        fn click(&self, source: Source, file: &str) -> Result<DownloadTask> {
            let post = self.fake.post.lock().unwrap().reference();
            self.manager.download(&AttachmentRequest { source, post, file: file.into(), loader: String::new() })
        }
        fn run(&self) -> Run {
            self.runs.recv_timeout(Duration::from_secs(5)).unwrap()
        }
        fn wait(&self, status: DownloadStatus, id: &str) -> DownloadTask {
            for _ in 0..1000 {
                let tasks = self.manager.tasks().unwrap();
                if let Some(task) = tasks.into_iter().find(|task| task.task_id == id && task.status == status) {
                    return task;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("{id} never became {status:?}: {:?}", self.manager.tasks().unwrap());
        }
        fn file(&self, name: &str) -> PathBuf {
            let file = self.folder.path().join(name);
            std::fs::write(&file, name).unwrap();
            file
        }
        fn finish(&self, id: &str, run: &Run, name: &str) -> PathBuf {
            let file = self.file(name);
            run.end.send(Ok(file.clone())).unwrap();
            self.wait(DownloadStatus::Completed, id);
            while self.manager.is_busy() && self.manager.state().running.contains_key(id) {
                std::thread::sleep(Duration::from_millis(2));
            }
            file
        }
    }

    #[test]
    fn two_clicks_are_one_download_and_a_pause_stands() {
        let f = fixture(post(&["mod.zip"]));
        let request = AttachmentRequest {
            source: Source::Pawchive,
            post: f.fake.post.lock().unwrap().reference(),
            file: "/aa/mod.zip".into(),
            loader: String::new(),
        };
        let (a, b) = std::thread::scope(|scope| {
            let click = |manager: ArchiveDownloads<_>, request| scope.spawn(move || manager.download(request).unwrap());
            let (one, two) = (click(f.manager.clone(), &request), click(f.manager.clone(), &request));
            (one.join().unwrap(), two.join().unwrap())
        });
        assert_eq!(a.task_id, b.task_id);
        let (id, run) = (a.task_id.as_str(), f.run());
        assert!(f.runs.try_recv().is_err());
        assert_eq!(run.url, "https://file.pawchive.pw/data/aa/mod.zip?f=mod.zip");
        let half = |percent| TransferProgress { downloaded: 50, total: 100, percent, speed: 9., ..Default::default() };
        run.progress.send(half(50.)).unwrap();
        assert_eq!(f.wait(DownloadStatus::Downloading, id).percent, 50.);
        f.manager.control(id, DownloadAction::Pause).unwrap();
        run.progress.send(half(60.)).unwrap();
        while f.manager.tasks().unwrap()[0].percent < 60. {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(f.wait(DownloadStatus::Paused, id).speed, 0.);
        f.manager.control(id, DownloadAction::Resume).unwrap();
        assert!(!run.control.wait_while_paused().unwrap());
        assert_eq!(f.manager.source_url_for(&f.folder.path().join("mod.zip")), None);
        let file = f.finish(id, &run, "mod.zip");
        assert_eq!(f.manager.import_paths(id).unwrap(), std::slice::from_ref(&file));
        assert_eq!(f.manager.source_url_for(&file).as_deref(), Some(PAGE));

        // The page and the file survive a restart, until another file takes its place.
        let restarted = ArchiveDownloads::new(f.folder.path(), f.fake.clone());
        assert_eq!(restarted.tasks().unwrap()[0].status, DownloadStatus::Completed);
        assert_eq!(restarted.source_url_for(&file).as_deref(), Some(PAGE));
        assert_eq!(f.click(Source::Pawchive, "/aa/mod.zip").unwrap().task_id, id);
        std::fs::write(&file, "something else").unwrap();
        assert_eq!(f.manager.source_url_for(&file), None);
        assert_ne!(f.click(Source::Pawchive, "/aa/mod.zip").unwrap().task_id, id);
        f.manager.delete(id, false).unwrap();
        assert!(file.exists());
    }

    #[test]
    fn failures_can_be_repeated_and_what_was_running_is_paused_after_a_restart() {
        let f = fixture(post(&["mod.zip"]));
        let task = f.click(Source::Pawchive, "/aa/mod.zip").unwrap();
        f.run().end.send(Err(Error::msg("HTTP 503"))).unwrap();
        assert_eq!(f.wait(DownloadStatus::Error, &task.task_id).error, "HTTP 503");
        while f.manager.is_busy() {
            std::thread::sleep(Duration::from_millis(2));
        }
        f.manager.control(&task.task_id, DownloadAction::Retry).unwrap();
        let _run = f.run();
        let restarted = ArchiveDownloads::new(f.folder.path(), f.fake.clone());
        assert_eq!(restarted.tasks().unwrap()[0].status, DownloadStatus::Paused);
        f.manager.shutdown();
    }

    #[test]
    fn only_real_attachments_of_the_post_are_downloaded() {
        let f = fixture(post(&["mod.zip"]));
        assert!(f.click(Source::Pawchive, "/aa/cover.png").is_err());
        assert!(f.click(Source::Pawchive, "/unknown.zip").is_err());
        f.fake.post.lock().unwrap().attachments[0].preview_only = true;
        assert!(f.click(Source::Pawchive, "/aa/mod.zip").is_err());
        let mut post = post(&["mod.zip"]);
        post.attachments[0].url = "https://evil.test/data/mod.zip".into();
        *f.fake.post.lock().unwrap() = post;
        assert!(f.click(Source::Pawchive, "/aa/mod.zip").is_err());
        assert!(f.runs.try_recv().is_err());
    }

    #[test]
    fn a_click_follows_a_new_signature_only_to_the_same_attachment() {
        let file = |id: u32, ticket: &str, host: &str| {
            let url = format!("https://{host}/interface/file/attachment.php?id={id}&signature={ticket}");
            super::super::sites::post::PostFile { path: url.clone(), url, name: "mod.zip".into(), ..Default::default() }
        };
        let (host, page) = ("www.loverslab.com", "https://www.loverslab.com/topic/123-demo/#comment-42");
        let mut post = Post::new(Source::Loverslab, "loverslab", "42");
        (post.url, post.game_id) = (page.into(), Some("demo".into()));
        post.attachments = vec![file(7, "first", host), file(8, "second", host)];
        let shown = post_links::present(post.clone());
        let path = shown.attachments[0].path.clone();
        assert_ne!(path, shown.attachments[1].path);

        let f = fixture(post.clone());
        let offer = |files: Vec<_>| f.fake.post.lock().unwrap().attachments = files;
        offer(vec![file(8, "rotated", host), file(7, "different", "files.loverslab.com")]);
        assert!(f.click(Source::Loverslab, &path).is_err());
        offer(vec![file(7, "one", host), file(7, "two", host)]);
        assert_eq!(error_code(&f.click(Source::Loverslab, &path).unwrap_err()), Some("AMBIGUOUS_ATTACHMENT"));
        let ambiguous = post_links::present(f.fake.post.lock().unwrap().clone()).attachments[0].path.clone();
        offer(vec![file(8, "rotated", host), file(7, "replacement", host)]);
        assert!(f.click(Source::Loverslab, &ambiguous).is_err());
        let task = f.click(Source::Loverslab, &path).unwrap();
        let run = f.run();
        assert!(run.url.contains("replacement"));
        let done = f.finish(&task.task_id, &run, "mod.zip");
        offer(vec![file(7, "third", host)]);
        assert_eq!(f.click(Source::Loverslab, &path).unwrap().task_id, task.task_id);
        assert_eq!(f.manager.source_url_for(&done).as_deref(), Some(page));
    }

    #[test]
    fn a_damaged_list_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let state = folder.path().join("attachment-downloads.json");
        std::fs::write(&state, "broken").unwrap();
        let mut f = fixture(post(&["mod.zip"]));
        f.manager = ArchiveDownloads::new(folder.path(), f.fake.clone());
        assert!(f.manager.tasks().unwrap_err().to_string().contains("原文件已保留"));
        assert!(f.click(Source::Pawchive, "/aa/mod.zip").is_err());
        f.manager.shutdown();
        assert_eq!(std::fs::read_to_string(state).unwrap(), "broken");
    }

    #[test]
    fn deleting_files_keeps_a_task_whose_file_is_in_use() {
        let f = fixture(post(&["one.zip", "two.zip", "three.zip"]));
        let mut tasks = Vec::new();
        for name in ["one.zip", "two.zip"] {
            let task = f.click(Source::Pawchive, &format!("/aa/{name}")).unwrap();
            let file = f.finish(&task.task_id, &f.run(), name);
            tasks.push((task.task_id, file));
        }
        let waiting = f.click(Source::Pawchive, "/aa/three.zip").unwrap();
        let _run = f.run();
        f.manager.control(&waiting.task_id, DownloadAction::Pause).unwrap();
        *f.fake.locked.lock().unwrap() = Some(paths::resolve(&tasks[1].1));
        assert!(f.manager.delete(&tasks[1].0, true).is_err());
        let cleared = f.manager.clear(true).unwrap();
        assert_eq!(cleared.removed, [tasks[0].0.clone()]);
        assert_eq!(cleared.failed[0].0, tasks[1].0);
        assert!(!tasks[0].1.exists() && tasks[1].1.exists());
        let left: Vec<_> = f.manager.tasks().unwrap().into_iter().map(|task| task.task_id).collect();
        assert_eq!(left, [tasks[1].0.clone(), waiting.task_id]);
        assert_eq!(f.manager.clear(false).unwrap().removed, [tasks[1].0.clone()]);
        assert!(tasks[1].1.exists());
    }

    #[test]
    fn records_of_the_electron_manager_are_read_and_two_for_one_file_name_no_page() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("same.zip");
        std::fs::write(&archive, "zip").unwrap();
        let record = |id: u32| {
            json!({
                "taskId": format!("attachment:{id}"), "source": "gamebanana", "gameId": "zzz",
                "ref": { "service": "gamebanana", "user": 5, "id": id.to_string(), "gameId": "zzz" },
                "sourceUrl": format!("https://gamebanana.com/mods/{id}"), "attachmentKey": "9",
                "download": { "url": format!("https://gamebanana.com/dl/{id}"), "fileName": "same.zip", "fileSize": 3, "rejectHtml": true },
                "status": "completed", "name": "same.zip", "archivePath": archive, "downloadMode": "direct",
                "percent": 100, "speed": 1234.5, "createdAt": 1766638800000u64, "partialPath": archive
            })
        };
        let state = folder.path().join("attachment-downloads.json");
        json_store::write(&state, &json!([record(12), { "taskId": "other" }])).unwrap();
        let fake = fixture(post(&[])).fake;
        let manager = ArchiveDownloads::new(folder.path(), fake.clone());
        assert_eq!(manager.source_url_for(&archive).as_deref(), Some("https://gamebanana.com/mods/12"));
        manager.shutdown();
        let saved: Value = json_store::read(&state).unwrap();
        for field in ["taskId", "ref", "download", "sourceUrl", "downloadMode", "archivePath", "createdAt"] {
            let expected = if field == "ref" { json!({ "service": "gamebanana", "user": "5", "id": "12", "gameId": "zzz" }) } else { record(12)[field].clone() };
            assert_eq!(saved[0][field], expected, "{field}");
        }
        json_store::write(&state, &json!([record(12), record(34)])).unwrap();
        assert_eq!(ArchiveDownloads::new(folder.path(), fake).source_url_for(&archive), None);
    }

    #[derive(Default)]
    struct FakeBrowser {
        path: Mutex<PathBuf>,
        done: Mutex<Option<Box<dyn Fn(BrowserDownloadState) + Send + Sync>>>,
    }

    impl BrowserDownload for FakeBrowser {
        fn file_name(&self) -> String {
            "a:mod.7z".into()
        }
        fn mime_type(&self) -> String {
            "application/x-7z-compressed".into()
        }
        fn total_bytes(&self) -> u64 {
            3
        }
        fn received_bytes(&self) -> u64 {
            3
        }
        fn is_paused(&self) -> bool {
            false
        }
        fn can_resume(&self) -> bool {
            false
        }
        fn set_save_path(&self, path: &Path) {
            *self.path.lock().unwrap() = path.to_owned();
        }
        fn pause(&self) {}
        fn resume(&self) {}
        fn cancel(&self) {}
        fn on_update(&self, _: Box<dyn Fn(BrowserDownloadState) + Send + Sync>) {}
        fn on_done(&self, listener: Box<dyn Fn(BrowserDownloadState) + Send + Sync>) {
            *self.done.lock().unwrap() = Some(listener);
        }
    }

    #[test]
    fn a_download_of_a_site_keeps_its_page_and_leaves_no_empty_folder() {
        let f = fixture(post(&[]));
        let browser = Arc::new(FakeBrowser::default());
        let page = "https://gamebanana.com/mods/123456";
        let adopt = |source, page| f.manager.adopt_browser_download(source, "endfield", page, browser.clone());
        assert!(!adopt(Source::Gamebanana, "https://evil.test/").unwrap());
        assert!(adopt(Source::Gamebanana, page).unwrap());
        let file = browser.path.lock().unwrap().clone();
        assert!(file.ends_with("a_mod.7z"));
        std::fs::write(&file, "7z!").unwrap();
        browser.done.lock().unwrap().as_ref().unwrap()(BrowserDownloadState::Completed);
        let task = f.manager.tasks().unwrap().remove(0);
        assert_eq!((task.status, task.game_id.as_str()), (DownloadStatus::Completed, "endfield"));
        assert_eq!(f.manager.source_url_for(&file).as_deref(), Some(page));
        f.manager.delete(&task.task_id, true).unwrap();
        assert!(!file.parent().unwrap().exists());
    }
}
