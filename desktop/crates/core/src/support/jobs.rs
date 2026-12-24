//! The long-running work of the manager: builds, component updates, texture conversions.
//!
//! Each module keeps running its own work and only reports here; downloads have a list of their
//! own. The list lives in memory: every module already keeps what must survive a restart.
//!
//! ```ignore
//! let cancel = CancelToken::new();
//! jobs::track(JobSpec::new("component-update", "downloads.jobs.kinds.componentUpdate").value("name", name).cancel(&cancel), |job| {
//!     job.progress(JobProgress::phase("downloads.jobs.phases.download").of(done, total).bytes());
//!     job.log("line");
//!     Ok(())
//! })
//! ```

use std::{
    cmp::Reverse,
    collections::{BTreeMap, VecDeque},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::{error::is_canceled, events::Topic, task::CancelToken};

/// The whole list, newest first, after it changed. Progress is sent in batches.
pub static JOBS_CHANGED: Topic<Vec<Job>> = Topic::new();
/// New log lines of one job.
pub static JOB_LINES: Topic<JobLines> = Topic::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Running,
    Completed,
    Error,
    Canceled,
}

/// Where a job is. `phase` is a translation key and `values` its parameters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JobProgress {
    pub phase: String,
    pub values: BTreeMap<String, String>,
    pub done: u64,
    pub total: u64,
    /// `done` and `total` count bytes.
    pub bytes: bool,
}

impl JobProgress {
    pub fn phase(key: impl Into<String>) -> Self {
        Self { phase: key.into(), ..Self::default() }
    }
    pub fn value(mut self, name: &str, value: impl ToString) -> Self {
        self.values.insert(name.to_owned(), value.to_string());
        self
    }
    pub fn of(mut self, done: u64, total: u64) -> Self {
        (self.done, self.total) = (done, total);
        self
    }
    pub fn bytes(mut self) -> Self {
        self.bytes = true;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub kind: String,
    /// A translation key; `values` are its parameters.
    pub title: String,
    pub values: BTreeMap<String, String>,
    pub status: JobStatus,
    /// Milliseconds since 1970.
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub progress: Option<JobProgress>,
    pub error: String,
    pub cancelable: bool,
    pub log_count: usize,
}

/// Log lines. `end` counts every line the job has written, so a reader can drop lines it has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobLines {
    pub id: String,
    pub lines: Vec<String>,
    pub end: usize,
}

type CancelHook = Arc<dyn Fn() + Send + Sync>;

/// What a job is. The title is a translation key, so the panel follows the language in use.
#[derive(Clone, Default)]
pub struct JobSpec {
    kind: String,
    title: String,
    values: BTreeMap<String, String>,
    cancel: Option<CancelHook>,
}

impl JobSpec {
    pub fn new(kind: impl Into<String>, title: impl Into<String>) -> Self {
        Self { kind: kind.into(), title: title.into(), ..Self::default() }
    }
    pub fn value(mut self, name: &str, value: impl ToString) -> Self {
        self.values.insert(name.to_owned(), value.to_string());
        self
    }
    /// Lets the user stop the job through `token`.
    pub fn cancel(self, token: &CancelToken) -> Self {
        let token = token.clone();
        self.on_cancel(move || token.cancel())
    }
    /// Called once on a request to stop. The job still ends through its own outcome.
    pub fn on_cancel(mut self, stop: impl Fn() + Send + Sync + 'static) -> Self {
        self.cancel = Some(Arc::new(stop));
        self
    }
}

/// The running side of a job. An ended job takes no more progress, lines or outcomes.
#[derive(Clone)]
pub struct JobHandle {
    id: String,
    registry: Arc<Registry>,
}

