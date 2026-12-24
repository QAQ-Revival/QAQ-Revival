//! Tags and notes our own converters once wrote into Arknights packages.

use crate::prelude::*;

/// The rule that hides them for the package in `payload`, a private import folder. Nothing when
/// the package does not prove that a converter wrote them: an author's tags stay as they are.
pub fn import_rule(_payload: &Path, _destination: &Path) -> Option<Value> {
    todo!()
}
