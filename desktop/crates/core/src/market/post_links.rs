//! What of a post a page may know.
//!
//! The address of a share gives access to it, so a page selects shares and attachments by a handle
//! and the address stays here, together with the page the post was read from.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{LazyLock, Mutex, PoisonError},
};

use regex::Captures;
use url::Url;

use super::sites::{
    definitions::Source,
    post::{MegaShare, Post, PostFile, PrivateLink},
};
use crate::{mods::source_links::public_page, prelude::*, support::hash};

/// What stands in for an address that is not shown.
const HIDDEN: &str = "[…]";

/// Keeps the newest entries only.
struct Handles<T> {
    entries: HashMap<String, T>,
    order: VecDeque<String>,
    limit: usize,
}

impl<T> Handles<T> {
    fn new(limit: usize) -> Self {
        Self { entries: HashMap::new(), order: VecDeque::new(), limit }
    }

    fn add(&mut self, token: String, value: T) -> String {
        self.entries.insert(token.clone(), value);
        self.order.push_back(token.clone());
        if self.order.len() > self.limit
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        token
    }
}

/// A share of a post and the page it was found on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedLink {
    pub url: String,
    /// Empty when the post has no public page.
    pub source_url: String,
}

/// A link that opens only in the session of its site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalLink {
    pub url: String,
    pub source_url: String,
}

struct SiteLink {
    source: Source,
    game_id: String,
    link: ExternalLink,
}

static SHARES: LazyLock<Mutex<Handles<SharedLink>>> = LazyLock::new(|| Mutex::new(Handles::new(4096)));
static EXTERNAL: LazyLock<Mutex<Handles<SiteLink>>> = LazyLock::new(|| Mutex::new(Handles::new(2000)));

/// The MEGA share a [`MegaShare::token`] stands for.
pub fn resolve(token: &str) -> Option<SharedLink> {
    SHARES.lock().unwrap_or_else(PoisonError::into_inner).entries.get(token).cloned()
}

/// The address a [`PrivateLink::token`] stands for, only for the site and game it was given out for.
pub fn resolve_external(token: &str, source: Source, game_id: &str) -> Option<ExternalLink> {
    let links = EXTERNAL.lock().unwrap_or_else(PoisonError::into_inner);
    let found = links.entries.get(token)?;
    (found.source == source && found.game_id == game_id).then(|| found.link.clone())
}

fn is_signing(parameter: &str) -> bool {
    pattern!(
        r"(?i)^(?:x-amz-.+|x-goog-.+|signature|sign|sig|token|access_token|auth|auth_key|ticket|expires?|expiry|timestamp|policy|key-pair-id|key|hdnts|hmac|nonce|password|pwd)$"
    )
    .is_match(parameter)
}

/// Names an attachment across visits. GameBanana's files have a number and the archives a path; a
/// site's address loses only what signs it, so that `attachment.php?id=7` stays that attachment.
pub fn attachment_id(path: &str) -> String {
    let address = pattern!("(?i)^https?://").is_match(path).then(|| Url::parse(path).ok()).flatten();
    let Some(url) = address else { return path.to_owned() };
    let mut selectors: Vec<(String, String)> =
        url.query_pairs().filter(|(key, _)| !is_signing(key)).map(|(key, value)| (key.into(), value.into())).collect();
    selectors.sort_by_cached_key(|(key, value)| format!("{key},{value}"));
    let identity = json!([url.origin().ascii_serialization(), url.path(), selectors]);
    format!("file:{}", hash::sha256(identity.to_string()))
}

