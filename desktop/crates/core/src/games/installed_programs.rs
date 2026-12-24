//! What Windows lists as installed, and Steam's libraries: where a program put itself when it is not in a usual folder.

use crate::prelude::*;

/// The folder an uninstall entry of that exact key name records.
pub fn install_folder(_key: &str) -> Option<PathBuf> {
    todo!()
}

/// The installation folder of a Steam app in any library.
pub fn steam_folder(_app_id: &str) -> Option<PathBuf> {
    todo!()
}
