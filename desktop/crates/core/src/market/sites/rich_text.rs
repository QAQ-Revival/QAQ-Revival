//! The text of a post as a small tree a page draws itself. Site markup never gets further
//! than this module: what is not listed here is dropped, its text kept.

use super::post::PostLink;
use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RichText {
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    Paragraph { text: Vec<Inline> },
    /// `level` is 1 to 6.
    Heading { level: u8, text: Vec<Inline> },
    List { ordered: bool, items: Vec<RichText> },
    Quote { content: RichText },
    Code { text: String },
    /// `link` is where the picture leads when it is one.
    Image { url: String, name: String, link: Option<String> },
    /// `url` is a file to play, or the page of an embedded video.
    Video { url: String, poster: String, file: bool },
    Rule,
}

/// A run of text in one style. Line breaks are `\n`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// An `https` or `http` address.
    pub link: Option<String>,
}

impl RichText {
    /// Reads markup. Addresses are resolved against `base`.
    pub fn from_html(_html: &str, _base: &str) -> Self {
        todo!()
    }

    pub fn from_text(_text: &str) -> Self {
        todo!()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The text alone, a line per paragraph.
    pub fn plain_text(&self) -> String {
        todo!()
    }

    /// Every link once: those of the markup, then addresses written out in the text.
    pub fn links(&self) -> Vec<PostLink> {
        todo!()
    }

    /// The pictures in the text, address and name.
    pub fn images(&self) -> Vec<(String, String)> {
        todo!()
    }

    /// Replaces addresses that must not be shown. `hide` maps a piece of text or an address to
    /// what may be shown of it. A link whose address changes becomes plain text; a picture or
    /// video whose address changes is removed.
    pub fn redact(&mut self, _hide: &mut dyn FnMut(&str) -> String) {
        todo!()
    }
}
