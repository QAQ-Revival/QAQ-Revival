//! The games' icons, kept on disk once they were downloaded.

use std::{
    collections::HashSet,
    fs,
    sync::{Condvar, Mutex, PoisonError},
    time::Duration,
};

use crate::{games::settings::GameInfo, net, prelude::*, support::hash};

const LIMIT: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

fn cached(url: &str) -> PathBuf {
    paths::profile_dir().join("game-icon-cache").join(format!("{}.img", hash::sha1(url)))
}

/// An address that is a file already, as games the user added may have.
fn local(address: &str) -> Option<PathBuf> {
    let path = address.strip_prefix("file:///").unwrap_or(address);
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

/// Where a game's icon may come from, the best first: a picture the user chose, then the addresses on the network.
pub fn addresses(game: &GameInfo) -> Vec<String> {
    let own = Some(&game.icon).filter(|icon| local(icon).is_some_and(|file| file.is_file()));
    own.into_iter().chain(&game.icon_urls).cloned().collect()
}

/// The icon as it is on disk now: a file, or one downloaded before.
pub fn icon_on_disk(urls: &[String]) -> Option<PathBuf> {
    urls.iter().map(|url| local(url).unwrap_or_else(|| cached(url))).find(|file| file.is_file())
}

/// The icon as a file. Downloads it when it is not on disk; the pictures after the first stand in for one that
/// cannot be had.
pub fn icon_file(urls: &[String]) -> Result<PathBuf> {
    if let Some(file) = icon_on_disk(urls) {
        return Ok(file);
    }
    let mut failure = Error::msg("no icon");
    for url in urls.iter().filter(|url| local(url).is_none()) {
        match download(url) {
            Ok(file) => return Ok(file),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// The addresses that are being fetched. The rail and the light behind the window want the same icon at the same
/// moment.
static FETCHING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static FETCHED: Condvar = Condvar::new();

/// The right to fetch an address, until it is dropped.
struct Turn<'a>(&'a str);

impl<'a> Turn<'a> {
    /// Waits while somebody else fetches the address.
    fn take(url: &'a str) -> Self {
        let mut fetching = FETCHING.lock().unwrap_or_else(PoisonError::into_inner);
        while !fetching.get_or_insert_default().insert(url.to_owned()) {
            fetching = FETCHED.wait(fetching).unwrap_or_else(PoisonError::into_inner);
        }
        Self(url)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Some(fetching) = FETCHING.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            fetching.remove(self.0);
        }
        FETCHED.notify_all();
    }
}

fn download(url: &str) -> Result<PathBuf> {
    let _turn = Turn::take(url);
    if cached(url).is_file() {
        return Ok(cached(url));
    }
    let bytes = net::get(url).timeout(TIMEOUT).bytes(LIMIT)?;
    // An answer that is a web page must not be kept as the icon.
    image::guess_format(&bytes)?;
    let file = cached(url);
    fs::create_dir_all(file.parent().context("no folder")?)?;
    let partial = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&partial, bytes)?;
    fs::rename(&partial, &file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_address_is_fetched_by_one_at_a_time() {
        let (inside, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    let _turn = Turn::take("https://example.invalid/icon.png");
                    most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    inside.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }
}
