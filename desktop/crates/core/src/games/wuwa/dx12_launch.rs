//! The part of a DX12 start that has to outlive the manager.
//!
//! The game rewrites `Engine.ini` while it starts. The helper keeps the file read-only through that
//! phase and gives it back its attribute afterwards, also when the manager is closed meanwhile.

use crate::prelude::*;

/// The helper's name behind `--helper`. Its argument is the request file.
pub const HELPER: &str = "wuwa-dx12-launch";

/// Runs the helper to its end. The outcome goes into the request's result file.
pub fn run_helper(_request: &Path) -> Result<()> {
    todo!()
}
