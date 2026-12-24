//! What a Mod holds, by part.

use crate::prelude::*;

/// The kinds of file the PC client's loader takes. The extension is in lower case with its dot.
pub fn is_loadable(extension: &str) -> bool {
    matches!(extension, ".png" | ".skel" | ".atlas" | ".json")
}

/// The parts a package of the older layout had switched on, in one spelling and sorted.
pub fn normalize(_keys: &[String]) -> Result<Vec<String>> {
    todo!()
}

/// Filing keeps an import together when even one loadable resource is unassigned. A part's card
/// is no authority to delete the other resources in that folder.
pub fn can_remove_part(_directory: &Path, _key: &str) -> Result<bool> {
    todo!()
}
