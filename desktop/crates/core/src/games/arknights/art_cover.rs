//! Covers of single pictures: a name card, or the picture a story shows of an album.

use super::story_index::Album;
use crate::{characters::images::ImageSource, prelude::*};

/// The file of a Mod that shows `bundle` best, for a story the one that appears in it. Nothing
/// when the user chose a cover or the bundle is no such picture.
pub fn cover_file(folder: &Path, bundle: &str, story: Option<(&str, &Album)>) -> Result<Option<PathBuf>> {
    let _ = (folder, bundle, story);
    todo!()
}

/// A small copy of a picture. Kept in memory for the pictures last shown.
pub fn thumbnail(file: &Path) -> Result<ImageSource> {
    let _ = file;
    todo!()
}
