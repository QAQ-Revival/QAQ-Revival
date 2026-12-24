//! What an archive's API and the files of its favourites hold.
//!
//! `pawchive-favorites.json`, `kemono-favorites.json` and the author directories beside them are
//! shared with the JavaScript manager, so their fields and the digests in them must not change.

use std::collections::HashSet;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::Favorite;
use crate::{
    market::{
        archive_media::media_file,
        lenient::as_text as text,
        sites::{
            definitions::Source,
            post::{ChangeKind, Creator, PostFile, PostImage},
            time,
        },
    },
    prelude::*,
    support::{collate, hash, js},
};

/// An author is a platform and its number there: two platforms may use the same number.
pub(super) type Key = (String, String);

/// A post as it was when it was last read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct PostRecord {
    pub id: String,
    pub title: String,
    #[serde(deserialize_with = "whole")]
    pub published: i64,
    #[serde(deserialize_with = "whole")]
    pub edited: i64,
    #[serde(deserialize_with = "whole")]
    pub added: i64,
    /// Changes with the text and the files. The site does not always tell that it edited a post.
    pub revision: String,
    pub thumbnail: String,
    pub preview_only: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChangeRecord {
    #[serde(flatten)]
    pub post: PostRecord,
    pub change_kind: ChangeKind,
    #[serde(deserialize_with = "whole")]
    pub detected_at: i64,
    pub change_token: String,
}

/// The JavaScript manager has no whole numbers.
pub(super) fn whole<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_f64().unwrap_or_default() as i64)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FavoriteRecord {
    #[serde(flatten)]
    pub creator: Creator,
    pub added_at: i64,
    pub checked_at: i64,
    pub snapshot: Vec<PostRecord>,
    pub changes: Vec<ChangeRecord>,
    pub snapshot_ready: bool,
    pub missing: bool,
}

/// `pawchive-favorites.json`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved {
    pub version: u32,
    pub favorites: Vec<FavoriteRecord>,
    pub last_checked_at: i64,
    pub last_auto_check_day: String,
    pub last_auto_check_at: i64,
    pub auto_check_error: String,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            version: 2,
            favorites: Vec::new(),
            last_checked_at: 0,
            last_auto_check_day: String::new(),
            last_auto_check_at: 0,
            auto_check_error: String::new(),
        }
    }
}

/// `pawchive-creators-cache.json`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Kept<'a> {
    pub saved_at: i64,
    pub creators: &'a [Creator],
}

/// Checks a platform and a number, which become parts of an address.
pub(super) fn identity(service: &str, id: &str) -> Result<Key> {
    let service = service.to_lowercase();
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte);
    let valid = (1..=40).contains(&service.len())
        && service.bytes().all(plain)
        && (1..=200).contains(&id.len())
        && !id.chars().any(|character| character <= ' ' || "/\\?#".contains(character))
        && !matches!(id, "." | "..");
    ensure!(valid, t!("backend.pawchive.invalidAuthor"));
    Ok((service, id.to_owned()))
}

pub(super) fn key_of(creator: &Creator) -> Key {
    (creator.service.clone(), creator.id.clone())
}

/// `encodeURIComponent`.
pub(super) fn encode(text: &str) -> String {
    const PART: &AsciiSet =
        &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');
    utf8_percent_encode(text, PART).to_string()
}

pub(super) fn creator_path((service, id): &Key) -> String {
    format!("/{service}/user/{}", encode(id))
}

pub(super) fn post_url(source: Source, creator: &Key, id: &str) -> String {
    format!("{}{}/post/{}", source.home().trim_end_matches('/'), creator_path(creator), encode(id))
}

/// Reads an author of the API or of one of our files. The addresses are always made anew, because
/// the hosts for pictures have changed.
pub(super) fn creator_from(value: &Value, source: Source) -> Result<Creator> {
    let id = if value["id"].is_null() { &value["user"] } else { &value["id"] };
    let key = identity(&text(&value["service"]), &text(id))?;
    let name = text(&value["name"]);
    // Pawchive has the portraits on its main site; its picture server has only previews of posts.
    let portraits = if source == Source::Kemono { "https://img.kemono.cr" } else { "https://pawchive.pw" };
    Ok(Creator {
        name: if name.is_empty() { key.1.clone() } else { name.chars().take(300).collect() },
        updated: time::archive(&value["updated"]),
        indexed: time::archive(&value["indexed"]),
        favorited: value["favorited"].as_f64().unwrap_or_default().max(0.) as u64,
        url: format!("{}{}", source.home().trim_end_matches('/'), creator_path(&key)),
        avatar: format!("{portraits}/icons/{}/{}", key.0, encode(&key.1)),
        service: key.0,
        id: key.1,
    })
}

