//! GameBanana's API.

use super::post::PostLink;
use crate::prelude::*;

/// Sort orders of a list; the first is what the site uses when none is given.
pub const SORTS: [&str; 11] = [
    "Generic_NewAndUpdated",
    "Generic_Newest",
    "Generic_LatestUpdated",
    "Generic_MostLiked",
    "Generic_MostViewed",
    "Generic_MostDownloaded",
    "Generic_MostCommented",
    "Generic_LatestComment",
    "Generic_Alphabetically",
    "Generic_ReverseAlphabetically",
    "Generic_Oldest",
];
/// Sort orders of a search.
pub const SEARCH_ORDERS: [&str; 4] = ["best_match", "popularity", "date", "udate"];

/// What happens to entries the site rates as adult.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdultMode {
    /// Left out, and the page filled up from the next ones.
    #[default]
    Hide,
    /// Listed; the page draws [`safe_thumbnail`](super::post::Post::safe_thumbnail) until clicked.
    Blur,
    Show,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub id: u64,
    pub name: String,
    pub count: u64,
    pub child_count: u64,
    pub icon: String,
    pub children: Vec<Category>,
}

/// A category that stands for a character.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterCategory {
    pub category: Category,
    /// The character's name in the manager, when it knows one.
    pub character: Option<String>,
    /// Its cover in the manager.
    pub avatar: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterBranch {
    pub id: u64,
    pub name: String,
    pub items: Vec<CharacterCategory>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Categories {
    pub tree: Vec<Category>,
    /// The branch whose categories are characters.
    pub characters: Option<CharacterBranch>,
}

/// Text written on the site: plain, with its `https` links beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteText {
    pub text: String,
    pub links: Vec<PostLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateChange {
    pub category: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateNote {
    pub id: String,
    pub title: String,
    pub version: String,
    pub published: i64,
    pub changes: Vec<UpdateChange>,
    pub body: SiteText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    pub author: String,
    /// Written by the author of the Mod.
    pub submitter: bool,
    pub pinned: bool,
    pub published: i64,
    pub replies: u64,
    pub body: SiteText,
}

/// One page of update notes or comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotePage<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub total: u64,
    pub has_more: bool,
}

pub fn updates(_mod_id: &str, _page: u32) -> Result<NotePage<UpdateNote>> {
    todo!()
}

/// Comments of a Mod, or the replies to `comment`.
pub fn comments(_mod_id: &str, _comment: Option<&str>, _page: u32) -> Result<NotePage<Comment>> {
    todo!()
}
