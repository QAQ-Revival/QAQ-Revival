//! Operations of the developer kit on many published Mods at once.

use super::script::LogLevel;
use crate::prelude::*;

/// What `batch_cloud_ops.py` is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatchMode {
    Upload,
    SyncUpload,
    Replace,
    ListCloud,
    CheckLinks,
    FixLinks,
    DetectGhosts,
    DeleteMods,
}

#[derive(Clone, Debug, Default)]
pub struct BatchRequest {
    pub mode: Option<BatchMode>,
    /// The active game when empty is `endfield`, as the script expects.
    pub game_id: String,
    /// The Mods folder of the active game when missing.
    pub mods_dir: Option<PathBuf>,
    pub characters: Vec<String>,
    pub password: String,
    pub force: bool,
    pub python_path: String,
    pub mod_ids: Vec<u64>,
    pub mod_names: Vec<String>,
}

/// A published Mod in an answer of the script. Which fields are filled depends on the operation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudItem {
    pub id: u64,
    pub char: String,
    pub name: String,
    pub status: String,
    pub reason: String,
    pub baidu_broken: bool,
    pub quark_broken: bool,
    pub image_url: String,
    pub pinned: bool,
}

/// One failed Mod of a batch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchFailure {
    pub name: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BatchUpdate {
    Progress { current: u32, total: u32, message: String },
    Log { message: String, level: LogLevel },
    /// The Mods a listing or a check found.
    Items { ghosts: bool, items: Vec<CloudItem> },
    Result { success: u32, errors: u32, failures: Vec<BatchFailure> },
    Finished { exit_code: i32 },
}

pub static BATCH_CLOUD: Topic<BatchUpdate> = Topic::new();

/// Starts a batch and returns at once; [`BATCH_CLOUD`] tells how it goes.
pub fn start_batch(_request: BatchRequest) -> Result<()> {
    todo!()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageUpload {
    pub id: u64,
    pub name: String,
    /// Why it was skipped or failed.
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MissingImages {
    /// Published Mods without an image.
    pub total: usize,
    pub filled: Vec<ImageUpload>,
    pub skipped: Vec<ImageUpload>,
    pub failed: Vec<ImageUpload>,
}

/// Uploads the local preview of every published Mod that has no image.
pub fn fill_missing_images(_admin_key: &str, _server_url: Option<&str>) -> Result<MissingImages> {
    todo!()
}
