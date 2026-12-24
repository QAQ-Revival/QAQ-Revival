//! The upstream's releases of EFF.

use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use memchr::memmem;
use regex::Regex;

use super::vulkan_packages::OfficialUpdates;
use crate::{json_store, net, prelude::*, support::hash};

pub const REPOSITORY: &str = "ssice-a/EFF";
/// The release this version of the manager was checked against, by the digest GitHub publishes for it.
pub const PINNED: (&str, &str) = ("2.0.12", "8882de2a9bbd4085571e9cf152765d1bf1b4e1a750f284fc92bb946285167dfc");
const MAX_ZIP: u64 = 32 * 1024 * 1024;
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const MAX_PAGE: u64 = 8 * 1024 * 1024;

/// What a release puts beside the game. The compiler is a file of the game, too.
pub const PROXIES: [&str; 2] = ["d3dcompiler_47.dll", "vulkan-1.dll"];
pub const PLUGIN_FILES: [&str; 4] =
    ["plugin/eff.dll", "plugin/package-protocol.json", "plugin/LICENSE", "plugin/THIRD_PARTY_NOTICES"];
/// It is the player's and only written when missing.
pub const SETTINGS_FILE: &str = "plugin/eff.ini";
/// Both proxies of EFF, and of ApplePie Manager whose loader it shares, read this file before they load
/// `plugin\*.dll`.
const PROXY_MARK: &[u8] = br"plugin\applepie_manager_config.txt";

pub fn is_proxy(bytes: &[u8]) -> bool {
    memmem::find(bytes, PROXY_MARK).is_some()
}

/// The files of a package by their documented path.
pub(super) type PackageFiles = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub sha256: String,
}

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.eff.{key}")))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let numbers = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
    parts.next().is_none().then_some(numbers)
}

/// Whether `left` is a later release than `right`.
pub fn is_newer(left: &str, right: &str) -> bool {
    numbers(left).zip(numbers(right)).is_some_and(|(left, right)| left > right)
}

fn zip_name(version: &str) -> String {
    format!("EFF_v{version}_dll.zip")
}

fn checked(info: ReleaseInfo) -> Result<ReleaseInfo> {
    let digest = info.sha256.len() == 64 && info.sha256.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    ensure!(digest && numbers(&info.version).is_some(), failure("invalidRelease"));
    Ok(info)
}

/// Only the files EFF documents for the game's folder are taken; anything else in the archive is left.
fn read_package(bytes: &[u8]) -> Result<PackageFiles> {
    let invalid = || failure("invalidPackage");
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid())?;
    let mut files = PackageFiles::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| invalid())?;
        let name = entry.name().replace('\\', "/");
        let wanted = PROXIES.iter().chain(&PLUGIN_FILES).any(|known| *known == name) || name == SETTINGS_FILE;
        if entry.is_dir() || !wanted {
            continue;
        }
        ensure!(entry.size() <= MAX_ENTRY, invalid());
        let mut contents = Vec::new();
        entry.by_ref().take(MAX_ENTRY + 1).read_to_end(&mut contents).map_err(|_| invalid())?;
        ensure!(contents.len() as u64 <= MAX_ENTRY, invalid());
        files.insert(name, contents);
    }
    let complete = PLUGIN_FILES[..2].iter().all(|name| files.contains_key(*name))
        && PROXIES.iter().all(|name| files.get(*name).is_some_and(|bytes| is_proxy(bytes)));
    ensure!(complete, invalid());
    Ok(files)
}

#[derive(Deserialize)]
struct Asset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

fn release_info(release: &Release) -> Option<ReleaseInfo> {
    let version = release.tag_name.strip_prefix('v').filter(|version| !release.draft && numbers(version).is_some())?;
    let asset = release.assets.iter().find(|asset| asset.name == zip_name(version) && asset.size <= MAX_ZIP)?;
    let digest = asset.digest.as_deref()?;
    let sha256 = digest.strip_prefix("sha256:").unwrap_or(digest).to_lowercase();
    checked(ReleaseInfo { version: version.to_owned(), sha256 }).ok()
}

/// Gets a page or file: the address, what to accept, and the most bytes it may have.
pub(super) type Fetch = Box<dyn Fn(&str, &str, u64) -> Result<Vec<u8>> + Send + Sync>;

pub(super) fn fetch_from_network(url: &str, accept: &str, limit: u64) -> Result<Vec<u8>> {
    net::get(url).header("Accept", accept).timeout(Duration::from_secs(20)).bytes(limit)
}

/// The error of a request in EFF's words, with the status of the answer if there was one.
fn request_failure(key: &str, error: Error) -> Error {
    let status = match net::errors::status_of(&error) {
        Some(status) => status.to_string(),
        None if error_code(&error) == Some(net::errors::MISMATCH) => "size".into(),
        None => return error,
    };
    anyhow::anyhow!(t!(format!("backend.eff.{key}"), status = status))
}

