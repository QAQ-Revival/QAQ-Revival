//! Programs this executable becomes when started with `--helper <name> …`.

pub mod keys;

/// The argument that turns the manager into a helper.
pub const ARGUMENT: &str = "--helper";

/// Runs the helper this process was started as and returns its exit code. Call it first in `main`;
/// `None` means this is the manager.
pub fn run_if_requested() -> Option<i32> {
    let mut arguments = std::env::args().skip(1);
    if arguments.next().as_deref() != Some(ARGUMENT) {
        return None;
    }
    let name = arguments.next().unwrap_or_default();
    let arguments: Vec<String> = arguments.collect();
    Some(match name.as_str() {
        "keys" => keys::run(&arguments),
        "update" => crate::runtime::software_update::worker::run(&arguments),
        _ => 2,
    })
}