impl JobHandle {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Replaces the way to stop the job, for work whose handle exists only once it has started.
    pub fn on_cancel(&self, stop: impl Fn() + Send + Sync + 'static) {
        let stop: CancelHook = Arc::new(stop);
        let requested = self.registry.change(&self.id, false, |entry| {
            entry.cancel = Some(stop.clone());
            entry.cancel_requested
        });
        if requested == Some(true) {
            stop();
        }
    }
    pub fn progress(&self, progress: JobProgress) {
        self.registry.change(&self.id, false, |entry| entry.job.progress = Some(progress));
    }
    /// Adds lines. Blank ones are left out.
    pub fn log(&self, text: impl AsRef<str>) {
        let line = |line: &str| line.chars().take(MAX_LINE).collect::<String>();
        let lines: Vec<String> = text.as_ref().lines().filter(|line| !line.trim().is_empty()).map(line).collect();
        if !lines.is_empty() {
            self.registry.write(&self.id, lines);
        }
    }
    pub fn succeed(&self) {
        self.registry.end(&self.id, JobStatus::Completed, String::new());
    }
    pub fn fail(&self, error: impl std::fmt::Display) {
        self.registry.end(&self.id, JobStatus::Error, format!("{error:#}"));
    }
    pub fn canceled(&self) {
        self.registry.end(&self.id, JobStatus::Canceled, String::new());
    }
}

/// Of the ended jobs only this many stay in the list.
const ENDED_LIMIT: usize = 40;
const LOG_LIMIT: usize = 500;
const MAX_LINE: usize = 2000;
const THROTTLE: Duration = Duration::from_millis(200);

struct Entry {
    job: Job,
    /// Jobs of the same millisecond keep their order.
    number: u64,
    cancel: Option<CancelHook>,
    cancel_requested: bool,
    lines: VecDeque<String>,
    written: usize,
}

impl Entry {
    fn summary(&self) -> Job {
        let running = self.job.status == JobStatus::Running;
        Job { cancelable: running && self.cancel.is_some() && !self.cancel_requested, log_count: self.lines.len(), ..self.job.clone() }
    }
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    started: u64,
    /// Lines that were not sent yet, per job.
    waiting: Vec<(String, Vec<String>)>,
    changed: bool,
    scheduled: bool,
}

struct Registry {
    state: Mutex<State>,
    ended_limit: usize,
    log_limit: usize,
    throttle: Duration,
    on_change: Box<dyn Fn(Vec<Job>) + Send + Sync>,
    on_lines: Box<dyn Fn(JobLines) + Send + Sync>,
}

impl State {
    fn list(&self) -> Vec<Job> {
        let mut entries: Vec<&Entry> = self.entries.iter().collect();
        entries.sort_by_key(|entry| Reverse((entry.job.started_at, entry.number)));
        entries.into_iter().map(Entry::summary).collect()
    }
    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.job.id == id)
    }
}

impl Registry {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes a running job. Progress and lines are sent in batches, a change of status at once.
    fn change<R>(self: &Arc<Self>, id: &str, at_once: bool, change: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        let mut state = self.lock();
        let entry = state.entry(id).filter(|entry| entry.job.status == JobStatus::Running)?;
        let result = change(entry);
        self.changed(state, at_once);
        Some(result)
    }

    fn changed(self: &Arc<Self>, mut state: MutexGuard<'_, State>, at_once: bool) {
        state.changed = true;
        if at_once || self.throttle.is_zero() {
            drop(state);
            self.flush();
        } else if !std::mem::replace(&mut state.scheduled, true) {
            drop(state);
            let registry = self.clone();
            super::task::Timer::after("jobs", self.throttle, move || registry.flush()).forget();
        }
    }

    fn flush(&self) {
        // One sender at a time, so listeners never see an older list after a newer one.
        static SENDING: Mutex<()> = Mutex::new(());
        let _sending = SENDING.lock().unwrap_or_else(PoisonError::into_inner);
        let (lines, list) = {
            let mut state = self.lock();
            state.scheduled = false;
            let waiting = std::mem::take(&mut state.waiting);
            let lines: Vec<JobLines> = waiting
                .into_iter()
                .map(|(id, lines)| JobLines { end: state.entry(&id).map_or(0, |entry| entry.written), id, lines })
                .collect();
            (lines, std::mem::take(&mut state.changed).then(|| state.list()))
        };
        lines.into_iter().for_each(|lines| (self.on_lines)(lines));
        list.into_iter().for_each(|list| (self.on_change)(list));
    }

