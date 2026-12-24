//! Folders archives are unpacked to before their contents are known.

use crate::prelude::*;

/// Creates `folder_name` (it starts with `.qaqm-`) in the download cache, on the drive of
/// `anchor` or in the system's temporary folder, whichever can be written first.
pub fn root_near(_anchor: &Path, _folder_name: &str) -> Result<PathBuf> {
    todo!()
}

/// Whether an unpacking program stopped because the drive is full.
pub fn is_disk_space_error(_message: &str) -> bool {
    todo!()
}
