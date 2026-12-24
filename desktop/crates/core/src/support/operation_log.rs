//! What the user did, in the log: every operation that changes something, and every failure.

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

/// Runs an operation of the interface and records how it went.
///
/// `channel` is the name the operation had as an IPC channel, such as `toggle-mod` or
/// `batch:add-mods`: it decides the area and the title, and reading operations are recorded only
/// when they fail. Of `input` and the result, the fields that identify what was touched are kept.
/// A result with a `results` list of `{ success, needsPassword }` is counted.
///
/// ```ignore
/// pub fn delete_mod(request: DeleteMod) -> Result<Deleted> {
///     operation_log::observe("delete-mod", &request.clone(), || mods::remove::delete(request))
/// }
/// ```
pub fn observe<T: Serialize>(_channel: &str, _input: &impl Serialize, _work: impl FnOnce() -> Result<T>) -> Result<T> {
    todo!()
}

/// One changed setting, for the log. Containers are described by their size.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub field: String,
    pub from: Value,
    pub to: Value,
}

/// What changed between two configurations, without anything secret.
pub fn configuration_diff(_before: &Value, _after: &Value) -> Vec<Change> {
    todo!()
}
