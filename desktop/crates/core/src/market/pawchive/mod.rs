//! Pawchive and Kemono: authors, their posts, and the favourites that are checked for updates.

use std::{collections::BTreeMap, sync::Once, time::Duration};

use super::sites::{
    definitions::Source,
    post::{Creator, Post, PostRef},
};
use crate::prelude::*;

mod records;
mod service;
mod site;

use service::archive;

/// Sent after the favourites changed and when a check starts or ends.
#[derive(Clone, Debug)]
pub struct ArchiveStateChanged {
    pub source: Source,
    /// The error is one of a daily check.
    pub state: Result<ArchiveState, String>,
}

pub static ARCHIVE_STATE_CHANGED: Topic<ArchiveStateChanged> = Topic::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanOperation {
    Favorite,
    Check,
}

/// How far reading the posts of the favourites got.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveProgress {
    pub source: Source,
    pub operation: ScanOperation,
    pub completed_authors: usize,
    pub total_authors: usize,
    pub author: String,
    pub pages: usize,
    pub posts: usize,
    /// This author is finished.
    pub done: bool,
}

pub static ARCHIVE_PROGRESS: Topic<ArchiveProgress> = Topic::new();

#[derive(Clone, Debug, PartialEq)]
pub struct Favorite {
    pub creator: Creator,
    pub added_at: i64,
    pub checked_at: i64,
    pub missing: bool,
    pub changes_count: usize,
    pub new_count: usize,
    pub edited_count: usize,
    /// Acknowledges exactly the changes there are now, see [`MarkRead`].
    pub read_token: String,
}

impl Favorite {
    pub fn unread(&self) -> bool {
        self.changes_count > 0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArchiveState {
    pub favorites: Vec<Favorite>,
    pub last_checked_at: i64,
    /// Favourites with changes.
    pub update_count: usize,
    pub post_update_count: usize,
    pub checking: bool,
    /// `2026-10-05`, empty before the first check.
    pub last_auto_check_day: String,
    pub last_auto_check_at: i64,
    pub auto_check_error: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CreatorSort {
    #[default]
    Updated,
    Name,
    Popular,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatorRequest {
    pub query: String,
    pub service: Option<String>,
    pub favorites_only: bool,
    pub unread_only: bool,
    pub sort: CreatorSort,
    pub offset: usize,
    /// Reads the directory again even if it is fresh.
    pub force: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreatorItem {
    pub creator: Creator,
    pub favorite: bool,
    pub unread: bool,
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArchivePage<T> {
    pub items: Vec<T>,
    /// Nothing for the site's own lists, which do not tell.
    pub total: Option<usize>,
    /// The offset asked for, moved back to the last page.
    pub offset: usize,
    pub page_size: usize,
    pub has_more: bool,
    /// The platforms that occur in the whole list.
    pub services: Vec<String>,
    /// The author directory could not be refreshed and an old one is shown.
    pub stale: bool,
    pub warning: String,
    /// When the author directory was read. 0 when it was not needed.
    pub cached_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostRequest {
    /// `service` and `id` of one author, or nothing for the newest posts of all.
    pub creator: Option<Creator>,
    pub query: String,
    pub offset: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateRequest {
    pub query: String,
    pub service: Option<String>,
    pub offset: usize,
}

/// What the user has seen. A token that is not current any more acknowledges nothing, so a
/// change that arrived meanwhile stays unread.
#[derive(Clone, Debug, PartialEq)]
pub enum MarkRead {
    /// `service:id` of every author and its [`read_token`](Favorite::read_token), or nothing for
    /// everything there is.
    All { tokens: Option<BTreeMap<String, String>> },
    Creator { creator: Creator, token: String },
    /// `token` is [`PostChange::token`](super::sites::post::PostChange::token).
    Post { creator: Creator, post_id: String, token: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckFailure {
    pub creator: Creator,
    pub error: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckResult {
    pub state: ArchiveState,
    pub checked: usize,
    pub total: usize,
    pub failures: Vec<CheckFailure>,
    /// Authors read for the first time. Nothing counts as new for them yet.
    pub baselines: usize,
}

pub fn get_state(source: Source) -> Result<ArchiveState> {
    archive(source)?.state()
}

pub fn list_creators(source: Source, request: &CreatorRequest) -> Result<ArchivePage<CreatorItem>> {
    archive(source)?.list_creators(request)
}

pub fn list_posts(source: Source, request: &PostRequest) -> Result<ArchivePage<Post>> {
    archive(source)?.list_posts(request)
}

pub fn get_post(source: Source, post: &PostRef) -> Result<Post> {
    archive(source)?.get_post(post)
}

/// Adds or removes a favourite. Adding reads every post of the author first, so that old posts
/// never count as new.
pub fn set_favorite(source: Source, creator: &Creator, favorite: bool) -> Result<ArchiveState> {
    archive(source)?.set_favorite(creator, favorite)
}

pub fn mark_read(source: Source, what: &MarkRead) -> Result<ArchiveState> {
    archive(source)?.mark_read(what)
}

/// Reads all posts of all favourites. A second call while one runs waits for the same result.
pub fn check_updates(source: Source) -> Result<CheckResult> {
    archive(source)?.check_updates()
}

/// The new and edited posts that are not marked as read.
pub fn get_updates(source: Source, request: &UpdateRequest) -> Result<ArchivePage<Post>> {
    archive(source)?.get_updates(request)
}

/// Checks the favourites of both archives once a day, now and while the program runs. Looking at
/// the date every minute covers midnight, sleep and a changed clock.
pub fn start_daily_checks() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        for source in [Source::Pawchive, Source::Kemono] {
            task::detach("daily-checks", move || {
                loop {
                    if let Err(error) = archive(source).and_then(|archive| archive.check_daily()) {
                        ARCHIVE_STATE_CHANGED.emit(ArchiveStateChanged { source, state: Err(error.to_string()) });
                    }
                    std::thread::sleep(Duration::from_secs(60));
                }
            });
        }
    });
}
