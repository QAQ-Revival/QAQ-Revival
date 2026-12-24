//! The name a Mod gets from its archive.

use crate::prelude::*;

/// The file name without its extension. The key the download cache puts in front is dropped, but
/// only for files in our caches: elsewhere the same shape is part of the author's name.
pub fn mod_archive_name(_file: &Path) -> String {
    todo!()
}
