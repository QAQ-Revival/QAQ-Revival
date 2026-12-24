//! Pictures of posts, kept on the disk.

use std::{
    fs,
    sync::{Arc, Once},
    time::{Duration, SystemTime},
};

use super::{
    definitions::{Source, safe_web_url},
    fetch, sessions,
    shared::Shared,
};
use crate::{net, prelude::*, support::hash};

const TIMEOUT: Duration = Duration::from_secs(25);
/// What a picture of a site may weigh, and one of an archive, which has originals.
const MAX_SITE: u64 = 8 << 20;
const MAX_ARCHIVE: u64 = 64 << 20;
/// Portraits of authors change under the same address.
const KEEP_PORTRAIT: Duration = Duration::from_secs(7 * 24 * 3600);
/// When the kept pictures weigh more than the first, the oldest go until they weigh the second.
const CACHE_LIMIT: u64 = 512 << 20;
const CACHE_KEPT: u64 = 384 << 20;

/// A picture of a post.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteImage {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// Where the pictures are kept. Everything in it can be deleted at any time.
pub fn folder() -> PathBuf {
    paths::profile_dir().join("site-images")
}

/// A picture of a post that was listed before. Callers that ask for the same one at the same time
/// share the request.
pub fn image(source: Source, game_id: &str, url: &str) -> Result<Arc<SiteImage>> {
    static RUNNING: Shared<Arc<SiteImage>> = Shared::new(usize::MAX);
    // Sites get their cookies with the request, so only addresses they named are asked for.
    let known = if source.is_archive() { safe_web_url(url).is_some() } else { sessions::is_remembered(source, game_id, url) };
    ensure!(known, t!("backend.siteSessions.unknownImage"));
    RUNNING.get(url, Duration::ZERO, || {
        let file = folder().join(hash::sha256(url));
        if let Some(image) = kept(&file, url) {
            return Ok(Arc::new(image));
        }
        let image = download(source, url)?;
        keep(&file, &image.bytes);
        Ok(Arc::new(image))
    })
}

fn download(source: Source, url: &str) -> Result<SiteImage> {
    let mut request = net::get(url).timeout(TIMEOUT);
    let mut limit = MAX_ARCHIVE;
    if !source.is_archive() {
        ensure!(!sessions::is_visited(source), t!("backend.siteSessions.imageVerificationPending"));
        request = request.client(&sessions::client(source)?).header("Referer", source.home());
        limit = MAX_SITE;
    }
    let reply = fetch::read(request, Some(limit)).map_err(|error| {
        if error_code(&error) == Some(net::errors::MISMATCH) { anyhow::anyhow!(t!("backend.siteSessions.imageTooLarge")) } else { error }
    })?;
    let kind = kind_of(&reply.body).filter(|_| reply.is_ok());
    let mime = kind.with_context(|| t!("backend.siteSessions.imageUnavailable"))?;
    Ok(SiteImage { mime, bytes: reply.body })
}

fn kept(file: &Path, url: &str) -> Option<SiteImage> {
    let age = fs::metadata(file).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    if url.contains("/icons/") && age > KEEP_PORTRAIT {
        return None;
    }
    let bytes = fs::read(file).ok()?;
    let mime = kind_of(&bytes)?;
    // The oldest go first, counted from when they were last seen.
    if age > Duration::from_secs(24 * 3600) && !url.contains("/icons/") {
        let _ = fs::File::options().write(true).open(file).and_then(|file| file.set_modified(SystemTime::now()));
    }
    Some(SiteImage { mime, bytes })
}

/// A picture that cannot be kept is only loaded again next time.
fn keep(file: &Path, bytes: &[u8]) {
    static TIDY: Once = Once::new();
    let Some(folder) = file.parent() else { return };
    let temporary = folder.join(format!("{}.tmp", uuid::Uuid::new_v4()));
    let saved = fs::create_dir_all(folder).and_then(|()| fs::write(&temporary, bytes)).and_then(|()| fs::rename(&temporary, file));
    if let Err(error) = saved {
        log::debug!("a picture was not kept: {error}");
        let _ = fs::remove_file(&temporary);
    }
    TIDY.call_once(|| {
        let folder = folder.to_owned();
        task::detach("site-images", move || tidy(&folder, CACHE_LIMIT, CACHE_KEPT));
    });
}

fn tidy(folder: &Path, limit: u64, kept: u64) {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let data = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((data.modified().ok()?, data.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    if total <= limit {
        return;
    }
    files.sort();
    for (_, size, path) in files {
        if total <= kept {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// Reads the kind of picture from its first bytes; servers often name another one.
fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'B', b'M', ..] => "image/bmp",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => "image/avif",
        _ => {
            let start = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
            let start = start.trim_start_matches('\u{feff}').trim_start();
            return (start.starts_with("<svg") || start.starts_with("<?xml") && start.contains("<svg")).then_some("image/svg+xml");
        }
    };
    Some(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_told_by_their_bytes_and_the_oldest_are_dropped() {
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(kind_of(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(kind_of(b"\0\0\0\x1cftypavif"), Some("image/avif"));
        assert_eq!(kind_of(b"<?xml version=\"1.0\"?><svg/>"), Some("image/svg+xml"));
        assert_eq!(kind_of(b"<html>blocked</html>"), None);

        let folder = tempfile::tempdir().unwrap();
        for (index, name) in ["old", "middle", "new"].iter().enumerate() {
            let file = folder.path().join(name);
            fs::write(&file, [0; 10]).unwrap();
            let time = SystemTime::now() - Duration::from_secs(1000 - index as u64 * 100);
            fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
        }
        tidy(folder.path(), 40, 10);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
        tidy(folder.path(), 25, 20);
        assert!(!folder.path().join("old").exists() && folder.path().join("new").exists());
    }
}
