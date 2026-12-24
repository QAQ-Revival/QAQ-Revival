//! What browsing found in each Mod folder, so that only changed folders are read again.
//!
//! For browsing only. Launch, conflict checks and writes always read the files themselves.

use serde::de::DeserializeOwned;

use super::files::Listing;
use crate::prelude::*;

/// One file for each kind of request, so that opening a character never waits for the whole
/// library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Library,
    Detail,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub reused: usize,
    pub scanned: usize,
    /// Some answers were taken over without looking at the folders.
    pub provisional: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BatchOptions<'a> {
    /// Takes saved answers over without looking at the folders.
    pub fast: bool,
    /// The library when the request covers all of it: entries of folders that are gone are dropped.
    pub library: Option<&'a Path>,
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
    pub stats: CacheStats,
}

/// Answers from the cache where the folder is as it was, and with `scan` where it is not.
/// `scan` runs on several threads and returns the listing it went through. `is_usable` can turn
/// a saved answer down.
pub fn batch<T: Serialize + DeserializeOwned + Send>(
    _lane: Lane,
    _options: BatchOptions<'_>,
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