/// The text without addresses that give access to something. `on_hidden` gets those a user could
/// still open in the post itself.
pub fn public_text(text: &str, mut on_hidden: impl FnMut(&str)) -> String {
    pattern!(r#"(?i)(?:https?://|mega://|(?:www\.)?mega\.(?:nz|co\.nz|io)/)[^\s<>"'，。；）)\]]+"#)
        .replace_all(text, |found: &Captures<'_>| {
            let raw = &found[0];
            let scheme = raw.get(..4).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http"));
            let address = scheme.then(|| Url::parse(&pattern!("(?i)&amp;").replace_all(raw, "&")).ok()).flatten();
            let Some(url) = address else { return HIDDEN.to_owned() };
            let host = url.host_str().unwrap_or_default();
            if pattern!(r"(?i)(?:^|\.)mega\.(?:nz|co\.nz|io)$").is_match(host) {
                return HIDDEN.to_owned();
            }
            let private = pattern!(
                r"(?i)(?:^|\.)(?:pan\.baidu\.com|pan\.quark\.cn|drive\.google\.com|dropbox\.com|1drv\.ms|onedrive\.live\.com|aliyundrive\.com|alipan\.com|mediafire\.com)$"
            );
            if !url.username().is_empty()
                || url.password().is_some()
                || private.is_match(host)
                || url.query_pairs().any(|(key, _)| is_signing(&key))
            {
                on_hidden(url.as_str());
                return HIDDEN.to_owned();
            }
            raw.to_owned()
        })
        .into_owned()
}

/// [`public_text`] when nobody asks what was hidden.
pub fn shown_text(text: &str) -> String {
    public_text(text, |_| {})
}

fn is_public(text: &str) -> bool {
    shown_text(text) == text
}

fn shown_file(file: PostFile, addresses: &HashMap<String, HashSet<String>>) -> PostFile {
    if file.is_image || !file.thumbnail.is_empty() {
        return file;
    }
    let id = attachment_id(&file.path);
    // Two files under one name now stay ambiguous even if a later answer has only one of them.
    let ambiguous = addresses.get(&id).is_some_and(|addresses| addresses.len() > 1);
    PostFile {
        name: shown_text(&file.name),
        path: if ambiguous { format!("ambiguous:{id}") } else { id },
        url: String::new(),
        ..file
    }
}

/// The post as pages get it, with handles in place of the addresses that give access.
pub fn present(mut post: Post) -> Post {
    let source = post.source;
    let source_url = public_page(&post.url, Some(source.id())).unwrap_or_default();

    let shares = std::mem::take(&mut post.mega_links);
    post.mega_links = shares
        .into_iter()
        .map(|share| {
            let link = SharedLink { url: share.url, source_url: source_url.clone() };
            let token = uuid::Uuid::new_v4().to_string();
            let token = SHARES.lock().unwrap_or_else(PoisonError::into_inner).add(token, link);
            MegaShare { token, url: String::new(), ..share }
        })
        .collect();

    let mut addresses = HashMap::<String, HashSet<String>>::new();
    for file in post.file.iter().chain(&post.attachments) {
        addresses.entry(attachment_id(&file.path)).or_default().insert(file.url.clone());
    }
    post.file = post.file.map(|file| shown_file(file, &addresses));
    post.attachments = post.attachments.into_iter().map(|file| shown_file(file, &addresses)).collect();

    if !source_url.is_empty() {
        if post.id == post.url {
            post.id = source_url.clone();
        }
        post.url = source_url.clone();
    }
    for text in [&mut post.url, &mut post.id, &mut post.user, &mut post.thumbnail, &mut post.safe_thumbnail] {
        if !is_public(text) {
            text.clear();
        }
    }
    post.creator.url = shown_text(&post.creator.url);
    post.creator.id = shown_text(&post.creator.id);
    post.images.retain(|image| is_public(&image.url));
    post.title = shown_text(&post.title);

    // Each hidden address once, and whether the site itself lists it as a link.
    let mut hidden: Vec<(String, bool)> = Vec::new();
    let mut note = |url: &str, listed: bool| match hidden.iter_mut().find(|(known, _)| known == url) {
        Some((_, known)) => *known = listed,
        None => hidden.push((url.to_owned(), listed)),
    };
    post.content.redact(&mut |text| public_text(text, |url| note(url, false)));
    post.links.retain(|link| public_text(&link.url, |url| note(url, true)) == link.url);
    for link in &mut post.links {
        link.label = shown_text(&link.label);
    }
    post.private_links = private_links(source, post.game_id.as_deref(), &source_url, &hidden);
    post
}

