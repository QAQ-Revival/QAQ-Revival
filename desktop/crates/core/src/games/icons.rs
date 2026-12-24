//! The games' icons, kept on disk once they were downloaded.

use std::{fs, time::Duration};

use crate::{net, prelude::*, support::hash};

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

fn download(url: &str) -> Result<PathBuf> {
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
