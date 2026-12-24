//! Publishes one Mod with the developer kit's `publish_mod_cli.py`.

use super::script::LogLevel;
use crate::prelude::*;

/// What is done with a Mod. A plain publish has no `--mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PublishMode {
    #[default]
    Publish,
    /// Adds missing links to a published Mod.
    SupplementLink,
    /// Repeats only the direct download upload.
    RetryR2,
}

#[derive(Clone, Debug, Default)]
pub struct PublishRequest {
    /// From [`new_task_id`]; made here when empty.
    pub task_id: String,
    pub mode: PublishMode,
    /// Found by character and Mod name when missing.
    pub mod_folder: Option<PathBuf>,
    pub character_name: String,
    pub mod_name: String,
    pub version: String,
    pub game_version: String,
    pub game_id: String,
    /// `d3d` or `pak`.
    pub mod_mode: String,
    pub description: String,
    pub author: String,
    pub source_url: String,
    pub is_nsfw: bool,
    pub use_adult_image_host: bool,
    pub tag_ids: Vec<String>,
    pub python_path: String,
    pub winrar_path: String,
    pub mod_id: Option<u64>,
    pub providers: Vec<String>,
    pub baidu_link: String,
    pub quark_link: String,
}

/// Where a Mod was published.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublishLinks {
    pub mod_id: Option<u64>,
    pub baidu: String,
    pub quark: String,
    pub direct_install: Option<bool>,
    pub cdn_object_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PublishStep {
    Progress { step: u32, total: u32, message: String },
    Log { message: String, level: LogLevel },
    Success { message: String, links: PublishLinks },
    Failure { message: String },
    Finished { exit_code: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishUpdate {
    pub task_id: String,
    pub step: PublishStep,
}

pub static PUBLISH: Topic<PublishUpdate> = Topic::new();

pub fn new_task_id() -> String {
    todo!()
}

/// Starts publishing and returns the task's id; [`PUBLISH`] tells how it goes.
pub fn publish(_request: PublishRequest) -> Result<String> {
    todo!()
}

pub fn cancel(_task_id: &str) -> Result<()> {
    todo!()
}

/// The keys under which this computer published a Mod of the market. The server knows a
/// publisher by them. Empty when the Mod is not in the library.
pub fn market_publish_keys(
    _mod_id: u64,
    _game_id: Option<&str>,
    _character_name: Option<&str>,
    _mod_name: Option<&str>,
) -> Result<Vec<String>> {
    todo!()
}

/// The cover of a Mod as a `data:` address.
pub fn mod_preview(_mod_folder: &Path) -> Result<Option<String>> {
    todo!()
}
