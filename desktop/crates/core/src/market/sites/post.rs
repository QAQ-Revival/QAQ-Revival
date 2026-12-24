//! A post as every source describes it.

use std::collections::HashSet;

use super::{definitions::Source, rich_text::RichText};
use crate::prelude::*;

/// Names a post. Site posts are found by `id` or `url`, archive posts by `service`, `user` and `id`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostRef {
    pub service: String,
    pub user: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// The LoversLab topic the post was listed from, when it is not the main one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub topic: String,
}

/// An author. The archives keep them in `*-creators-cache.json` and `*-favorites.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Creator {
    pub service: String,
    pub id: String,
    pub name: String,
    /// Milliseconds, like every time here. 0 when unknown.
    pub updated: i64,
    pub indexed: i64,
    pub favorited: u64,
    pub url: String,
    pub avatar: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostImage {
    pub url: String,
    pub thumbnail: String,
    /// A preview without the adult part, when the site has one.
    pub safe_thumbnail: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostLink {
    pub url: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanStatus {
    Pending,
    Clean,
    Flagged,
}

/// GameBanana's antivirus result. `result` and `detail` are the site's own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileScan {
    pub status: ScanStatus,
    pub result: String,
    pub detail: String,
}

/// An attachment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostFile {
    pub name: String,
    /// What a download names the file by.
    pub path: String,
    /// Empty in a post shown to the user, except for pictures.
    pub url: String,
    pub is_image: bool,
    /// The archive holds only a preview of the file.
    pub preview_only: bool,
    pub thumbnail: String,
    pub size: u64,
    pub description: String,
    pub version: String,
    pub scan: Option<FileScan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MegaKind {
    File,
    Folder,
    /// Opens with a password.
    Protected,
    /// An `enc`, `fenc` or `elc` container.
    Encrypted,
}

/// A MEGA share of a post. A page selects it by `token` and never sees the address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MegaShare {
    /// Empty until the post is prepared for a page.
    pub token: String,
    /// Empty once the post is prepared for a page.
    pub url: String,
    pub kind: MegaKind,
    pub needs_key: bool,
    pub needs_password: bool,
}

/// A link to a file host, hidden because the address itself gives access.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateLink {
    pub host: String,
    /// Opens the link in the site's browser. Without one, the original post has to be opened.
    pub token: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    New,
    Edited,
}

/// Why a post of a favourite author is listed as an update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostChange {
    pub kind: ChangeKind,
    pub detected_at: i64,
    /// Acknowledges exactly this state of the post.
    pub token: String,
}

/// What only GameBanana tells.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BananaDetails {
    pub adult: bool,
    pub ratings: Vec<String>,
    pub category_ids: Vec<u64>,
    pub category_name: String,
    pub likes: u64,
    pub views: u64,
    pub post_count: u64,
    pub updates_count: u64,
    pub version: String,
    /// The site's number of the game.
    pub game: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub source: Source,
    /// The site's id, or the platform of an archive's author, such as `patreon`.
    pub service: String,
    pub user: String,
    pub id: String,
    pub game_id: Option<String>,
    pub title: String,
    pub url: String,
    pub creator: Creator,
    pub content: RichText,
    pub published: i64,
    pub edited: i64,
    pub added: i64,
    pub thumbnail: String,
    pub safe_thumbnail: String,
    pub images: Vec<PostImage>,
    /// The links of the text and of the site's download list.
    pub links: Vec<PostLink>,
    pub file: Option<PostFile>,
    pub attachments: Vec<PostFile>,
    pub mega_links: Vec<MegaShare>,
    pub private_links: Vec<PrivateLink>,
    /// The archive has only a part of the post.
    pub preview_only: bool,
    /// A download needs a code that is shown in the original post.
    pub has_share_code: bool,
    pub change: Option<PostChange>,
    pub banana: Option<BananaDetails>,
}

impl Post {
    pub fn new(source: Source, service: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            source,
            service: service.into(),
            user: String::new(),
            id: id.into(),
            game_id: None,
            title: String::new(),
            url: String::new(),
            creator: Creator::default(),
            content: RichText::default(),
            published: 0,
            edited: 0,
            added: 0,
            thumbnail: String::new(),
            safe_thumbnail: String::new(),
            images: Vec::new(),
            links: Vec::new(),
            file: None,
            attachments: Vec::new(),
            mega_links: Vec::new(),
            private_links: Vec::new(),
            preview_only: false,
            has_share_code: false,
            change: None,
            banana: None,
        }
    }

    /// What identifies the post in a list.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.service, self.user, self.id)
    }

    pub fn reference(&self) -> PostRef {
        PostRef {
            service: self.service.clone(),
            user: self.user.clone(),
            id: self.id.clone(),
            game_id: self.game_id.clone(),
            url: self.url.clone(),
            topic: String::new(),
        }
    }

    pub fn is_adult(&self) -> bool {
        self.banana.as_ref().is_some_and(|details| details.adult)
    }

    /// Every picture of the post and its text once, in order.
    pub fn gallery(&self) -> Vec<PostImage> {
        todo!()
    }

    /// The attachments to offer for download: everything but pictures.
    pub fn files(&self) -> Vec<&PostFile> {
        let mut seen = HashSet::new();
        self.file
            .iter()
            .chain(&self.attachments)
            .filter(|file| !file.is_image && file.thumbnail.is_empty())
            .filter(|file| seen.insert(file.path.as_str()))
            .collect()
    }
}
