//! Lists and posts of every site in one form.

use super::{
    definitions::Source,
    gamebanana::{AdultMode, Categories},
    post::{Post, PostRef},
};
use crate::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub struct ListRequest {
    pub source: Source,
    pub game_id: String,
    pub query: String,
    /// From 1.
    pub page: u32,
    /// [`PostPage::next`] of the page before.
    pub cursor: Option<String>,
    /// One of the site's [`extra`](super::definitions::Site::extra) lists.
    pub topic: Option<String>,
    /// One of GameBanana's sort orders, see [`gamebanana`](super::gamebanana).
    pub sort: Option<String>,
    pub category: Option<u64>,
    pub adult: AdultMode,
}

impl ListRequest {
    pub fn new(source: Source, game_id: impl Into<String>) -> Self {
        Self {
            source,
            game_id: game_id.into(),
            query: String::new(),
            page: 1,
            cursor: None,
            topic: None,
            sort: None,
            category: None,
            adult: AdultMode::Hide,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostPage {
    pub items: Vec<Post>,
    pub page: u32,
    /// Nothing when the site does not tell or the page was filtered.
    pub total: Option<u64>,
    /// Entries left out because they are adult content.
    pub hidden: u32,
    pub has_more: bool,
    /// Pass it as the cursor of the next page.
    pub next: Option<String>,
    /// The search only filtered the entries of this page.
    pub page_search: bool,
}

/// One page of a site's list for a game.
pub fn list(_request: &ListRequest) -> Result<PostPage> {
    todo!()
}

/// A post as its source gives it, of a site or of an archive. Pages get posts from `api::sites`,
/// without the addresses that give access to a file.
pub fn get_post(_source: Source, _post: &PostRef) -> Result<Post> {
    todo!()
}

/// GameBanana's categories of a game, with the characters the manager knows.
pub fn categories(_game_id: &str) -> Result<Categories> {
    todo!()
}
