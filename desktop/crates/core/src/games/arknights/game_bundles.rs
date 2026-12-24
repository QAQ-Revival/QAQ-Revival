//! The game's own bundles by logical path, found the way the tools find them. Only ever read.

use crate::prelude::*;

/// A bundle's file with what identifies its contents.
#[derive(Clone, Debug, PartialEq)]
pub struct BundleFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: f64,
}

/// The file the game loads for a logical bundle.
pub fn game_bundle(game_path: &Path, bundle: &str) -> Option<PathBuf> {
    let _ = (game_path, bundle);
    todo!()
}

/// Every logical bundle the game lists below a folder, `arts/ui/namecardskin/`, in the order
/// people count. The empty prefix gives all of them, unsorted. Reads two list files, no folders.
pub fn game_bundles(game_path: &Path, prefix: &str) -> Vec<String> {
    let _ = (game_path, prefix);
    todo!()
}

pub fn bundle_file(game_path: &Path, bundle: &str) -> Option<BundleFile> {
    let _ = (game_path, bundle);
    todo!()
}
