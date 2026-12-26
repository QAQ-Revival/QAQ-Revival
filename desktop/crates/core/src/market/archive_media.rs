//! Addresses of files in the post archives, and which addresses a download may come from.

use std::collections::HashMap;

use url::Url;

use super::sites::{definitions::Source, post::PostFile};
use crate::prelude::*;

pub struct ArchiveHosts {
    pub site: &'static str,
    pub files: &'static str,
    pub media: &'static str,
}

pub fn hosts(source: Source) -> Option<&'static ArchiveHosts> {
    match source {
        Source::Pawchive => Some(&ArchiveHosts {
            site: "https://pawchive.pw",
            files: "https://file.pawchive.pw",
            media: "https://img.pawchive.pw",
        }),
        Source::Kemono => Some(&ArchiveHosts {
            site: "https://kemono.cr",
            files: "https://kemono.cr",
            media: "https://img.kemono.cr",
        }),
        _ => None,
    }
}

pub fn is_image_name(name: &str) -> bool {
    pattern!(r"(?i)\.(?:jpe?g|png|gif|webp|avif|bmp|apng|svg|ico|tiff?|heic|heif|jxl)(?:$|[?#])").is_match(name)
}

fn text<'a>(file: &'a Value, name: &str) -> &'a str {
    file[name].as_str().unwrap_or_default()
}

fn is_image_file(file: &Value) -> bool {
    file["isImage"] == true
        || ["path", "name"].iter().any(|name| is_image_name(text(file, name)))
        || ["mime", "mime_type", "content_type"]
            .iter()
            .any(|name| text(file, name).to_ascii_lowercase().starts_with("image/"))
}

/// An https address without credentials or a port.
fn plain_https(value: &str) -> Option<Url> {
    Url::parse(value).ok().filter(|url| {
        url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none()
    })
}

fn is_host(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

fn is_plain_path(path: &str) -> bool {
    !path.contains("..") && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"/_.-".contains(&byte))
}

fn has_extension(path: &str, extensions: &[&str]) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| extensions.iter().any(|item| item.eq_ignore_ascii_case(extension)))
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a download of this source may be fetched from the address.
pub fn allowed_file_url(value: &str, source: Source) -> bool {
    let Some(url) = plain_https(value) else { return false };
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    let domains: &[&str] = match source {
        Source::Gamebanana => {
            return host == "gamebanana.com"
                && url.query().is_none()
                && url.fragment().is_none()
                && path.strip_prefix("/dl/").is_some_and(|id| all_digits(id) && !id.starts_with('0'));
        }
        Source::Kemono | Source::Pawchive => {
            let domain = if source == Source::Kemono { "kemono.cr" } else { "pawchive.pw" };
            return is_host(host, domain) && path.len() > "/data/".len() && path.starts_with("/data/") && is_plain_path(path);
        }
        Source::Arca => &["arca.live", "ac.namu.la", "ac2.namu.la"],
        Source::Loverslab => &["loverslab.com"],
        Source::Huiyue => &["huiyue.org"],
        Source::Keke => &["kekehxl.org", "kekehxl.top"],
    };
    let attachment = || {
        source == Source::Loverslab
            && path.ends_with("/attachment.php")
            && url.query_pairs().find(|(key, _)| key == "id").is_some_and(|(_, id)| all_digits(&id))
    };
    domains.iter().any(|domain| is_host(host, domain))
        && (has_extension(path, &["zip", "rar", "7z", "ini", "pak", "mp4", "bem"]) || attachment())
}

/// The file with its addresses, or nothing when the archive's record is not usable.
pub fn media_file(value: &Value, source: Source) -> Option<PostFile> {
    let hosts = hosts(source)?;
    let path = text(value, "path");
    if path.len() < 2 || !path.starts_with('/') || !is_plain_path(path) {
        return None;
    }
    let name = Some(text(value, "name")).filter(|name| !name.is_empty()).or_else(|| path.rsplit('/').next())?;
    let name: String = name.chars().take(500).collect();
    let is_image = is_image_file(value);
    let preview_only = value["preview_only"] == true;
    // Kemono's details name the CDN server of each file; anything outside the archive's own domain is ignored.
    let address = |server: &str| Url::parse(server).ok()?.join(&format!("/data{path}")).ok();
    let mut url = address(text(value, "server"))
        .filter(|url| allowed_file_url(url.as_str(), source))
        .or_else(|| address(hosts.files))?;
    url.query_pairs_mut().append_pair("f", &name);
    let thumbnail = if is_image { format!("{}/thumbnail/data{path}", hosts.media) } else { String::new() };
    Some(PostFile {
        name,
        path: path.to_owned(),
        url: if preview_only { thumbnail.clone() } else { url.into() },
        thumbnail,
        is_image,
        preview_only,
        ..Default::default()
    })
}

