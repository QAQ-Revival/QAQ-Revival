//! Mod sites, downloads, and what developer mode asks of the QAQM server.

/// A regular expression compiled once, where it is used.
macro_rules! pattern {
    ($text:expr) => {{
        static PATTERN: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($text).expect("a valid pattern"));
        &*PATTERN
    }};
}

pub mod access;
pub mod archive_downloads;
pub mod archive_media;
pub mod cache_sources;
pub mod center;
pub mod download_task;
pub mod downloads;
mod lenient;
pub mod mega;
pub mod pawchive;
pub mod post_links;
pub mod server;
pub mod settings;
pub mod sites;

pub use center::{initialize, shutdown};
