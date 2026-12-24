//! A post as every source describes it.

use std::collections::HashSet;

use super::{
    definitions::{Source, safe_web_url},
    rich_text::RichText,
};
use crate::{market::mega::links::extract_mega_links, prelude::*};

/// Names a post. GameBanana's are found by `id` and `game_id`, archive posts by `service`, `user` and `id`.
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
        }
    }

    pub fn is_adult(&self) -> bool {
        self.banana.as_ref().is_some_and(|details| details.adult)
    }

    /// Every picture of the post and its text once, in order.
    pub fn gallery(&self) -> Vec<PostImage> {
        let mut images = self.images.clone();
        images.extend(self.content.images().into_iter().map(|(url, name)| PostImage {
            thumbnail: url.clone(),
            url,
            safe_thumbnail: String::new(),
            name: if name.is_empty() { t!("downloads.post.bodyImage") } else { name },
        }));
        if images.is_empty() && !self.thumbnail.is_empty() {
            images.push(PostImage {
                url: self.thumbnail.clone(),
                thumbnail: self.thumbnail.clone(),
                safe_thumbnail: self.safe_thumbnail.clone(),
                name: self.title.clone(),
            });
        }
        let mut seen = HashSet::new();
        images.retain(|image| picture_key(&image.url).is_some_and(|key| seen.insert(key)));
        images
    }

    /// Fills in what follows from the rest: who wrote it, its preview and the MEGA shares.
    pub(super) fn completed(mut self, author: &str, author_url: &str) -> Self {
        self.images.retain(|image| safe_web_url(&image.url).is_some());
        if self.creator.id.is_empty() {
            let id = if author_url.is_empty() { self.source.id() } else { author_url };
            let name = if author.is_empty() { t!("backend.gamebanana.authorUnknown") } else { author.to_owned() };
            self.creator = Creator {
                service: self.source.id().into(),
                id: id.into(),
                name,
                url: if author_url.is_empty() { self.url.clone() } else { author_url.into() },
                ..Default::default()
            };
        }
        self.user = self.creator.id.clone();
        if self.thumbnail.is_empty()
            && let Some(image) = self.images.first()
        {
            self.thumbnail = if image.thumbnail.is_empty() { &image.url } else { &image.thumbnail }.clone();
        }
        let mut text = self.content.plain_text();
        for link in &self.links {
            text.push('\n');
            text.push_str(&link.url);
        }
        self.mega_links = extract_mega_links(&text);
        self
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

/// Tells pictures apart. The archives serve one picture from several hosts and sizes.
fn picture_key(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok().filter(|url| matches!(url.scheme(), "https" | "http"))?;
    let host = url.host_str()?;
    let archive = ["pawchive.pw", "kemono.cr"]
        .iter()
        .any(|domain| host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')));
    Some(if archive { url.path().trim_start_matches("/thumbnail").to_owned() } else { url.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gallery_shows_each_picture_once_and_files_are_what_is_left() {
        let image = |url: &str| PostImage { url: url.into(), ..Default::default() };
        let mut post = Post::new(Source::Kemono, "patreon", "1");
        post.images = vec![image("https://kemono.cr/data/aa/cover.png?f=cover.png"), image("https://x.test/a.png")];
        post.content = RichText::from_html(
            r#"<img src="https://img.kemono.cr/thumbnail/data/aa/cover.png"><img src="https://x.test/a.png"><img src="https://x.test/b.png">"#,
            "",
        );
        let urls: Vec<_> = post.gallery().into_iter().map(|image| image.url).collect();
        assert_eq!(urls, ["https://kemono.cr/data/aa/cover.png?f=cover.png", "https://x.test/a.png", "https://x.test/b.png"]);

        let file = |path: &str, is_image| PostFile { path: path.into(), is_image, ..Default::default() };
        post.file = Some(file("/mod.zip", false));
        post.attachments = vec![file("/mod.zip", false), file("/a.png", true), file("/b.rar", false)];
        assert_eq!(post.files().iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["/mod.zip", "/b.rar"]);
    }
}