    fn start(self: &Arc<Self>, spec: JobSpec) -> JobHandle {
        let mut state = self.lock();
        state.started += 1;
        let (now, number) = (Utc::now().timestamp_millis(), state.started);
        let job = Job {
            id: format!("job-{now}-{number}"),
            kind: spec.kind,
            title: spec.title,
            values: spec.values,
            status: JobStatus::Running,
            started_at: now,
            ended_at: None,
            progress: None,
            error: String::new(),
            cancelable: false,
            log_count: 0,
        };
        let id = job.id.clone();
        state.entries.push(Entry { job, number, cancel: spec.cancel, cancel_requested: false, lines: VecDeque::new(), written: 0 });
        self.changed(state, true);
        JobHandle { id, registry: self.clone() }
    }

    fn write(self: &Arc<Self>, id: &str, lines: Vec<String>) {
        let mut state = self.lock();
        let Some(entry) = state.entry(id).filter(|entry| entry.job.status == JobStatus::Running) else { return };
        entry.written += lines.len();
        entry.lines.extend(lines.iter().cloned());
        let excess = entry.lines.len().saturating_sub(self.log_limit);
        entry.lines.drain(..excess);
        match state.waiting.iter_mut().find(|waiting| waiting.0 == id) {
            Some(waiting) => waiting.1.extend(lines),
            None => state.waiting.push((id.to_owned(), lines)),
        }
        self.changed(state, false);
    }

    fn end(self: &Arc<Self>, id: &str, status: JobStatus, error: String) {
        let mut state = self.lock();
        let Some(entry) = state.entry(id).filter(|entry| entry.job.status == JobStatus::Running) else { return };
        // The failure a request to stop causes is that stop.
        entry.job.status = if entry.cancel_requested && status == JobStatus::Error { JobStatus::Canceled } else { status };
        entry.job.error = if entry.job.status == JobStatus::Error { error } else { String::new() };
        entry.job.ended_at = Some(Utc::now().timestamp_millis());
        entry.cancel = None;
        let mut ended: Vec<_> =
            state.entries.iter().filter_map(|entry| entry.job.ended_at.map(|time| (time, entry.number))).collect();
        ended.sort_unstable_by_key(|ended| Reverse(*ended));
        let dropped: Vec<u64> = ended.iter().skip(self.ended_limit).map(|ended| ended.1).collect();
        state.entries.retain(|entry| !dropped.contains(&entry.number));
        self.changed(state, true);
    }

    fn cancel(self: &Arc<Self>, id: &str) -> bool {
        let stop = {
            let mut state = self.lock();
            let Some(entry) = state.entry(id).filter(|entry| entry.job.status == JobStatus::Running && !entry.cancel_requested) else {
                return false;
            };
            let Some(stop) = entry.cancel.clone() else { return false };
            entry.cancel_requested = true;
            stop
        };
        stop();
        self.changed(self.lock(), true);
        true
    }

    fn remove(self: &Arc<Self>, ended: impl Fn(&Job) -> bool) -> usize {
        let mut state = self.lock();
        let before = state.entries.len();
        state.entries.retain(|entry| entry.job.status == JobStatus::Running || !ended(&entry.job));
        let removed = before - state.entries.len();
        if removed > 0 {
            self.changed(state, true);
        }
        removed
    }

    fn lines(&self, id: &str) -> JobLines {
        let mut state = self.lock();
        let Some(entry) = state.entry(id) else { return JobLines { id: id.to_owned(), ..JobLines::default() } };
        JobLines { id: id.to_owned(), lines: entry.lines.iter().cloned().collect(), end: entry.written }
    }

