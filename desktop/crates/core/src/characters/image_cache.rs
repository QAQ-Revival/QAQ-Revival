//! Pictures from the network, kept in `character-image-cache` under the digest of their address.
//! A changed address brings a new picture, and an old one stays usable offline.

use std::{
    fs,
    sync::{Arc, Condvar, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use url::Url;

use super::{
    catalog_source::image_url,
    fetch::{self, FetchError},
    single_flight::SingleFlight,
};
use crate::{net, prelude::*};

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_DOWNLOADS: usize = 4;

/// Whether these are the complete bytes of a picture. A page of text and a file that was cut
/// short are not.
fn is_image(bytes: &[u8]) -> bool {
    let number =
        |at: usize| bytes.get(at..at + 4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]) as usize);
    let length = bytes.len();
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => {
            length >= 32 && bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82")
        }
        [0xff, 0xd8, .., 0xff, 0xd9] => true,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => {
            length >= 20 && number(4).is_some_and(|size| size + 8 == length)
        }
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', .., 0x3b] => length >= 14,
        [b'B', b'M', ..] => length >= 54 && number(2) == Some(length),
        _ => false,
    }
}

type Fetch = dyn Fn(&str) -> Result<Vec<u8>> + Send + Sync;

pub(super) struct ImageCache {
    folder: PathBuf,
    fetch: Box<Fetch>,
    running: SingleFlight<Result<Arc<Vec<u8>>, String>>,
    slots: Mutex<usize>,
    freed: Condvar,
}

/// Takes one of the places for downloads and gives it back.
struct Slot<'a>(&'a ImageCache);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.slots.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.freed.notify_one();
    }
}

impl ImageCache {
    fn new(folder: PathBuf, fetch: Box<Fetch>) -> Self {
        Self { folder, fetch, running: SingleFlight::new(), slots: Mutex::new(0), freed: Condvar::new() }
    }

    pub fn shared() -> &'static Self {
        static CACHE: LazyLock<ImageCache> =
            LazyLock::new(|| ImageCache::new(paths::profile_dir().join("character-image-cache"), Box::new(download)));
        &CACHE
    }

    /// The file of a picture, whether it is there yet or not.
    pub fn file(&self, url: &str) -> PathBuf {
        let digest = Sha256::digest(url);
        let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        self.folder.join(name + ".img")
    }

    fn cached(&self, file: &Path) -> Option<Vec<u8>> {
        let size = fs::metadata(file).ok()?.len();
        let bytes = (size <= MAX_IMAGE_BYTES).then(|| fs::read(file))?;
        match bytes {
            Ok(bytes) => Some(bytes).filter(|bytes| is_image(bytes)),
            Err(error) => {
                warn!("character image cache: {error}");
                None
            }
        }
    }

    /// The bytes of a picture, downloaded from the first address that has it when it is not
    /// kept yet. A cache that cannot be written to does not keep it from being shown.
    pub fn get(&self, url: &str, fallbacks: &[String]) -> Result<Arc<Vec<u8>>> {
        let url = image_url(url).with_context(|| t!("backend.characterImageCache.invalidCharacterImageURL"))?;
        let file = self.file(&url);
        let load = || -> Result<Arc<Vec<u8>>> {
            if let Some(bytes) = self.cached(&file) {
                return Ok(Arc::new(bytes));
            }
            let slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
            let mut slots =
                self.freed.wait_while(slots, |used| *used >= MAX_DOWNLOADS).unwrap_or_else(PoisonError::into_inner);
            *slots += 1;
            drop(slots);
            let _slot = Slot(self);
            let mut failure = None;
            for address in std::iter::once(&url).chain(fallbacks) {
                match (self.fetch)(address) {
                    Ok(bytes) if is_image(&bytes) => {
                        if let Err(error) = self.store(&file, &bytes) {
                            warn!("character image cache: {error}");
                        }
                        return Ok(Arc::new(bytes));
                    }
                    Ok(_) => failure = Some(Error::msg(t!("backend.characterImageCache.invalidCharacterImage"))),
                    Err(error) => failure = Some(error),
                }
            }
            Err(failure.unwrap_or_else(|| Error::msg(t!("backend.characterImageCache.invalidCharacterImageURL"))))
        };
        self.running.run(&url, || load().map_err(|error| format!("{error:#}"))).map_err(Error::msg)
    }

    fn store(&self, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let temporary = file.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, file));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

