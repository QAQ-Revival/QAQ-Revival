//! Finding the latest release on GitHub, downloading its archive and unpacking it.

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;
use reqwest::header::HeaderMap;

use super::payload::{
    MAX_BYTES, MAX_MANIFEST, RELEASE, UNRAR, check_name, check_space, digest, fail, failure, failure_of, file, is_digest, version_parts,
};
use crate::{
    net::{self, DownloadOptions, Method, Response, Url},
    prelude::*,
    system::launch::Program,
    task::CancelToken,
};

pub const REPOSITORY: &str = "https://github.com/Mira-Tools/Mira/releases/";
const API: &str = "https://api.github.com/repos/Mira-Tools/Mira/releases/latest";
const REDIRECTS: [u16; 5] = [301, 302, 303, 307, 308];

/// A request without cookies whose redirects are answers.
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// How long the answer may take to begin.
    pub timeout: Duration,
}

pub type Transport = dyn Fn(&Request, &CancelToken) -> Result<Response> + Send + Sync;
/// Unpacks an archive with the given UnRAR into a new folder.
pub type Extract = dyn Fn(&Path, &Path, &Path, &CancelToken) -> Result<()> + Send + Sync;

pub fn send(request: &Request, cancel: &CancelToken) -> Result<Response> {
    let headers = request.headers.iter().map(|(name, value)| ((*name).to_owned(), value.clone()));
    net::fetch(request.method.clone(), &request.url).headers(headers).timeout(request.timeout).no_redirects().cancel(cancel).send()
}

/// A release as GitHub describes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubRelease {
    pub tag_name: String,
    pub html_url: String,
    pub draft: bool,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub body: Option<String>,
    pub assets: Vec<GithubAsset>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub state: Option<String>,
    pub size: Option<u64>,
    pub digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// The files of a release the manager installs by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortableAssets {
    pub name: String,
    pub archive: Asset,
    pub checksum: Asset,
}

fn archive_names(version: &str) -> [String; 2] {
    ["Mira", "QAQ-Revival"].map(|product| format!("{product}-{version}-win-x64-portable.rar"))
}

pub fn portable_assets(release: &GithubRelease) -> Option<PortableAssets> {
    let version = release.tag_name.strip_prefix('v').filter(|version| version_parts(version).is_some())?;
    if release.html_url != format!("{REPOSITORY}tag/v{version}") || release.draft || release.prerelease {
        return None;
    }
    let find = |name: &str, limit: u64| {
        let mut matching = release.assets.iter().filter(|asset| asset.name == name);
        let asset = matching.next().filter(|_| matching.next().is_none())?;
        let url = format!("{REPOSITORY}download/v{version}/{name}");
        let uploaded = asset.state.as_deref().is_none_or(|state| state.is_empty() || state == "uploaded");
        let size = asset.size.filter(|size| (1..=limit).contains(size))?;
        let sha256 = match &asset.digest {
            Some(digest) => Some(digest.strip_prefix("sha256:").map(str::to_lowercase).filter(|digest| is_digest(digest))?),
            None => None,
        };
        (asset.browser_download_url == url && uploaded).then_some(Asset { url, size, sha256 })
    };
    // A partial or invalid Mira release must not silently select a different archive.
    let [primary, legacy] = archive_names(version);
    let checksum_name = format!("{primary}.sha256");
    let name = if release.assets.iter().any(|asset| asset.name == primary || asset.name == checksum_name) { primary } else { legacy };
    let archive = find(&name, 2 << 30)?;
    let checksum = find(&format!("{name}.sha256"), 512)?;
    Some(PortableAssets { name, archive, checksum })
}

/// Follows the redirects of a download, which may only lead to GitHub's own storage.
fn request_asset(send: &Transport, url: &str, method: Method, timeout: Duration, cancel: &CancelToken) -> Result<Response> {
    let mut url = url.to_owned();
    for _ in 0..=3 {
        cancel.check()?;
        let response = send(&Request { method: method.clone(), url: url.clone(), headers: Vec::new(), timeout }, cancel)?;
        if !REDIRECTS.contains(&response.status().as_u16()) {
            return Ok(response);
        }
        let location = response.headers().get("location").and_then(|location| location.to_str().ok()).unwrap_or_default();
        let next = Url::parse(&url)?.join(location)?;
        let origin = next.origin().ascii_serialization();
        let trusted = ["https://release-assets.githubusercontent.com", "https://objects.githubusercontent.com"].contains(&origin.as_str());
        if !trusted || !next.username().is_empty() || next.password().is_some() {
            return fail("untrusted", "");
        }
        url = next.into();
    }
    fail("untrusted", "")
}