    fn track<T>(self: &Arc<Self>, spec: JobSpec, work: impl FnOnce(&JobHandle) -> Result<T>) -> Result<T> {
        /// Work that panics must not leave a job running forever.
        struct Ended(JobHandle);
        impl Drop for Ended {
            fn drop(&mut self) {
                self.0.fail("panic");
            }
        }
        let job = Ended(self.start(spec));
        let result = work(&job.0);
        match &result {
            Ok(_) => job.0.succeed(),
            Err(error) if is_canceled(error) => job.0.canceled(),
            Err(error) => job.0.fail(error),
        }
        result
    }
}

fn registry() -> &'static Arc<Registry> {
    static REGISTRY: LazyLock<Arc<Registry>> = LazyLock::new(|| {
        Arc::new(Registry {
            state: Mutex::default(),
            ended_limit: ENDED_LIMIT,
            log_limit: LOG_LIMIT,
            throttle: THROTTLE,
            on_change: Box::new(|jobs| JOBS_CHANGED.emit(jobs)),
            on_lines: Box::new(|lines| JOB_LINES.emit(lines)),
        })
    });
    &REGISTRY
}

pub fn start(spec: JobSpec) -> JobHandle {
    registry().start(spec)
}

/// Runs `work` as a job. It ends as completed, failed or canceled with the work, whose result
/// passes through.
pub fn track<T>(spec: JobSpec, work: impl FnOnce(&JobHandle) -> Result<T>) -> Result<T> {
    registry().track(spec, work)
}

pub fn list() -> Vec<Job> {
    registry().lock().list()
}

pub fn log(id: &str) -> JobLines {
    registry().lines(id)
}

/// False when the job has ended, cannot be stopped or was already asked to.
pub fn cancel(id: &str) -> bool {
    registry().cancel(id)
}

/// Drops an ended job from the list.
pub fn remove(id: &str) -> bool {
    registry().remove(|job| job.id == id) > 0
}

/// Drops every ended job and returns how many there were.
pub fn clear() -> usize {
    registry().remove(|_| true)
}

