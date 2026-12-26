//! The official packages of the 3DMigoto importers: the runtime and each importer's Core.
//!
//! Upstream publishes them as releases on GitHub. The release notes carry a signature of the archive, made with a key
//! of the package's author; an archive without a valid one is never unpacked. What was downloaded is kept under the
//! data folder, so a package can be put back without a network.

use std::{
    collections::BTreeMap,
    fs,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use chrono::Utc;
use regex::Regex;

use super::{
    component_updates::compare_versions,
    github::{self, Archive, Hosts, ListedRelease},
    mi_forks::{Bundle, Manifest},
};
use crate::{
    characters::single_flight::SingleFlight, json_store, prelude::*, runtime::data_paths, support::hash, system::files,
};

const FRESH: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(20);
const MAX_ARCHIVE: u64 = 32 << 20;
const MAX_CONTENT: u64 = 128 << 20;
/// How many versions of a package stay on disk.
const KEPT: usize = 2;

/// Error codes, `backend.officialPackages.<code>`.
pub const MISSING: &str = "missing";
const REQUEST_FAILED: &str = "requestFailed";
const NO_RELEASE: &str = "noRelease";
const SIGNATURE_INVALID: &str = "signatureInvalid";
const INVALID_PACKAGE: &str = "invalidPackage";

fn failure(code: &'static str) -> Error {
    coded(code, t!(format!("backend.officialPackages.{code}")))
}

fn failure_for(code: &'static str, value: &str) -> Error {
    coded(code, t!(format!("backend.officialPackages.{code}"), status = value, name = value))
}

/// The author of three importers and the runtime signs with one key.
const SPECTRUM: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEYac352uRGKZh6LOwK0fVDW/TpyECEfnRtUp+bP2PJPP63SWOkJ3a/d9pAnPfYezRVJ1hWjZtpRTT8HEAN/b4mWpJvqO43SAEV/1Q6vz9Rk/VvRV3jZ6B/tmqVnIeHKEb";
const SILENT: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAET5SWORxEdlJ3RXWIFiuwMX6oyZedz+DgaxtsbpWyxNQJDgIDj4uKLLJlvhRNpnkFEuQntgJKzJs0SpASBEguPOTE7VSnmp+x5uyDmsQsWzsRSAZip++a02jqR/K2j18H";
const LEOTORREZ: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEb11GjbKQS6SmRe8TcIc5VMu5Ob3moo5v2YeD+s53xEe4bVPGcToUNLu3Jgqo0OwWZ4RsNy1nR0HId6pR09HedyEMifxebsyPT3T5PH82QozEXHQlTDySklWUfGItoOdf";

/// Where a package comes from.
#[derive(Clone, Copy, Debug)]
struct Origin {
    /// `XXMI` for the runtime, or the importer's name.
    name: &'static str,
    repository: &'static str,
    /// The archive is `<archive>-v<version>.zip`.
    archive: &'static str,
    /// The author's public key as Base64 of its DER form.
    key: &'static str,
    /// A file the package is nothing without.
    required: Option<&'static str>,
}

const fn origin(name: &'static str, repository: &'static str, archive: &'static str, key: &'static str) -> Origin {
    Origin { name, repository, archive, key, required: None }
}

const ORIGINS: [Origin; 6] = [
    Origin {
        required: Some("d3d11.dll"),
        ..origin("XXMI", "SpectrumQT/XXMI-Libs-Package", "XXMI-PACKAGE", SPECTRUM)
    },
    origin("EFMI", "SpectrumQT/EFMI-Package", "EFMI-PACKAGE", SPECTRUM),
    origin("WWMI", "SpectrumQT/WWMI-Package", "WWMI-PACKAGE", SPECTRUM),
    origin("SRMI", "SpectrumQT/SRMI-Package", "SRMI-TEST-PACKAGE", SPECTRUM),
    origin("GIMI", "SilentNightSound/GIMI-Package", "GIMI-PACKAGE", SILENT),
    origin("ZZMI", "leotorrez/ZZMI-Package", "ZZMI-PACKAGE", LEOTORREZ),
];

/// Two to four numbers with dots between them.
fn is_version(text: &str) -> bool {
    (2..=4).contains(&text.split('.').count())
        && text.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether the archive is signed with the key: ECDSA on P-384 over its SHA-256.
fn is_signed(key: &str, signature: &str, archive: &[u8]) -> bool {
    /// What a key on that curve begins with in DER, up to the point itself.
    const HEADER: [u8; 23] = [
        0x30, 0x76, 0x30, 0x10, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x05, 0x2b, 0x81, 0x04, 0x00,
        0x22, 0x03, 0x62, 0x00,
    ];
    let (Ok(key), Ok(signature)) = (BASE64_STANDARD.decode(key), BASE64_STANDARD.decode(signature)) else { return false };
    let Some(point) = key.strip_prefix(&HEADER) else { return false };
    let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P384_SHA256_ASN1, point);
    key.verify(archive, &signature).is_ok()
}

/// A release with the signature its notes give.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Release {
    version: String,
    signature: String,
}

