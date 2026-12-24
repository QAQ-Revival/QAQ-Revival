//! Passwords an archive's author wrote down next to it.

use crate::prelude::*;

/// Candidates from the file name, the ZIP comment, unencrypted notes in the archive and named
/// notes beside it, at most eight, most likely first.
pub fn supplied(_archive: &Path) -> Result<Vec<String>> {
    todo!()
}
