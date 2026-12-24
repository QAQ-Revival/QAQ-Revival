//! The long-running `ArknightsTools --serve` that answers previews, so that a click does not pay
//! for starting it. Separate from the tools that build and deploy, which run once per request.

use crate::prelude::*;

/// Requests run one at a time: what the user asked for first, then what a page prepares ahead,
/// then card pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    #[default]
    User,
    Prefetch,
    Background,
}

/// Sends a request and waits for its answer.
pub fn request(payload: Value, priority: Priority) -> Result<Value> {
    let _ = (payload, priority);
    todo!()
}

/// Stops the tools when the manager closes.
pub fn stop() {
    todo!()
}