const BASE64: &str = "(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{4}|[A-Za-z0-9+/]{3}=|[A-Za-z0-9+/]{2}==)";

/// The releases that have a signature and their own archive. Upstream's pre-releases count: they are taken as soon as
/// they are out.
fn from_api(releases: &[ListedRelease], archive: &str) -> Vec<Release> {
    static NOTES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"(?m)^## Signature[\r\n]+- ({BASE64})\r?$")).expect("a valid expression")
    });
    let release = |listed: &ListedRelease| {
        let version = listed.tag_name.strip_prefix(['v', 'V']).unwrap_or(&listed.tag_name);
        let signature = NOTES.captures(listed.body.as_deref()?)?[1].to_owned();
        let file = format!("{archive}-v{version}.zip");
        let complete = is_version(version) && listed.assets.iter().any(|asset| asset.name == file);
        complete.then(|| Release { version: version.into(), signature })
    };
    releases.iter().filter(|listed| !listed.draft).filter_map(release).collect()
}

/// The tag and the author's signature must come from the very same release.
fn from_page(text: &str) -> Vec<Release> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<section\b[^>]*\bid="release-v?([0-9.]+)"[^>]*>(.*?)</section>"#).unwrap()
    });
    ROW.captures_iter(text).filter_map(|row| signed_release(&row[1], &row[2])).collect()
}

fn signed_release(version: &str, notes: &str) -> Option<Release> {
    static NOTES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"<h2>Signature</h2>\s*<ul>\s*<li>({BASE64})</li>")).expect("a valid expression")
    });
    let signature = NOTES.captures(notes)?[1].to_owned();
    is_version(version).then(|| Release { version: version.into(), signature })
}

/// The feed of a repository's releases has the same notes and no hourly limit on anonymous requests.
fn from_feed(text: &str) -> Vec<Release> {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<entry>(.*?)</entry>").expect("a valid expression"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)/releases/tag/v?([\d.]+)""#).expect("a valid expression"));
    static CONTENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)<content[^>]*>(.*?)</content>").expect("a valid expression"));
    let release = |entry: &str| {
        let version = TAG.captures(entry)?[1].to_owned();
        // The notes are HTML inside XML, so characters are escaped twice.
        let content = unescape(&unescape(&CONTENT.captures(entry)?[1]));
        signed_release(&version, &content)
    };
    ENTRY.captures_iter(text).filter_map(|entry| release(&entry[1])).collect()
}

fn unescape(text: &str) -> String {
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"&(lt|gt|quot|amp|#(\d+));").expect("a valid expression"));
    let plain = |found: &regex::Captures| match &found[1] {
        "lt" => "<".to_owned(),
        "gt" => ">".to_owned(),
        "quot" => "\"".to_owned(),
        "amp" => "&".to_owned(),
        _ => found[2].parse().ok().and_then(char::from_u32).map(String::from).unwrap_or_default(),
    };
    ENTITY.replace_all(text, plain).into_owned()
}

/// The files of an archive by their path. Anything that would leave the folder it is unpacked into, or that Windows
/// would write under another name, spoils the package.
fn unpack(archive: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let invalid = |_| failure(INVALID_PACKAGE);
    let is_plain = |part: &str| {
        !matches!(part, "" | "." | "..")
            && !part.ends_with(['.', ' '])
            && !part.chars().any(|c| "<>:\"|?*".contains(c) || c < ' ')
    };
    let mut archive = Archive::open(archive).map_err(invalid)?;
    let entries = archive.files().map_err(invalid)?;
    if entries.is_empty() || !entries.keys().all(|name| name.split('/').all(is_plain)) {
        return Err(failure(INVALID_PACKAGE));
    }
    let mut left = MAX_CONTENT;
    let mut files = BTreeMap::new();
    for (name, index) in entries {
        let bytes = archive.read(index, left).map_err(invalid)?;
        left -= bytes.len() as u64;
        files.insert(name, bytes);
    }
    Ok(files)
}

