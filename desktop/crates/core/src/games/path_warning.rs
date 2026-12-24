//! Warns about Mods folders inside the installation, which an update of the manager would remove.

use crate::prelude::*;

/// Inside the installation folder, but not in its `data`.
pub fn is_dangerous(path: &Path) -> bool {
    let install = paths::install_dir();
    paths::is_inside(path, install) && !paths::is_inside(path, install.join("data"))
}

/// Shows the warning when a configured folder is in danger. True when it was shown.
pub fn warn_at_start() -> bool {
    todo!()
}
