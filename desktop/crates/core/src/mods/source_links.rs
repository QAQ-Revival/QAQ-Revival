//! The page a Mod was downloaded from.
//!
//! Download managers register a lookup from a finished download's file to the page it came from.
//! Installs then store that page as the Mod's `sourceUrl`; files with no known page store nothing.

use crate::prelude::*;

/// Keeps a lookup registered until dropped. [`Registration::forget`] keeps it for good.
#[must_use = "the lookup is removed when the registration is dropped"]
pub struct Registration(u64);

impl Registration {
    pub fn forget(self) {
        std::mem::forget(self);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.0;
        todo!()
    }
}

/// The public page behind an address, or nothing: a file host, a search, an account page or any
/// other site is not a source. `source` limits it to one site, by the ids the market uses.
/// Queries and unknown fragments, which may carry keys, are removed.
pub fn public_page(_address: &str, _source: Option<&str>) -> Option<String> {
    todo!()
}

/// Identifies the file at a path, because a path may be used again after the cache was cleared:
/// `dev:ino:size:mtimeNs:ctimeNs` as Node writes it. Nothing when there is no file.
pub fn file_stamp(_file: &Path) -> Option<String> {
    todo!()
}

/// `resolve` returns the page a downloaded file came from.
pub fn register_source_resolver(_resolve: impl Fn(&Path) -> Option<String> + Send + Sync + 'static) -> Registration {
    todo!()
}

/// The page of a downloaded file. Nothing when the lookups disagree.
pub fn source_url_for(_file: &Path) -> Option<String> {
    todo!()
}

/// Stores the page of `file` in the Mods installed from it that have none yet.
pub fn record_source_url(_file: &Path, _mod_dirs: &[PathBuf]) -> Option<String> {
    todo!()
}

/// The page to show for a Mod.
pub fn read_source_url(metadata: &super::metadata::Metadata) -> Option<String> {
    public_page(metadata.text("sourceUrl"), None)
}
