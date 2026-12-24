//! What both kinds of packages take from GitHub: its addresses, the list of releases, and archives read in memory.

use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
    time::Duration,
};

use crate::{
    net::{self, DownloadOptions, errors},
    prelude::*,
};

/// Where GitHub is. Tests ask a server of their own.
#[derive(Clone, Debug)]
pub struct Hosts {
    pub api: String,
    pub site: String,
}

impl Default for Hosts {
    fn default() -> Self {
        // Nothing listens there, so no test reaches GitHub.
        let host = |address: &str| if cfg!(test) { "http://127.0.0.1:9".into() } else { address.into() };
        Self { api: host("https://api.github.com"), site: host("https://github.com") }
    }
}

/// A release as the REST API lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListedRelease {
    pub draft: bool,
    pub tag_name: String,
    pub body: Option<String>,
    pub assets: Vec<ListedAsset>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListedAsset {
    pub name: String,
    pub size: u64,
    /// `sha256:` and the digest.
    pub digest: Option<String>,
}

/// An answer in memory. `patience` is how long the server may stay silent.
pub fn request(
    url: &str,
    accept: Option<&str>,
    limit: u64,
    patience: Duration,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>> {
    let mut fetch = net::get(url).timeout(patience);
    if let Some(accept) = accept {
        fetch = fetch.header("Accept", accept);
    }
    let options = DownloadOptions::default().limit(limit).stall(patience);
    let mut body = Vec::new();
    net::save_body(fetch.send_ok()?, &mut body, &options, progress, &CancelToken::new())?;
    Ok(body)
}

/// What went wrong with a request, for the message about it: the status, `size` or `network`.
pub fn reason(error: &Error) -> String {
    match errors::status_of(error) {
        Some(status) => status.to_string(),
        None if error_code(error) == Some(errors::MISMATCH) => "size".into(),
        None => "network".into(),
    }
}

/// The ten newest releases of a repository.
pub fn releases(hosts: &Hosts, repository: &str, patience: Duration) -> Result<Vec<ListedRelease>> {
    let url = format!("{}/repos/{repository}/releases?per_page=10", hosts.api);
    let body = request(&url, Some("application/vnd.github+json"), 8 << 20, patience, |_, _| {})?;
    Ok(serde_json::from_slice(&body)?)
}

/// A ZIP archive in memory.
pub struct Archive<'a>(zip::ZipArchive<Cursor<&'a [u8]>>);

impl<'a> Archive<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        Ok(Self(zip::ZipArchive::new(Cursor::new(bytes))?))
    }

    /// The files by their path with forward slashes, and where each one is.
    pub fn files(&mut self) -> Result<BTreeMap<String, usize>> {
        let mut files = BTreeMap::new();
        for index in 0..self.0.len() {
            let entry = self.0.by_index_raw(index)?;
            let name = entry.name().replace('\\', "/");
            if !name.ends_with('/') {
                files.insert(name.strip_prefix("./").unwrap_or(&name).to_owned(), index);
            }
        }
        Ok(files)
    }

    /// One file. Fails when it holds more than `limit` bytes, whatever the archive says about it.
    pub fn read(&mut self, index: usize, limit: u64) -> Result<Vec<u8>> {
        let entry = self.0.by_index(index)?;
        ensure!(entry.size() <= limit, "an entry is larger than allowed");
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= limit, "an entry is larger than allowed");
        Ok(bytes)
    }
}
