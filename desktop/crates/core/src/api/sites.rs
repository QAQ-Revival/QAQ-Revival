//! Mod sites and archives: lists, posts, favourites and sessions.
//!
//! When an error of a site has a [`verify_url`], call [`mod_site_visit`] with that address and load
//! again after it finished.

use std::sync::Arc;

pub use crate::market::{
    pawchive::{
        ARCHIVE_PROGRESS, ARCHIVE_STATE_CHANGED, ArchivePage, ArchiveProgress, ArchiveState, ArchiveStateChanged,
        CheckFailure, CheckResult, CreatorItem, CreatorRequest, CreatorSort, Favorite, MarkRead, PostRequest,
        ScanOperation, UpdateRequest, start_daily_checks,
    },
    sites::{
        content::{ListRequest, PostPage},
        definitions::{Site, Source},
        gamebanana::{
            AdultMode, Categories, Category, CharacterBranch, CharacterCategory, Comment, NotePage, SEARCH_ORDERS,
            SORTS, UpdateChange, UpdateNote,
        },
        images::SiteImage,
        post::{
            BananaDetails, ChangeKind, Creator, FileScan, MegaKind, MegaShare, Post, PostChange, PostFile, PostImage,
            PostLink, PostRef, PrivateLink, ScanStatus,
        },
        rich_text::{Block, Inline, RichText},
        sessions::{SITE_CHANGED, SiteChanged, SiteState, VisitOutcome, VisitReason, VisitRequest},
        verification::verify_url,
    },
};
use crate::{
    market::{
        pawchive,
        post_links::present,
        sites::{content, gamebanana, images, sessions},
    },
    prelude::*,
};

pub fn mod_site_describe(source: Source, game_id: &str) -> Result<SiteState> {
    sessions::describe(source, game_id)
}

pub fn mod_site_configure(source: Source, game_id: &str, url: &str) -> Result<SiteState> {
    sessions::configure(source, game_id, url)
}

pub fn mod_site_clear(source: Source, game_id: &str) -> Result<SiteState> {
    sessions::clear(source, game_id)
}

/// Opens the site in a browser window and returns when the user is done or closed it.
pub fn mod_site_visit(request: &VisitRequest, cancel: &task::CancelToken) -> Result<VisitOutcome> {
    sessions::visit(request, cancel)
}

pub fn mod_site_list(request: &ListRequest) -> Result<PostPage> {
    let page = content::list(request)?;
    Ok(PostPage { items: page.items.into_iter().map(present).collect(), ..page })
}

/// The whole post. `post` is [`Post::reference`].
pub fn mod_site_get_post(source: Source, post: &PostRef) -> Result<Post> {
    content::get_post(source, post).map(present)
}

/// GameBanana's categories of a game.
pub fn mod_site_categories(game_id: &str) -> Result<Categories> {
    content::categories(game_id)
}

/// The update notes of a GameBanana Mod.
pub fn mod_site_updates(mod_id: &str, page: u32) -> Result<NotePage<UpdateNote>> {
    gamebanana::updates(mod_id, page)
}

/// The comments of a GameBanana Mod, or the replies to one of them.
pub fn mod_site_comments(mod_id: &str, comment: Option<&str>, page: u32) -> Result<NotePage<Comment>> {
    gamebanana::comments(mod_id, comment, page)
}

/// A picture of a listed post, of a site or an archive.
pub fn mod_site_image(source: Source, game_id: &str, url: &str) -> Result<Arc<SiteImage>> {
    images::image(source, game_id, url)
}

pub fn archive_get_state(source: Source) -> Result<ArchiveState> {
    pawchive::get_state(source)
}

pub fn archive_list_creators(source: Source, request: &CreatorRequest) -> Result<ArchivePage<CreatorItem>> {
    pawchive::list_creators(source, request)
}

pub fn archive_list_posts(source: Source, request: &PostRequest) -> Result<ArchivePage<Post>> {
    let page = pawchive::list_posts(source, request)?;
    Ok(ArchivePage { items: page.items.into_iter().map(present).collect(), ..page })
}

pub fn archive_get_post(source: Source, post: &PostRef) -> Result<Post> {
    pawchive::get_post(source, post).map(present)
}

pub fn archive_set_favorite(source: Source, creator: &Creator, favorite: bool) -> Result<ArchiveState> {
    pawchive::set_favorite(source, creator, favorite)
}

pub fn archive_mark_read(source: Source, what: &MarkRead) -> Result<ArchiveState> {
    pawchive::mark_read(source, what)
}

pub fn archive_check_updates(source: Source) -> Result<CheckResult> {
    pawchive::check_updates(source)
}

pub fn archive_get_updates(source: Source, request: &UpdateRequest) -> Result<ArchivePage<Post>> {
    pawchive::get_updates(source, request)
}
