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
    collections::BTreeMap,
    sync::Arc,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{events::Topic, task::CancelToken};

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
}

impl JobHandle {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Replaces the way to stop the job, for work whose handle exists only once it has started.
    pub fn on_cancel(&self, _stop: impl Fn() + Send + Sync + 'static) {
        todo!()
    }
    pub fn progress(&self, _progress: JobProgress) {
        todo!()
    }
    pub fn log(&self, _text: impl AsRef<str>) {
        todo!()
    }
    pub fn succeed(&self) {
        todo!()
    }
    pub fn fail(&self, _error: impl std::fmt::Display) {
        todo!()
    }
    pub fn canceled(&self) {
        todo!()
    }
}

pub fn start(_spec: JobSpec) -> JobHandle {
    todo!()
}

/// Runs `work` as a job. It ends as completed, failed or canceled with the work, whose result
/// passes through.
pub fn track<T>(_spec: JobSpec, _work: impl FnOnce(&JobHandle) -> Result<T>) -> Result<T> {
    todo!()
}

pub fn list() -> Vec<Job> {
    todo!()
}

pub fn log(_id: &str) -> JobLines {
    todo!()
}

/// False when the job has ended, cannot be stopped or was already asked to.
pub fn cancel(_id: &str) -> bool {
    todo!()
}

/// Drops an ended job from the list.
pub fn remove(_id: &str) -> bool {
    todo!()
}

/// Drops every ended job and returns how many there were.
pub fn clear() -> usize {
    todo!()
}

pub fn running() -> usize {
    todo!()
}