/// `catalog.json` beside the versions. The error is only about this run.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    latest: Option<Release>,
    /// Milliseconds since 1970.
    checked_at: Option<i64>,
    #[serde(skip)]
    error: Option<String>,
}

/// `package.json` of a downloaded version, with the digests written when its signature was checked.
#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    source: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    signature: String,
    files: BTreeMap<String, String>,
}

/// What the last check found, beside the version in use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfficialState {
    pub latest: Option<String>,
    pub error: Option<String>,
    pub source: String,
    pub update_available: bool,
}

/// The releases of one official package.
pub struct OfficialPackage {
    origin: Origin,
    store: PathBuf,
    hosts: Hosts,
    catalog: Mutex<Option<Catalog>>,
    checking: SingleFlight<()>,
}

impl OfficialPackage {
    fn new(origin: Origin, stores: &Path, hosts: Hosts) -> Self {
        let store = stores.join(origin.name);
        Self { origin, store, hosts, catalog: Mutex::default(), checking: SingleFlight::new() }
    }

    /// `XXMI` for the runtime, or the importer's name.
    pub fn name(&self) -> &'static str {
        self.origin.name
    }

    /// The address of its repository.
    pub fn source(&self) -> String {
        format!("https://github.com/{}", self.origin.repository)
    }

    fn saved(&self) -> Catalog {
        let mut catalog = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        let read = || {
            // Never asked, or the file is damaged: the next check writes it again.
            let value: Value = json_store::read(&self.store.join("catalog.json")).unwrap_or_default();
            let latest = Release::deserialize(&value["latest"]).ok().filter(|latest| is_version(&latest.version));
            Catalog { latest, checked_at: value["checkedAt"].as_f64().map(|time| time as i64), error: None }
        };
        catalog.get_or_insert_with(read).clone()
    }

    fn releases(&self) -> Result<Vec<Release>> {
        let Origin { repository, archive, .. } = self.origin;
        let listed = github::releases(&self.hosts, repository, PATIENCE).map(|listed| from_api(&listed, archive));
        if let Ok(found) = listed
            && !found.is_empty()
        {
            return Ok(found);
        }
        let url = format!("{}/{repository}/releases", self.hosts.site);
        if let Ok(feed) = github::request(&format!("{url}.atom"), None, 8 << 20, PATIENCE, |_, _| {}) {
            let found = from_feed(&String::from_utf8_lossy(&feed));
            if !found.is_empty() {
                return Ok(found);
            }
        }
        let page = github::request(&url, Some("text/html"), 8 << 20, PATIENCE, |_, _| {})
            .map_err(|error| failure_for(REQUEST_FAILED, &github::reason(&error)))?;
        Ok(from_page(&String::from_utf8_lossy(&page)))
    }

    /// Asks for a newer release. Without `force` an answer less than a minute old stands. Without a network, what is
    /// on disk goes on being used and [`state`](Self::state) has the error.
    pub fn check(&self, force: bool) {
        self.checking.run("", || {
            let saved = self.saved();
            let now = Utc::now().timestamp_millis();
            let is_fresh = |checked: i64| (0..FRESH.as_millis() as i64).contains(&(now - checked));
            if !force && saved.error.is_none() && saved.checked_at.is_some_and(is_fresh) {
                return;
            }
            let latest = self.releases().and_then(|found| {
                let newest = found.into_iter().rev().max_by(|a, b| compare_versions(&a.version, &b.version));
                newest.ok_or_else(|| failure(NO_RELEASE))
            });
            let next = match latest {
                Ok(latest) => Catalog { latest: Some(latest), checked_at: Some(now), error: None },
                Err(error) => {
                    warn!("[{}] {error:#}", self.origin.name);
                    Catalog { latest: saved.latest, checked_at: Some(now), error: Some(error.to_string()) }
                }
            };
            // What was found still holds for this run when it cannot be written.
            if let Err(error) = json_store::write(&self.store.join("catalog.json"), &next) {
                warn!("[{}] {error:#}", self.origin.name);
            }
            *self.catalog.lock().unwrap_or_else(PoisonError::into_inner) = Some(next);
        });
    }

    /// A downloaded version whose files are still the ones that were signed.
    fn read(&self, version: &str) -> Result<Bundle> {
        let folder = self.store.join(version);
        let record: Record = json_store::read(&folder.join("package.json"))?;
        let root = folder.join("files");
        let mut files = BTreeMap::new();
        for (relative, digest) in &record.files {
            let file = paths::resolve(root.join(relative));
            let is_intact = file.starts_with(&root) && file != root && hash::sha256_file(&file).is_ok_and(|own| own == *digest);
            ensure!(is_intact, failure(INVALID_PACKAGE));
            files.insert(relative.clone(), file);
        }
        let manifest = Manifest { version: Some(version.into()), files: record.files, ..Default::default() };
        Ok(Bundle { manifest, files })
    }

    /// The versions on disk, newest first.
    fn versions(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.store).into_iter().flatten().flatten();
        let mut versions: Vec<_> =
            entries.filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| is_version(name)).collect();
        versions.sort_by(|a, b| compare_versions(b, a));
        versions
    }

    /// The newest package on disk that checks out. Fails with [`MISSING`] without one.
    pub fn active(&self) -> Result<Bundle> {
        // Of a damaged one an older version may still be there, and the next download replaces it.
        let found = self.versions().iter().find_map(|version| self.read(version).ok());
        found.ok_or_else(|| failure_for(MISSING, self.origin.name))
    }

    /// Downloads the latest release unless it is on disk already, and returns the package.
    pub fn download(&self, progress: impl FnMut(u64, Option<u64>)) -> Result<Bundle> {
        if self.saved().latest.is_none() || self.saved().error.is_some() {
            self.check(true);
        }
        let Catalog { latest, error, .. } = self.saved();
        let Some(latest) = latest else { bail!(error.unwrap_or_else(|| t!("backend.officialPackages.noRelease"))) };
        if let Ok(bundle) = self.read(&latest.version) {
            return Ok(bundle);
        }
        let Origin { name, repository, archive, key, required } = self.origin;
        let file = format!("{archive}-v{}.zip", latest.version);
        let url = format!("{}/{repository}/releases/download/v{}/{file}", self.hosts.site, latest.version);
        let bytes = github::request(&url, None, MAX_ARCHIVE, PATIENCE * 2, progress)
            .map_err(|error| failure_for(REQUEST_FAILED, &github::reason(&error)))?;
        if !is_signed(key, &latest.signature, &bytes) {
            return Err(failure_for(SIGNATURE_INVALID, &file));
        }
        let files = unpack(&bytes)?;
        if required.is_some_and(|required| !files.contains_key(required)) {
            return Err(failure(INVALID_PACKAGE));
        }
        let incoming = self.store.join(format!(".incoming-{}", uuid::Uuid::new_v4()));
        let result = self.keep(&latest, &files, &incoming);
        let _ = files::remove_path(&incoming);
        result.with_context(|| self.store.display().to_string())?;
        for old in self.versions().iter().skip(KEPT) {
            if let Err(error) = files::remove_path(&self.store.join(old)) {
                warn!("[{name}] {old}: {error}");
            }
        }
        self.read(&latest.version)
    }

    fn keep(&self, release: &Release, files: &BTreeMap<String, Vec<u8>>, incoming: &Path) -> Result<()> {
        for (relative, bytes) in files {
            let file = incoming.join("files").join(relative);
            fs::create_dir_all(file.parent().unwrap_or(incoming))?;
            fs::write(file, bytes)?;
        }
        let record = Record {
            source: format!("{}/releases/tag/v{}", self.source(), release.version),
            version: release.version.clone(),
            signature: release.signature.clone(),
            files: files.iter().map(|(relative, bytes)| (relative.clone(), hash::sha256(bytes))).collect(),
        };
        json_store::write(&incoming.join("package.json"), &record)?;
        let place = self.store.join(&release.version);
        files::remove_path(&place)?;
        files::retry(&[150; 4], || fs::rename(incoming, &place))?;
        Ok(())
    }

    /// `installed` is the version in use, which the caller has read from disk.
    pub fn state(&self, installed: Option<&str>) -> OfficialState {
        let Catalog { latest, error, .. } = self.saved();
        let latest = latest.map(|latest| latest.version);
        let update_available = latest.as_deref().zip(installed).is_some_and(|(new, own)| compare_versions(new, own).is_gt());
        OfficialState { latest, error, source: self.source(), update_available }
    }
}

/// The package of an importer by its name, or `XXMI` for the runtime. One object for the life of the program.
pub fn official_package(name: &str) -> Option<&'static OfficialPackage> {
    static MADE: LazyLock<Vec<OfficialPackage>> = LazyLock::new(|| {
        let stores = data_paths::loader_data_root("Components").join("Official");
        ORIGINS.into_iter().map(|origin| OfficialPackage::new(origin, &stores, Hosts::default())).collect()
    });
    MADE.iter().find(|package| package.origin.name == name)
}

#[cfg(test)]
pub(super) mod tests;