/// The REST API allows 60 anonymous requests an hour per address; the release page lists the same
/// digests without that limit.
fn release_page(fetch: &Fetch) -> Result<ReleaseInfo> {
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"/releases/expanded_assets/(v\d+\.\d+\.\d+)["']"#).expect("a valid pattern"));
    static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").expect("a valid pattern"));
    static DIGEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)sha256:([a-f0-9]{64})").expect("a valid pattern"));
    let text = |url: String| -> Result<String> {
        let bytes = fetch(&url, "text/html", MAX_PAGE).map_err(|error| request_failure("updateCheckFailed", error))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    let page = text(format!("https://github.com/{REPOSITORY}/releases"))?;
    let tag = TAG.captures(&page).ok_or_else(|| failure("invalidRelease"))?[1].to_owned();
    let version = tag.trim_start_matches('v');
    let file = format!("/{REPOSITORY}/releases/download/{tag}/{}", zip_name(version));
    let assets = text(format!("https://github.com/{REPOSITORY}/releases/expanded_assets/{tag}"))?;
    let digest = ROW
        .captures_iter(&assets)
        .filter(|row| row[1].contains(&file))
        .find_map(|row| DIGEST.captures(&row[1]).map(|digest| digest[1].to_lowercase()));
    checked(ReleaseInfo { version: version.to_owned(), sha256: digest.ok_or_else(|| failure("invalidRelease"))? })
}

/// `versions.json`: the release in use and what the last check found.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Catalog {
    selected: Option<ReleaseInfo>,
    available: Option<ReleaseInfo>,
    error: Option<String>,
    checked_at: Option<String>,
}

pub(super) struct EffPackages {
    folder: PathBuf,
    fetch: Fetch,
    catalog: Mutex<Option<Catalog>>,
}

impl EffPackages {
    pub fn new(folder: PathBuf, fetch: Fetch) -> Self {
        Self { folder, fetch, catalog: Mutex::new(None) }
    }

    fn file(&self) -> PathBuf {
        self.folder.join("versions.json")
    }

    fn load(&self) -> Catalog {
        if !self.file().exists() {
            return Catalog::default();
        }
        let saved = json_store::read::<Catalog>(&self.file()).and_then(|saved| {
            saved.selected.iter().chain(&saved.available).try_for_each(|info| checked(info.clone()).map(|_| ()))?;
            Ok(Catalog { error: None, ..saved })
        });
        saved.unwrap_or_else(|_| Catalog { error: Some(t!("backend.eff.storageReadFailed")), ..Default::default() })
    }