/// The release GitHub's public page points at, without the API. Only the tag is taken from the
/// answer; the addresses of the files are built from it.
fn linked_release(send: &Transport, timeout: Duration, cancel: &CancelToken) -> Result<GithubRelease> {
    let latest = format!("{REPOSITORY}latest");
    let response = send(&Request { method: Method::HEAD, url: latest, headers: Vec::new(), timeout }, cancel)?;
    let location = response.headers().get("location").and_then(|location| location.to_str().ok());
    let Some(location) = location.filter(|_| REDIRECTS.contains(&response.status().as_u16())) else {
        return fail("downloadFailed", "");
    };
    let page = String::from(Url::parse(REPOSITORY)?.join(location)?);
    let tag = page.strip_prefix(&format!("{REPOSITORY}tag/")).unwrap_or_default();
    let Some(version) = tag.strip_prefix('v').filter(|version| version_parts(version).is_some()) else {
        return fail("untrusted", "");
    };
    let mut assets = Vec::new();
    for archive in archive_names(version) {
        let work = [archive.clone(), format!("{archive}.sha256")].map(|name| {
            move || -> Result<Option<GithubAsset>> {
                let url = format!("{REPOSITORY}download/{tag}/{name}");
                let head = request_asset(send, &url, Method::HEAD, timeout, cancel)?;
                let size = head.headers().get("content-length").and_then(|size| size.to_str().ok()?.parse().ok());
                Ok((head.status() == 200).then_some(GithubAsset { name, browser_download_url: url, size, ..Default::default() }))
            }
        });
        assets = task::parallel(work.into(), 2).into_iter().collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
        if !assets.is_empty() {
            break;
        }
    }
    Ok(GithubRelease { tag_name: tag.to_owned(), html_url: page.clone(), assets, ..Default::default() })
}

/// What a look for the latest release brought.
#[derive(Clone, Debug, Default)]
pub struct Latest {
    pub status: u16,
    /// Set with status 200.
    pub release: Option<GithubRelease>,
    pub etag: String,
    /// Read from the public page because the API could not be used. It has no notes.
    pub web: bool,
}

pub struct Lookup<'a> {
    pub etag: &'a str,
    /// The API has said when to come back.
    pub skip_api: bool,
    /// Gets the headers of an answer that refuses more requests.
    pub limited: &'a dyn Fn(&HeaderMap),
    /// How long both ways together may take.
    pub time: Duration,
}

/// Asks the API, and the public release page when the API refuses or fails.
pub fn latest_release(send: &Transport, lookup: &Lookup, cancel: &CancelToken) -> Result<Latest> {
    let started = std::time::Instant::now();
    let mut status = 429;
    let mut network = None;
    if !lookup.skip_api {
        let mut headers = vec![("Accept", "application/vnd.github+json".to_owned()), ("X-GitHub-Api-Version", "2022-11-28".to_owned())];
        if !lookup.etag.is_empty() {
            headers.push(("If-None-Match", lookup.etag.to_owned()));
        }
        let timeout = Duration::from_secs(7).min(lookup.time);
        match send(&Request { method: Method::GET, url: API.into(), headers, timeout }, cancel) {
            Ok(response) => {
                status = response.status().as_u16();
                match status {
                    200 => {
                        let etag = response.headers().get("etag").and_then(|etag| etag.to_str().ok()).unwrap_or_default().to_owned();
                        let mut body = Vec::new();
                        let options = DownloadOptions::default().limit(MAX_MANIFEST).stall(timeout);
                        let answer = net::save_body(response, &mut body, &options, |_, _| {}, cancel)
                            .and_then(|_| Ok(serde_json::from_slice::<GithubRelease>(&body)?));
                        match answer {
                            Ok(release) if !release.tag_name.is_empty() => {
                                return Ok(Latest { status, release: Some(release), etag, web: false });
                            }
                            Ok(_) => network = Some(Error::msg(t!("backend.softwareUpdates.invalidRelease"))),
                            Err(error) => {
                                cancel.check()?;
                                network = Some(error);
                            }
                        }
                    }
                    403 | 429 => (lookup.limited)(response.headers()),
                    304 => return Ok(Latest { status, ..Default::default() }),
                    _ => {}
                }
            }
            Err(error) => {
                cancel.check()?;
                network = Some(error);
            }
        }
    }
    let left = lookup.time.saturating_sub(started.elapsed()).max(Duration::from_secs(1));
    match linked_release(send, left, cancel) {
        Ok(release) => Ok(Latest { status: 200, release: Some(release), etag: String::new(), web: true }),
        Err(error) => {
            cancel.check()?;
            match network {
                Some(network) => Err(network),
                None if failure_of(&error).is_some_and(|failure| failure.code == "untrusted") => Err(error),
                None => Ok(Latest { status, ..Default::default() }),
            }
        }
    }
}

