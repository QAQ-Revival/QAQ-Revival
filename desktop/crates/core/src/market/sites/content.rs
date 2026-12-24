//! Lists and posts of a site for the pages, and posts of every source for downloads.

use super::{
    definitions::Source,
    gamebanana::{self, AdultMode, Categories},
    post::{Post, PostRef},
    sessions,
};
use crate::{market::pawchive, prelude::*};

#[derive(Clone, Debug, PartialEq)]
pub struct ListRequest {
    pub source: Source,
    pub game_id: String,
    pub query: String,
    /// From 1.
    pub page: u32,
    /// [`PostPage::next`] of the page before.
    pub cursor: Option<String>,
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
}

/// One page of a site's list for a game.
pub fn list(request: &ListRequest) -> Result<PostPage> {
    has_section(request.source, &request.game_id)?;
    let page = gamebanana::list(request)?;
    remember(request.source, &request.game_id, &page.items);
    Ok(page)
}

/// A post as its source gives it, of a site or of an archive. Pages get posts from `api::sites`,
/// without the addresses that give access to a file.
pub fn get_post(source: Source, reference: &PostRef) -> Result<Post> {
    if source.is_archive() {
        return pawchive::get_post(source, reference);
    }
    let game_id = reference.game_id.as_deref().unwrap_or_default();
    has_section(source, game_id)?;
    let post = gamebanana::get_post(reference)?;
    remember(source, game_id, std::slice::from_ref(&post));
    Ok(post)
}

/// GameBanana's categories of a game, with the characters the manager knows.
pub fn categories(game_id: &str) -> Result<Categories> {
    has_section(Source::Gamebanana, game_id)?;
    let categories = gamebanana::categories(game_id)?;
    // An icon stands in for a character the manager has no picture of.
    let icons = categories.characters.iter().flat_map(|branch| &branch.items).map(|item| item.category.icon.clone());
    sessions::remember_links(Source::Gamebanana, game_id, icons.filter(|icon| !icon.is_empty()));
    Ok(categories)
}

fn has_section(source: Source, game_id: &str) -> Result<()> {
    ensure!(sessions::describe(source, game_id)?.site.has_section, t!("backend.siteContent.gameSectionMissing"));
    Ok(())
}

/// The addresses of these posts may be opened and drawn from now on.
fn remember(source: Source, game_id: &str, posts: &[Post]) {
    let urls = posts.iter().flat_map(|post| {
        let images = post.images.iter().flat_map(|image| [&image.url, &image.thumbnail, &image.safe_thumbnail]);
        [&post.url, &post.creator.url, &post.thumbnail, &post.safe_thumbnail]
            .into_iter()
            .chain(images)
            .chain(post.links.iter().map(|link| &link.url))
            .filter(|url| !url.is_empty())
            .cloned()
    });
    sessions::remember_links(source, game_id, urls);
}
