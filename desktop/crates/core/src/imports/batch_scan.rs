//! Finding out what the files and folders chosen for an import hold.

use super::ImportItem;
use crate::prelude::*;

/// Archives larger than this are unpacked by the user.
pub const LARGE_ARCHIVE_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// Lists what can be installed from the given files and folders.
pub fn scan_paths(_paths: &[PathBuf]) -> Vec<ImportItem> {
    todo!()
}

/// Like [`scan_paths`] for the contents of one folder the user picked as a source.
pub fn scan_folder(_folder: &Path) -> Result<Vec<ImportItem>> {
    todo!()
}

pub fn is_large_archive(_file: &Path) -> bool {
    todo!()
}

/// Tells the user to unpack a large archive first.
pub fn large_archive_message(_file: &Path) -> String {
    todo!()
}

/// The folders that could be Mods of their own: at least two, and no script beside them.
pub fn multi_mod_folders(_folder: &Path) -> Vec<String> {
    todo!()
}

/// Whether a pack found in `source` could as well be a single Mod, because the folder is called
/// neither `Mods` nor anything else that settles it.
pub fn is_ambiguous_integrated(_source: &Path, _mods_folder: &Path) -> bool {
    todo!()
}