/// Downloads a file that must have the size and digest of `asset`. Returns its digest.
fn download_asset(send: &Transport, asset: &Asset, file: &Path, mut progress: impl FnMut(u64), cancel: &CancelToken) -> Result<String> {
    let response = request_asset(send, &asset.url, Method::GET, Duration::from_secs(60), cancel)?;
    if response.status() != 200 {
        return fail("downloadFailed", "");
    }
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(file)?;
    let mut options = DownloadOptions::default().size(asset.size);
    if let Some(sha256) = &asset.sha256 {
        options = options.sha256(sha256);
    }
    match net::save_body(response, &mut output, &options, |received, _| progress(received), cancel) {
        Ok(downloaded) => Ok(downloaded.sha256),
        Err(error) if error_code(&error) == Some(net::errors::MISMATCH) => fail("checksum", ""),
        Err(error) if net::errors::is_network_failure(&error) => fail("downloadFailed", ""),
        Err(error) => Err(error),
    }
}

/// Checks UnRAR's technical listing, English or Chinese. A release has plain files and folders
/// only. Returns the unpacked size.
fn check_listing(text: &str) -> Result<u64> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*(?:Name|名称): ").unwrap());
    static FOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:Type|类型): (?:Directory|目录)\s*$").unwrap());
    static FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:Type|类型): (?:File|文件)\s*$").unwrap());
    static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:Size|大小): ([0-9]+)\s*$").unwrap());
    let mut seen = HashSet::new();
    let mut bytes: u64 = 0;
    for record in NAME.split(text).skip(1) {
        let mut lines = record.lines();
        let mut line = || lines.next().unwrap_or_default();
        let (name, kind, size) = (line().replace('\\', "/"), line(), line());
        check_name(&name)?;
        if !seen.insert(name.to_lowercase()) {
            return fail("unsafePath", &name);
        }
        if FOLDER.is_match(kind) {
            continue;
        }
        let size = SIZE.captures(size).filter(|_| FILE.is_match(kind)).ok_or_else(|| failure("unsafePath", &name))?;
        let size = size[1].parse().unwrap_or(u64::MAX);
        bytes = bytes.saturating_add(size);
        if bytes > MAX_BYTES || name == RELEASE && size > MAX_MANIFEST {
            return fail("badManifest", &name);
        }
    }
    if seen.contains(RELEASE) { Ok(bytes) } else { fail("badManifest", RELEASE) }
}

pub fn unpack(program: &Path, archive: &Path, target: &Path, cancel: &CancelToken) -> Result<()> {
    let run = |command: &str, rest: &[&OsStr]| {
        let options = [command, "-cfg-", "-p-", "-scfr", "-c-"];
        Program::new(program).args(options).args(rest.iter().copied()).cancel(cancel).run()?.checked()
    };
    let listing = run("lt", &[archive.as_os_str()])?.text();
    check_space(target.parent().unwrap_or(target), check_listing(&listing)?)?;
    fs::create_dir(target)?;
    let mut folder = target.as_os_str().to_owned();
    folder.push("\\");
    run("x", &[OsStr::new("-idq"), OsStr::new("-ol-"), OsStr::new("-o-"), archive.as_os_str(), &folder])?;
    Ok(())
}

/// Where a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Received(u64, u64),
    Verifying,
}

pub struct Download<'a> {
    pub root: &'a Path,
    pub assets: &'a PortableAssets,
    /// The slot. The files end up in `payload`.
    pub directory: &'a Path,
    /// What UnRAR must be, since it reads what was downloaded.
    pub unrar_sha256: &'a str,
    pub send: &'a Transport,
    pub extract: &'a Extract,
}