pub(super) fn title_of(value: &Value) -> String {
    let title = text(&value["title"]);
    if title.is_empty() { t!("backend.gamebanana.untitled") } else { title.chars().take(1000).collect() }
}

/// The files of a post.
pub(super) struct Files {
    pub file: Option<PostFile>,
    pub attachments: Vec<PostFile>,
    pub images: Vec<PostImage>,
    pub preview_only: bool,
}

impl Files {
    pub(super) fn of(value: &Value, source: Source) -> Self {
        let file = media_file(&value["file"], source);
        let attachments: Vec<PostFile> =
            value["attachments"].as_array().into_iter().flatten().filter_map(|file| media_file(file, source)).collect();
        let mut seen = HashSet::new();
        let images = file.iter().chain(&attachments).filter(|file| !file.thumbnail.is_empty() && seen.insert(file.path.clone()));
        let images = images.map(|file| PostImage {
            url: file.url.clone(),
            thumbnail: file.thumbnail.clone(),
            safe_thumbnail: String::new(),
            name: file.name.clone(),
        });
        Self {
            images: images.collect(),
            preview_only: value["has_full"] == json!(false) || value["preview_state"] == "preview",
            file,
            attachments,
        }
    }

    pub(super) fn thumbnail(&self) -> String {
        self.images.first().map(|image| image.thumbnail.clone()).unwrap_or_default()
    }
}

/// What the check for updates remembers of a post.
pub(super) fn record_from(value: &Value, source: Source) -> Result<PostRecord> {
    let id = identity(&text(&value["service"]), &text(&value["id"]))?.1;
    let files = Files::of(value, source);
    let content = [&value["content"], &value["substring"]].into_iter().map(text).find(|text| !text.is_empty()).unwrap_or_default();
    let mut attachments: Vec<[&str; 2]> = files.attachments.iter().map(|file| [file.path.as_str(), file.name.as_str()]).collect();
    // The order is part of the saved revisions: with another one every post with several files
    // would count as edited.
    attachments.sort_by(|[left, _], [right, _]| collate::compare(left, right));
    let file = files.file.as_ref();
    let revision =
        digest(&json!([text(&value["title"]), content, file.map(|file| &file.path), file.map(|file| &file.name), attachments]));
    Ok(PostRecord {
        id,
        title: title_of(value),
        published: time::archive(&value["published"]),
        edited: time::archive(&value["edited"]),
        added: time::archive(&value["added"]),
        revision,
        thumbnail: files.thumbnail(),
        preview_only: files.preview_only,
    })
}

pub(super) fn digest(value: &Value) -> String {
    hash::sha256(js::stringify(value))
}

pub(super) fn read_token(changes: &[ChangeRecord]) -> String {
    digest(&changes.iter().map(|change| json!([change.post.id, change.change_token])).collect())
}

pub(super) fn favorite(record: &FavoriteRecord) -> Favorite {
    let count = |kind| record.changes.iter().filter(|change| change.change_kind == kind).count();
    Favorite {
        creator: record.creator.clone(),
        added_at: record.added_at,
        checked_at: record.checked_at,
        missing: record.missing,
        changes_count: record.changes.len(),
        new_count: count(ChangeKind::New),
        edited_count: count(ChangeKind::Edited),
        read_token: read_token(&record.changes),
    }
}

/// Adds a change, or updates the one the post already has. A new post that was edited stays new.
pub(super) fn note(changes: &mut Vec<ChangeRecord>, post: &PostRecord, kind: ChangeKind, now: i64) {
    let change_token = digest(&json!([post.id, post.edited, post.revision]));
    let change = ChangeRecord { post: post.clone(), change_kind: kind, detected_at: now, change_token };
    match changes.iter_mut().find(|change| change.post.id == post.id) {
        Some(before) => {
            let change_kind = if before.change_kind == ChangeKind::New { ChangeKind::New } else { kind };
            *before = ChangeRecord { change_kind, ..change };
        }
        None => changes.push(change),
    }
}
