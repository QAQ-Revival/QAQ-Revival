//! What browsing found in each Mod folder, so that only changed folders are read again.
//!
//! For browsing only. Launch, conflict checks and writes always read the files themselves.

use serde::de::DeserializeOwned;

use super::{
    appearance::{ScanOptions, ScanStats},
    files::Listing,
};
use crate::prelude::*;

/// One file for each kind of request, so that opening a character never waits for the whole
/// library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Library,
    Detail,
}

/// One folder to describe. `variant` stands for whatever else the answer depends on.
#[derive(Clone, Debug)]
pub struct Request {
    pub directory: PathBuf,
    pub variant: String,
}

pub struct Batch<T> {
    /// In the order of the requests.
    pub results: Vec<Result<T>>,
    pub stats: ScanStats,
}

/// Answers from the cache where the folder is as it was, and with `scan` where it is not.
/// `scan` runs on several threads and returns the listing it went through. `is_usable` can turn
/// a saved answer down.
pub fn batch<T: Serialize + DeserializeOwned + Send>(
    _lane: Lane,
    _options: ScanOptions<'_>,
    _requests: &[Request],
    _scan: impl Fn(usize) -> Result<(T, Listing)> + Sync,
    _is_usable: impl Fn(&T) -> bool + Sync,
) -> Batch<T> {
    todo!()
}

/// The `routes` of every saved answer that has them, by folder: the bundles an enabled Mod
/// replaces.
pub fn routes() -> Vec<(PathBuf, Vec<String>)> {
    todo!()
}