/// Follows redirects itself: each one must lead to a site pictures may come from.
fn download(url: &str) -> Result<Vec<u8>> {
    let deadline = Instant::now() + TIMEOUT;
    let mut url = url.to_owned();
    for _ in 0..=5 {
        let response =
            net::get(&url).no_redirects().timeout(deadline.saturating_duration_since(Instant::now())).send()?;
        if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let location = response.headers().get("location").and_then(|value| value.to_str().ok());
            let next = location.and_then(|location| Url::parse(&url).ok()?.join(location).ok());
            url = next
                .and_then(|next| image_url(next.as_str()))
                .with_context(|| t!("backend.characterImageCache.invalidCharacterImageRedirect"))?;
            continue;
        }
        return fetch::read(response, deadline, MAX_IMAGE_BYTES).map_err(|error| match error {
            FetchError::Status(status) => {
                let key = "backend.characterImageCache.characterImageRequestFailedHTTPOrIsTooLarge";
                Error::msg(t!(key, status = status))
            }
            FetchError::TooLarge => Error::msg(t!("backend.characterImageCache.characterImageIsTooLarge")),
            FetchError::Other(error) => error,
        });
    }
    bail!(t!("backend.characterImageCache.tooManyCharacterImageRedirects"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        thread,
    };

    const SOURCE: &str = "https://api.encore.moe/portrait.png";

    fn png() -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(1, 1).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn files(folder: &Path) -> Vec<PathBuf> {
        fs::read_dir(folder).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default()
    }

    #[test]
    fn a_picture_is_downloaded_once_and_stays_usable_offline() {
        let folder = tempfile::tempdir().unwrap();
        let (calls, offline) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(true)));
        let cache = ImageCache::new(folder.path().into(), {
            let (calls, offline) = (calls.clone(), offline.clone());
            Box::new(move |_| {
                ensure!(!offline.load(Ordering::SeqCst), "offline");
                calls.fetch_add(1, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(20));
                Ok(png())
            })
        });
        // A failure leaves nothing behind and the next call tries again.
        assert!(cache.get(SOURCE, &[]).unwrap_err().to_string().contains("offline"));
        assert!(files(folder.path()).is_empty());
        offline.store(false, Ordering::SeqCst);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| assert_eq!(*cache.get(SOURCE, &[]).unwrap(), png()));
            }
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(files(folder.path()), [cache.file(SOURCE)]);

        // A damaged file is replaced.
        fs::write(cache.file(SOURCE), &png()[..40]).unwrap();
        assert_eq!(*cache.get(SOURCE, &[]).unwrap(), png());
        assert_eq!(fs::read(cache.file(SOURCE)).unwrap(), png());
        let restarted = ImageCache::new(folder.path().into(), Box::new(|_| bail!("offline")));
        assert_eq!(*restarted.get(SOURCE, &[]).unwrap(), png());
    }

    #[test]
    fn a_fallback_is_kept_under_the_first_address_and_a_read_only_cache_still_shows_pictures() {
        let folder = tempfile::tempdir().unwrap();
        let fetch = |url: &str| if url == SOURCE { Ok(b"<html>not a picture</html>".to_vec()) } else { Ok(png()) };
        let cache = ImageCache::new(folder.path().into(), Box::new(fetch));
        assert!(cache.get(SOURCE, &[]).is_err());
        let fallback = ["https://hw-media-cdn-mingchao.kurogame.com/outfit.jpg".to_owned()];
        assert_eq!(*cache.get(SOURCE, &fallback).unwrap(), png());
        assert_eq!(files(folder.path()), [cache.file(SOURCE)]);

        let blocked = folder.path().join("blocked");
        fs::write(&blocked, "keep").unwrap();
        let cache = ImageCache::new(blocked.clone(), Box::new(|_| Ok(png())));
        assert_eq!(*cache.get(SOURCE, &[]).unwrap(), png());
        assert_eq!(fs::read(&blocked).unwrap(), b"keep");
        assert!(cache.get("https://other.test/image.png", &[]).is_err());
    }
}