/// Links the site lists can be opened in its session, where they are checked again. For the others,
/// and for the archives, which have no session, there is the original post.
fn private_links(source: Source, game_id: Option<&str>, source_url: &str, hidden: &[(String, bool)]) -> Vec<PrivateLink> {
    let mut links: Vec<PrivateLink> = Vec::new();
    for (url, listed) in hidden {
        let Ok(target) = Url::parse(url) else { continue };
        let host = target.host_str().unwrap_or_default().to_owned();
        let plain = target.scheme() == "https"
            && target.username().is_empty()
            && target.password().is_none()
            && target.port().is_none();
        if let Some(game_id) = game_id.filter(|game_id| *listed && plain && !game_id.is_empty()) {
            let link = ExternalLink { url: url.clone(), source_url: source_url.to_owned() };
            let token = format!("post-link:{}", uuid::Uuid::new_v4());
            let entry = SiteLink { source, game_id: game_id.to_owned(), link };
            let token = EXTERNAL.lock().unwrap_or_else(PoisonError::into_inner).add(token, entry);
            links.push(PrivateLink { host, token: Some(token) });
        } else if !source_url.is_empty() && links.iter().all(|link| link.token.is_some()) {
            links.push(PrivateLink { host, token: None });
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::super::sites::post::{MegaKind, PostLink};
    use super::*;

    fn file(url: &str) -> PostFile {
        PostFile { path: url.into(), url: url.into(), name: "mod.zip".into(), ..Default::default() }
    }

    #[test]
    fn an_attachment_keeps_its_name_when_only_the_signature_changes() {
        let address = |id: &str, ticket: &str, host: &str| format!("https://{host}/attachment.php?id={id}&signature={ticket}");
        let first = attachment_id(&address("7", "a", "www.loverslab.com"));
        assert_eq!(first, attachment_id(&address("7", "b", "www.loverslab.com")));
        assert_ne!(first, attachment_id(&address("8", "a", "www.loverslab.com")));
        assert_ne!(first, attachment_id(&address("7", "a", "files.loverslab.com")));
        assert_eq!(attachment_id("/aa/mod.zip"), "/aa/mod.zip");
        // The Electron manager stored this name for the same address.
        assert_eq!(
            attachment_id("https://arca.live/a.zip?b=2&a=1&sig=x"),
            format!("file:{}", hash::sha256(r#"["https://arca.live","/a.zip",[["a","1"],["b","2"]]]"#))
        );
    }

    #[test]
    fn a_page_gets_handles_instead_of_addresses_that_give_access() {
        let link = format!("https://mega.nz/folder/AbcdEF12#{}", "a".repeat(22));
        let shares = ["https://pan.baidu.com/s/hidden?pwd=secret", "https://drive.google.com/file/d/hidden/view"];
        let mut post = Post::new(Source::Huiyue, "huiyue", "1");
        post.url = format!("https://huiyue.org/#page={}", "a".repeat(24));
        post.game_id = Some("endfield".into());
        post.title = format!("Demo {link}");
        post.mega_links = vec![MegaShare {
            token: String::new(),
            url: link.clone(),
            kind: MegaKind::Folder,
            needs_key: false,
            needs_password: false,
        }];
        post.links = ["https://example.org/instructions?lang=en", shares[0], shares[1]]
            .map(|url| PostLink { url: url.into(), label: "Example".into() })
            .to_vec();
        post.attachments = vec![
            file("https://huiyue.org/a.zip?signature=secret"),
            file("https://huiyue.org/a.zip?signature=other"),
            file("https://huiyue.org/b.zip"),
        ];
        let shown = present(post);
        let text = serde_json::to_string(&shown).unwrap();
        for secret in ["mega.nz", "AbcdEF12", "secret", "hidden", "signature"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert_eq!(resolve(&shown.mega_links[0].token).unwrap().url, link);
        assert_eq!(shown.links.len(), 1);
        assert!(shown.attachments[0].path.starts_with("ambiguous:"));
        assert!(shown.attachments[2].path.starts_with("file:"));
        assert_eq!(shown.private_links.len(), shares.len());
        let token = shown.private_links[0].token.as_deref().unwrap();
        assert_eq!(resolve_external(token, Source::Huiyue, "endfield").unwrap().url, shares[0]);
        assert_eq!(resolve_external(token, Source::Huiyue, "zzz"), None);
        assert_eq!(resolve_external(token, Source::Keke, "endfield"), None);
    }
}
