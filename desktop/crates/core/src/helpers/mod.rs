//! Programs this executable becomes when started with `--helper <name> …`.

pub mod keys;

use std::path::Path;

use crate::games::wuwa::dx12::launch as dx12_launch;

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
        "tray" => crate::desktop::tray::run_helper(),
        "update" => crate::runtime::software_update::worker::run(&arguments),
        dx12_launch::HELPER => match arguments.first() {
            Some(request) => dx12_launch::run_helper(Path::new(request)).map_or(1, |()| 0),
            None => 2,
        },
        _ => 2,
    })
}