/// A post's record completed with what its details say about the files.
pub fn merge_detail_files(post: &Value, detail: &Value) -> Value {
    let list = |value: &Value, name: &str| value[name].as_array().cloned().unwrap_or_default();
    let mut metadata = HashMap::<String, Map<String, Value>>::new();
    for item in ["attachments", "previews", "videos"].into_iter().flat_map(|name| list(detail, name)) {
        if let (Some(path), Some(fields)) = (item["path"].as_str().filter(|path| !path.is_empty()), item.as_object()) {
            metadata.entry(path.to_owned()).or_default().extend(fields.clone());
        }
    }
    let enrich = |mut file: Value| {
        let more = file["path"].as_str().and_then(|path| metadata.get(path));
        if let (Some(more), Some(fields)) = (more, file.as_object_mut()) {
            fields.extend(more.clone());
        }
        file
    };
    let mut attachments: Vec<Value> = Vec::new();
    for item in list(post, "attachments").into_iter().chain(list(detail, "attachments")).map(enrich) {
        match attachments.iter_mut().find(|known| known["path"] == item["path"]) {
            Some(known) => *known = item,
            None => attachments.push(item),
        }
    }
    let mut merged = post.clone();
    if let Some(fields) = merged.as_object_mut() {
        if let Some(file) = fields.get_mut("file") {
            *file = enrich(file.take());
        }
        fields.insert("attachments".into(), attachments.into());
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "/45/ff/45ffcae94a334e341101cf96c9b55b47d4f5671d7de6e85505f0d5bbde24f1fc.zip";

    fn raw(name: &str, path: &str) -> Value {
        json!({ "name": name, "path": path })
    }

    #[test]
    fn files_keep_their_name_in_the_query_and_come_from_the_archive_only() {
        let file = media_file(&raw("LynaeSkin.zip", PATH), Source::Pawchive).unwrap();
        assert_eq!(file.url, format!("https://file.pawchive.pw/data{PATH}?f=LynaeSkin.zip"));
        let file = media_file(&raw("中文 模组 & v2.zip", PATH), Source::Pawchive).unwrap();
        let url = Url::parse(&file.url).unwrap();
        assert_eq!(url.query_pairs().next().unwrap().1, "中文 模组 & v2.zip");
        assert!(!file.is_image);
        for name in ["photo.PNG", "photo.avif", "photo.SVG", "photo.heic"] {
            assert!(media_file(&raw(name, &format!("/aa/{name}")), Source::Pawchive).unwrap().is_image);
        }
        for url in [
            "file:///C:/test.zip",
            "https://kemono.cr.evil.test/data/a.zip",
            "https://user@kemono.cr/data/a.zip",
            "http://kemono.cr/data/a.zip",
            "https://evilkemono.cr/data/a.zip",
        ] {
            assert!(!allowed_file_url(url, Source::Kemono), "{url}");
        }
        assert!(allowed_file_url("https://gamebanana.com/dl/12", Source::Gamebanana));
        assert!(!allowed_file_url("https://gamebanana.com/dl/012", Source::Gamebanana));
        assert!(allowed_file_url("https://www.loverslab.com/x/attachment.php?id=7&key=a", Source::Loverslab));
        assert!(!allowed_file_url("https://www.loverslab.com/x/attachment.php?id=a", Source::Loverslab));
    }

    #[test]
    fn details_add_the_server_of_a_file_without_losing_pictures() {
        let (attachment, cover) = (raw("mod.zip", PATH), raw("cover.png", "/aa/cover.png"));
        let served = |file: &Value, server: &str| {
            let mut file = file.clone();
            file["server"] = server.into();
            file
        };
        let post = json!({ "id": "1", "file": cover, "attachments": [attachment] });
        let detail = json!({
            "attachments": [served(&attachment, "https://n3.kemono.cr")],
            "previews": [served(&cover, "https://n1.kemono.cr")]
        });
        let merged = merge_detail_files(&post, &detail);
        assert_eq!(merged["id"], "1");
        assert_eq!(merged["attachments"].as_array().unwrap().len(), 1);
        let url = |file: &Value| media_file(file, Source::Kemono).unwrap().url;
        assert!(url(&merged["attachments"][0]).starts_with("https://n3.kemono.cr/data/"));
        assert!(url(&merged["file"]).starts_with("https://n1.kemono.cr/data/"));
        assert!(url(&served(&attachment, "https://evil.test")).starts_with("https://kemono.cr/data/"));
    }
}
