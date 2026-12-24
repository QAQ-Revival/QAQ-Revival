//! Operations of the developer kit on many published Mods at once.

use std::collections::BTreeMap;

use super::script::{self, LogLevel, ScriptOutput, ScriptRun};
use crate::prelude::*;

/// What `batch_cloud_ops.py` is asked to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchMode {
    #[default]
    Upload,
    SyncUpload,
    Replace,
    ListCloud,
    CheckLinks,
    FixLinks,
    DetectGhosts,
    DeleteMods,
}

impl BatchMode {
    fn argument(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::SyncUpload => "sync-upload",
            Self::Replace => "replace",
            Self::ListCloud => "list-cloud",
            Self::CheckLinks => "check-links",
            Self::FixLinks => "fix-links",
            Self::DetectGhosts => "detect-ghosts",
            Self::DeleteMods => "delete-mods",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BatchRequest {
    pub mode: BatchMode,
    /// `endfield` when empty.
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
#[derive(Clone, Debug, Default, PartialEq)]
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

impl CloudItem {
    fn read(item: &Map<String, Value>) -> Self {
        let text = |name| script::text(item, name);
        let flag = |name: &str| item.get(name).and_then(Value::as_bool).unwrap_or(false);
        Self {
            id: script::id(item, "id").unwrap_or(0),
            char: text("char"),
            name: text("name"),
            status: text("status"),
            reason: text("reason"),
            baidu_broken: flag("baiduBroken"),
            quark_broken: flag("quarkBroken"),
            image_url: text("imageUrl"),
            pinned: flag("pinned"),
        }
    }
}

/// One failed Mod of a batch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchFailure {
    pub char: String,
    pub name: String,
    pub error: String,
}

impl BatchFailure {
    fn read_all(list: Value) -> Vec<Self> {
        let list = list.as_array().cloned().unwrap_or_default();
        list.iter()
            .map(|item| match item {
                Value::Object(item) => Self {
                    char: script::text(item, "char"),
                    name: script::text(item, "mod"),
                    error: script::text(item, "error"),
                },
                item => Self { error: item.as_str().unwrap_or_default().to_owned(), ..Default::default() },
            })
            .collect()
    }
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

fn update(output: ScriptOutput) -> Option<BatchUpdate> {
    Some(match output {
        ScriptOutput::Log { message, level } => BatchUpdate::Log { message, level },
        ScriptOutput::Finished { exit_code } => BatchUpdate::Finished { exit_code },
        ScriptOutput::Message(mut message) => {
            let text = script::text(&message, "message");
            match script::text(&message, "type").as_str() {
                "progress" => BatchUpdate::Progress {
                    current: script::count(&message, "current"),
                    total: script::count(&message, "total"),
                    message: text,
                },
                "log" => BatchUpdate::Log { message: text, level: script::level(&message) },
                "error" => BatchUpdate::Log { message: text, level: LogLevel::Error },
                "result" => match message.remove("items") {
                    Some(Value::Array(items)) => BatchUpdate::Items {
                        ghosts: script::text(&message, "mode") == "ghosts",
                        items: items.iter().filter_map(Value::as_object).map(CloudItem::read).collect(),
                    },
                    _ => BatchUpdate::Result {
                        success: script::count(&message, "success"),
                        errors: script::count(&message, "errors"),
                        failures: message.remove("errorList").map(BatchFailure::read_all).unwrap_or_default(),
                    },
                },
                _ => return None,
            }
        }
    })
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
