//! Pictures of posts, kept on the disk.

use std::sync::Arc;

use super::definitions::Source;
use crate::prelude::*;

/// A picture of a post.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteImage {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Where the pictures are kept. Everything in it can be deleted at any time.
pub fn folder() -> PathBuf {
    paths::profile_dir().join("site-images")
}

/// A picture of a post that was listed before.
pub fn image(_source: Source, _game_id: &str, _url: &str) -> Result<Arc<SiteImage>> {
    todo!()
}
