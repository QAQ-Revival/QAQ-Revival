//! The upstream's releases of EFMI's Vulkan runtime.

use crate::prelude::*;

/// The release in use, beside the newest one the last check found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialUpdates {
    pub checked_at: Option<String>,
    pub error: Option<String>,
    pub version: String,
    pub available: Option<String>,
    pub update_available: bool,
}