/// Downloads a release, checks and unpacks it. Returns the digest of its manifest.
pub fn prepare(download: &Download, mut progress: impl FnMut(Step), cancel: &CancelToken) -> Result<String> {
    let &Download { root, assets: PortableAssets { name, archive, checksum }, directory, unrar_sha256, send, extract } = download;
    if file(root, UNRAR)?.is_none() {
        return fail("unpack", "");
    }
    let rar = directory.join(name);
    let sidecar = directory.join(format!("{name}.sha256"));
    check_space(root, archive.size)?;
    download_asset(send, checksum, &sidecar, |_| {}, cancel)?;
    let line = fs::read_to_string(&sidecar).unwrap_or_default();
    let expected = line.trim_end().strip_suffix(&format!("  {name}")).map(str::to_lowercase).filter(|digest| is_digest(digest));
    let Some(expected) = expected.filter(|expected| archive.sha256.as_ref().is_none_or(|digest| digest == expected)) else {
        return fail("checksum", "");
    };
    if download_asset(send, archive, &rar, |received| progress(Step::Received(received, archive.size)), cancel)? != expected {
        return fail("checksum", "");
    }
    cancel.check()?;
    progress(Step::Verifying);
    if digest(root, UNRAR, cancel)?.as_deref() != Some(unrar_sha256) {
        return fail("modifiedFile", UNRAR);
    }
    let payload = directory.join("payload");
    if let Err(error) = extract(&root.join(UNRAR), &rar, &payload, cancel) {
        cancel.check()?;
        return if failure_of(&error).is_some() { Err(error) } else { fail("unpack", "") };
    }
    fs::remove_file(rar)?;
    fs::remove_file(sidecar)?;
    digest(&payload, RELEASE, cancel)?.ok_or_else(|| failure("badManifest", RELEASE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_has_plain_files_only_and_each_once() {
        let entry = "        Name: release-manifest.json\r\n        Type: File\r\n        Size: 23\r\n\r\n";
        assert_eq!(check_listing(entry).unwrap(), 23);
        assert_eq!(check_listing("名称: release-manifest.json\n类型: 文件\n大小: 5\n名称: resources\n类型: 目录\n").unwrap(), 5);
        for bad in [
            format!("{entry}{entry}"),
            format!("{entry}Name: resources\nType: Symbolic link\n"),
            format!("{entry}Name: ..\\x\nType: File\nSize: 1\n"),
            "Name: resources\nType: Directory\n".into(),
        ] {
            assert!(check_listing(&bad).is_err());
        }
    }

    #[test]
    fn only_the_two_expected_files_of_a_stable_release_are_taken() {
        let [name, old] = archive_names("1.1.0");
        let asset = |name: String| GithubAsset {
            browser_download_url: format!("{REPOSITORY}download/v1.1.0/{name}"),
            size: Some(100),
            digest: Some(format!("sha256:{}", "A".repeat(64))),
            name,
            ..Default::default()
        };
        let release = GithubRelease {
            tag_name: "v1.1.0".into(),
            html_url: format!("{REPOSITORY}tag/v1.1.0"),
            assets: vec![asset(name.clone()), asset(format!("{name}.sha256"))],
            ..Default::default()
        };
        assert_eq!(portable_assets(&release).unwrap().archive.sha256, Some("a".repeat(64)));
        let mut both = release.clone();
        both.assets.extend([asset(old.clone()), asset(format!("{old}.sha256"))]);
        assert_eq!(portable_assets(&both).unwrap().name, name);
        both.assets.remove(0);
        assert!(portable_assets(&both).is_none());
        both.assets.remove(0);
        assert_eq!(portable_assets(&both).unwrap().name, old);
        let refused: [fn(&mut GithubRelease); 5] = [
            |release| release.assets.truncate(1),
            |release| release.assets[0].browser_download_url = "https://example.invalid/x".into(),
            |release| release.assets[1].size = Some(513),
            |release| release.prerelease = true,
            |release| release.assets[0].digest = Some("sha256:x".into()),
        ];
        for change in refused {
            let mut release = release.clone();
            change(&mut release);
            assert_eq!(portable_assets(&release), None);
        }
    }
}
