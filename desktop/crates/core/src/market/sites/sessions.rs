//! One session per site: its section settings, its cookies and the visits of the user.

use super::{
    browser::PageState,
    definitions::{Site, Source},
};
use crate::prelude::*;

/// A site's session or settings changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteChanged {
    pub source: Source,
    /// Something the user should know, such as a download that could not be started.
    pub error: Option<String>,
}

pub static SITE_CHANGED: Topic<SiteChanged> = Topic::new();

/// A site as its page shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteState {
    pub site: Site,
    /// Cookies are kept for the site.
    pub has_session: bool,
    /// The section settings could not be read.
    pub warning: Option<String>,
}

/// Why the user visits a site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitReason {
    /// A request failed with [`verify_url`](super::verification::verify_url). The window closes by
    /// itself once a verification it showed is passed.
    Verify,
    /// He wants to sign in, or opened a link of a post. The window stays until he is done.
    Browse,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisitRequest {
    pub source: Source,
    pub game_id: String,
    /// An address of the site or of a post, or the token of a private link. Empty for the section.
    pub target: String,
    pub reason: VisitReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitOutcome {
    /// Load the list again: the site accepted the user.
    Finished,
    Canceled,
}

pub fn describe(_source: Source, _game_id: &str) -> Result<SiteState> {
    todo!()
}

/// Changes a game's section. An empty address restores the default.
pub fn configure(_source: Source, _game_id: &str, _url: &str) -> Result<SiteState> {
    todo!()
}

/// Signs out: forgets the site's cookies and everything its browser kept.
pub fn clear(_source: Source, _game_id: &str) -> Result<SiteState> {
    todo!()
}

/// Shows a page of the site to the user and waits until he is done with it.
pub fn visit(_request: &VisitRequest, _cancel: &task::CancelToken) -> Result<VisitOutcome> {
    todo!()
}

/// A client with the site's cookies and user agent, for requests and file transfers. Fails while
/// the user is visiting the site. The caller checks the address first.
pub fn client(_source: Source) -> Result<reqwest::blocking::Client> {
    todo!()
}

/// The page as a browser completes it.
pub(super) fn rendered_page(_source: Source, _url: &str) -> Result<PageState> {
    todo!()
}

/// Remembers the addresses of posts shown to the user. Only these can be opened or drawn.
pub(super) fn remember_links(_source: Source, _game_id: &str, _urls: impl IntoIterator<Item = String>) {
    todo!()
}
