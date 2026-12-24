//! Reads the pages of the sites that have no API. Pages are parsed, never run.

use super::{definitions::Source, post::Post};

/// The posts of a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedPage {
    pub items: Vec<Post>,
    pub next_url: Option<String>,
}

/// The answer of a site.
pub struct Page<'a> {
    pub source: Source,
    pub html: &'a str,
    pub url: &'a str,
    pub status: u16,
    /// The post to find on the page. Nothing for a list.
    pub detail: Option<&'a str>,
}

/// Why a page gave no posts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The user has to sign in or pass a verification.
    VerifyRequired(String),
    Http(String),
    /// The page is there but looks unlike what we know. A browser may complete it.
    Unknown(String),
}

pub fn parse(_page: &Page<'_>) -> Result<ParsedPage, ParseError> {
    todo!()
}