pub fn running() -> usize {
    registry().lock().entries.iter().filter(|entry| entry.job.status == JobStatus::Running).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    type Seen<T> = Arc<Mutex<Vec<T>>>;

    fn registry(ended_limit: usize, log_limit: usize, throttle: u64) -> (Arc<Registry>, Seen<Vec<Job>>, Seen<JobLines>) {
        let (changes, lines): (Seen<Vec<Job>>, Seen<JobLines>) = Default::default();
        let (to_changes, to_lines) = (changes.clone(), lines.clone());
        let registry = Registry {
            state: Mutex::default(),
            ended_limit,
            log_limit,
            throttle: Duration::from_millis(throttle),
            on_change: Box::new(move |jobs| to_changes.lock().unwrap().push(jobs)),
            on_lines: Box::new(move |lines| to_lines.lock().unwrap().push(lines)),
        };
        (Arc::new(registry), changes, lines)
    }

    #[test]
    fn a_job_reports_until_it_ends() {
        let (jobs, _, lines) = registry(40, 500, 0);
        let job = jobs.start(JobSpec::new("build", "title").value("name", "x"));
        job.progress(JobProgress::phase("phase").of(3, 10));
        job.log("first\r\nsecond\n\n");
        assert_eq!(jobs.lock().list()[0].progress, Some(JobProgress::phase("phase").of(3, 10)));
        let expected = JobLines { id: job.id().into(), lines: vec!["first".into(), "second".into()], end: 2 };
        assert_eq!(lines.lock().unwrap().last(), Some(&expected));
        job.succeed();
        job.log("late");
        job.fail("late");
        let ended = &jobs.lock().list()[0];
        assert_eq!((ended.status, ended.cancelable, ended.log_count), (JobStatus::Completed, false, 2));
        assert!(ended.ended_at.is_some());
        assert_eq!(jobs.lines(job.id()), expected);
    }

    #[test]
    fn tracked_work_decides_how_its_job_ends() {
        let (jobs, ..) = registry(40, 500, 0);
        let status = || jobs.lock().list()[0].clone();
        assert!(jobs.track(JobSpec::new("a", "t"), |_| Err::<(), _>(anyhow!("checksum mismatch"))).is_err());
        assert_eq!((status().status, status().error), (JobStatus::Error, "checksum mismatch".to_owned()));
        assert_eq!(jobs.track(JobSpec::new("a", "t"), |_| Ok(42)).unwrap(), 42);
        assert_eq!(status().status, JobStatus::Completed);
        let token = CancelToken::new();
        let spec = JobSpec::new("a", "t").cancel(&token);
        let result = jobs.track(spec, |job| {
            assert!(jobs.lock().list()[0].cancelable);
            assert!(jobs.cancel(job.id()));
            token.check()
        });
        assert!(is_canceled(&result.unwrap_err()));
        assert_eq!((status().status, status().error), (JobStatus::Canceled, String::new()));
    }

    #[test]
    fn a_request_to_stop_reaches_a_job_once_and_its_failure_counts_as_canceled() {
        let (jobs, ..) = registry(40, 500, 0);
        let plain = jobs.start(JobSpec::new("a", "t"));
        assert!(!jobs.cancel(plain.id()), "there is no way to stop it");
        let job = jobs.start(JobSpec::new("a", "t"));
        let calls = Arc::new(Mutex::new(0));
        job.on_cancel({
            let (job, calls) = (job.clone(), calls.clone());
            move || {
                *calls.lock().unwrap() += 1;
                job.fail("worker exited");
            }
        });
        assert!(jobs.cancel(job.id()));
        assert!(!jobs.cancel(job.id()));
        assert_eq!(*calls.lock().unwrap(), 1);
        let ended = jobs.lock().list().into_iter().find(|item| item.id == job.id()).unwrap();
        assert_eq!((ended.status, ended.error.as_str()), (JobStatus::Canceled, ""));
    }

    #[test]
    fn old_ended_jobs_drop_off_and_logs_are_capped() {
        let (jobs, ..) = registry(2, 3, 0);
        let running = jobs.start(JobSpec::new("a", "t"));
        let ended: Vec<_> = (0..3)
            .map(|_| {
                let job = jobs.start(JobSpec::new("b", "t"));
                job.succeed();
                job.id().to_owned()
            })
            .collect();
        let ids = || jobs.lock().list().into_iter().map(|job| job.id).collect::<Vec<_>>();
        assert_eq!(ids(), [ended[2].as_str(), &ended[1], running.id()]);
        assert_eq!(jobs.remove(|job| job.id == running.id()), 0);
        running.log("1\n2\n3\n4\n5");
        assert_eq!(jobs.lines(running.id()), JobLines { id: running.id().into(), lines: vec!["3".into(), "4".into(), "5".into()], end: 5 });
        assert_eq!(jobs.remove(|_| true), 2);
        assert_eq!(ids(), [running.id()]);
    }

    #[test]
    fn progress_is_sent_in_batches_and_an_outcome_at_once() {
        let (jobs, changes, lines) = registry(40, 500, 300);
        let job = jobs.start(JobSpec::new("a", "t"));
        job.progress(JobProgress::default().of(1, 4));
        job.progress(JobProgress::default().of(2, 4));
        job.log("one");
        job.log("two");
        assert_eq!(changes.lock().unwrap().len(), 1);
        crate::support::testing::wait_until(|| changes.lock().unwrap().len() > 1);
        assert_eq!(changes.lock().unwrap().len(), 2);
        assert_eq!(changes.lock().unwrap()[1][0].progress, Some(JobProgress::default().of(2, 4)));
        assert_eq!(lines.lock().unwrap().len(), 1);
        job.succeed();
        assert_eq!(changes.lock().unwrap().last().unwrap()[0].status, JobStatus::Completed);
    }
}
