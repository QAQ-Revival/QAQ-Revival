//! One line of the download list, whatever it is downloaded from.

use super::sites::definitions::Source;
use crate::{json_store, net::errors, prelude::*};

/// Sent for every change of the list.
pub static DOWNLOADS: Topic<DownloadEvent> = Topic::new();

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    /// A task is new or has changed.
    Changed(Box<DownloadTask>),
    /// Tasks left the list, by id.
    Removed(Vec<String>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    #[default]
    Queued,
    Checking,
    Downloading,
    Paused,
    Completed,
    Error,
    Canceled,
}

impl DownloadStatus {
    /// Nothing happens to the task any more unless the user asks for it.
    pub fn is_ended(self) -> bool {
        matches!(self, Self::Completed | Self::Error | Self::Canceled)
    }
    /// Waiting for its turn or being fetched.
    pub fn is_running(self) -> bool {
        matches!(self, Self::Queued | Self::Checking | Self::Downloading)
    }
    /// Whether the list offers to pause or go on.
    pub fn can_pause(self) -> bool {
        matches!(self, Self::Downloading | Self::Paused)
    }
    pub fn can_cancel(self) -> bool {
        self.is_running() || self == Self::Paused
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadAction {
    Pause,
    Resume,
    /// Stops the download. A MEGA share keeps what it has, a file is deleted.
    Cancel,
    Retry,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// An attachment of a post.
    #[default]
    Archive,
    Mega,
}

/// Failures the list explains in its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DownloadFault {
    NetworkFetchFailed,
    DownloadStalled,
}

impl DownloadFault {
    pub fn of(error: &Error) -> Option<Self> {
        if error_code(error) == Some(errors::STALLED) {
            return Some(Self::DownloadStalled);
        }
        errors::is_network_failure(error).then_some(Self::NetworkFetchFailed)
    }
}

#[derive(Clone, Debug, Default)]
pub struct DownloadTask {
    pub task_id: String,
    pub provider: Provider,
    pub source: Option<Source>,
    pub game_id: String,
    /// The loader picked for the later import, empty for the one that fits.
    pub loader: String,
    pub name: String,
    pub status: DownloadStatus,
    pub downloaded: u64,
    /// 0 when unknown.
    pub total: u64,
    /// 0 to 100.
    pub percent: f64,
    /// Bytes per second.
    pub speed: f64,
    /// How much was already there when the transfer started.
    pub resumed_bytes: u64,
    /// The finished file, or the folder of a MEGA download from the start.
    pub path: Option<PathBuf>,
    /// The finished download can go through the import review.
    pub can_import: bool,
    pub error: String,
    pub fault: Option<DownloadFault>,
    /// MEGA: the file being fetched, and how many there are.
    pub current_file: String,
    pub files_completed: u64,
    pub files_total: u64,
    pub files_scanned: u64,
    /// Milliseconds since 1970, as the other times.
    pub created_at: i64,
    pub updated_at: i64,
    /// When bytes began to arrive in this run of the program.
    pub started_at: Option<i64>,
}

impl DownloadTask {
    /// Slow for more than ten seconds: the list says that a proxy may help.
    pub fn is_slow(&self, now: i64) -> bool {
        const SLOW: f64 = 200. * 1024.;
        let started = self.started_at.unwrap_or(self.created_at);
        self.status == DownloadStatus::Downloading && started > 0 && now - started > 10_000 && self.speed < SLOW
    }

    /// The error in the words of the download list.
    pub fn error_text(&self) -> String {
        match self.fault.filter(|_| !self.error.is_empty()) {
            Some(DownloadFault::DownloadStalled) => t!("downloads.errors.stalled"),
            Some(DownloadFault::NetworkFetchFailed) => t!("downloads.errors.connection"),
            None => self.error.trim().to_owned(),
        }
    }
}

/// What clearing the list did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    /// The tasks that are gone, by id.
    pub removed: Vec<String>,
    /// Tasks that stay because their files could not be deleted, with the reason.
    pub failed: Vec<(String, String)>,
}

pub(super) fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Reads a saved list of tasks. A record that is not usable is left out, a damaged list is an error.
pub(super) fn read_records<T: serde::de::DeserializeOwned>(file: &Path) -> Result<Vec<T>> {
    // A copy that was cut short leaves this beside the file, see `json_store`.
    let mut marker = file.as_os_str().to_owned();
    marker.push(".copying");
    if !file.exists() && !Path::new(&marker).exists() {
        return Ok(Vec::new());
    }
    let records: Vec<Value> = json_store::read(file)?;
    Ok(records.into_iter().filter_map(|record| T::deserialize(record).ok()).collect())
}