    fn catalog(&self) -> Catalog {
        self.catalog.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| self.load()).clone()
    }

    fn change(&self, change: impl FnOnce(&mut Catalog)) -> Result<()> {
        let mut catalog = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = catalog.clone().unwrap_or_else(|| self.load());
        change(&mut next);
        json_store::write(&self.file(), &next)?;
        *catalog = Some(next);
        Ok(())
    }

    /// The release an official installation uses.
    pub fn selected(&self) -> ReleaseInfo {
        let pinned = || ReleaseInfo { version: PINNED.0.into(), sha256: PINNED.1.into() };
        self.catalog().selected.unwrap_or_else(pinned)
    }

    /// The release the last check found.
    pub fn pending(&self) -> Option<ReleaseInfo> {
        self.catalog().available
    }

    /// The files of a release. The archive is held against its published digest, from the cache first,
    /// before anything in it is read.
    pub fn ensure(&self, info: &ReleaseInfo) -> Result<PackageFiles> {
        let ReleaseInfo { version, sha256 } = checked(info.clone())?;
        let name = zip_name(&version);
        let file = self.folder.join(&version).join(&name);
        if let Some(bytes) = fs::read(&file).ok().filter(|bytes| hash::sha256(bytes) == sha256) {
            return read_package(&bytes);
        }
        let url = format!("https://github.com/{REPOSITORY}/releases/download/v{version}/{name}");
        let bytes = (self.fetch)(&url, "*/*", MAX_ZIP).map_err(|error| request_failure("downloadFailed", error))?;
        ensure!(hash::sha256(&bytes) == sha256, t!("backend.eff.checksumFailed", name = name));
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&file, &bytes)?;
        read_package(&bytes)
    }

    /// Looks for a newer release. A failure becomes part of the state.
    pub fn check_updates(&self) -> Result<()> {
        let listed = || -> Result<ReleaseInfo> {
            // The list, unlike `/releases/latest`, has the pre-releases, which are taken as soon as they are out.
            let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=10");
            let answer = (self.fetch)(&url, "application/vnd.github+json", MAX_PAGE)?;
            let releases: Vec<Release> = serde_json::from_slice(&answer)?;
            releases.iter().find_map(release_info).ok_or_else(|| failure("invalidRelease"))
        };
        let found = listed().or_else(|_| release_page(&self.fetch));
        self.change(|catalog| {
            catalog.checked_at = Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            catalog.error = found.as_ref().err().map(Error::to_string);
            if let Ok(found) = found {
                catalog.available = Some(found);
            }
        })
    }

    /// Makes a release the one official installations use.
    pub fn commit(&self, info: &ReleaseInfo) -> Result<()> {
        let info = checked(info.clone())?;
        self.change(|catalog| catalog.selected = Some(info))
    }

    pub fn state(&self) -> OfficialUpdates {
        let version = self.selected().version;
        let Catalog { available, error, checked_at, .. } = self.catalog();
        let update_available = available.as_ref().is_some_and(|available| is_newer(&available.version, &version));
        OfficialUpdates { checked_at, error, version, available: available.map(|available| available.version), update_available }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;

    pub fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in files {
            archive.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(contents).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn proxy(name: &str) -> Vec<u8> {
        [name.as_bytes(), b" proxy ", PROXY_MARK].concat()
    }

    fn release_archive(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let (compiler, vulkan) = (proxy("compiler"), proxy("vulkan"));
        let mut files: Vec<(&str, &[u8])> = vec![
            ("d3dcompiler_47.dll", &compiler),
            ("vulkan-1.dll", &vulkan),
            ("plugin/eff.dll", b"eff"),
            ("plugin/package-protocol.json", b"{}"),
        ];
        files.extend(extra);
        archive(&files)
    }

    #[test]
    fn a_package_is_read_from_the_documented_files_only() {
        let files = read_package(&release_archive(&[("plugin/eff.ini", b"[Hotkeys]"), ("extra/tool.exe", b"x")])).unwrap();
        let names: Vec<_> = files.keys().map(String::as_str).collect();
        assert_eq!(names, ["d3dcompiler_47.dll", "plugin/eff.dll", "plugin/eff.ini", "plugin/package-protocol.json", "vulkan-1.dll"]);
        let broken: &[(&str, &[u8])] =
            &[("d3dcompiler_47.dll", b"not a proxy"), ("plugin/eff.dll", b"x"), ("plugin/package-protocol.json", b"{}")];
        assert!(read_package(&archive(broken)).is_err());
        assert!(read_package(b"no archive").is_err());
    }

    #[test]
    fn a_release_counts_with_its_archive_and_digest_only() {
        let info = |release: Value| release_info(&serde_json::from_value(release).unwrap());
        let digest = format!("sha256:{}", "b".repeat(64));
        let asset = json!([{ "name": "EFF_v2.0.13_dll.zip", "size": 10, "digest": digest }]);
        let found = info(json!({ "tag_name": "v2.0.13", "prerelease": true, "assets": asset }));
        assert_eq!(found, Some(ReleaseInfo { version: "2.0.13".into(), sha256: "b".repeat(64) }));
        assert_eq!(info(json!({ "tag_name": "v2.0.13", "draft": true, "assets": asset })), None);
        assert_eq!(info(json!({ "tag_name": "v2.0.13", "assets": [{ "name": "EFF_Tools.zip", "digest": digest }] })), None);
        assert_eq!(info(json!({ "tag_name": "v2.0.12-hotfix.2", "assets": [] })), None);
        assert!(is_newer("2.0.13", "2.0.12") && !is_newer("2.0.12", "2.0.12") && is_newer("2.0.100", "2.0.12"));
    }

    #[test]
    fn a_check_falls_back_to_the_release_page_and_a_download_is_verified() {
        let folder = tempfile::tempdir().unwrap();
        let archive = release_archive(&[]);
        let digest = hash::sha256(&archive);
        let served = archive.clone();
        let fetch = move |url: &str, _: &str, _: u64| -> Result<Vec<u8>> {
            let row = format!("<li class=\"x\"><a href=\"/{REPOSITORY}/releases/download/v2.0.13/EFF_v2.0.13_dll.zip\">sha256:{digest}</a></li>");
            match url {
                url if url.starts_with("https://api.github.com") => bail!("rate limit"),
                url if url.ends_with("/releases") => Ok(b"src=\"/x/releases/expanded_assets/v2.0.13\"".to_vec()),
                url if url.ends_with("expanded_assets/v2.0.13") => Ok(row.into_bytes()),
                url if url.ends_with("v2.0.13/EFF_v2.0.13_dll.zip") => Ok(served.clone()),
                url if url.ends_with(".zip") => Ok(b"something else".to_vec()),
                _ => bail!("unexpected {url}"),
            }
        };
        let packages = EffPackages::new(folder.path().into(), Box::new(fetch));
        assert_eq!((packages.state().version.as_str(), packages.state().available), (PINNED.0, None));
        packages.check_updates().unwrap();
        let state = packages.state();
        assert_eq!((state.available.as_deref(), state.update_available, state.error), (Some("2.0.13"), true, None));
        let pending = packages.pending().unwrap();
        assert!(packages.ensure(&pending).unwrap().contains_key("plugin/eff.dll"));
        assert!(packages.ensure(&packages.selected()).is_err());
        packages.commit(&pending).unwrap();
        let again = EffPackages::new(folder.path().into(), Box::new(|_, _, _| bail!("offline")));
        assert_eq!((again.selected(), again.state().update_available), (pending.clone(), false));
        assert!(again.ensure(&pending).is_ok());
        again.check_updates().unwrap();
        assert_eq!((again.state().error.as_deref(), again.pending()), (Some("offline"), Some(pending)));
    }
}
