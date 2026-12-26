//! Newer builds of a component, published by its fork.
//!
//! A component built from an organization fork ships with the manager. The fork also publishes every build as a
//! release, and a newer one is taken from there: the package is held against the digests GitHub publishes and against
//! its own manifest, kept under the data folder, and from then on read in place of the shipped copy for as long as it
//! is the newer of the two.

use std::{
    fs,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;

use super::{
    github::{self, Archive, Hosts, ListedRelease},
    mi_forks::{self, Bundle, INVALID_BUNDLE, Manifest},
};
use crate::{characters::single_flight::SingleFlight, json_store, prelude::*, support::hash, system::files};

const MAX_MANIFEST: u64 = 64 << 10;
const MAX_PACKAGE: u64 = 96 << 20;
const MAX_ENTRY: u64 = 64 << 20;
const FRESH: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(20);

/// Error codes, `backend.componentUpdates.<code>`.
const INVALID_RELEASE: &str = "invalidRelease";
const UPDATE_CHECK_FAILED: &str = "updateCheckFailed";
const DOWNLOAD_FAILED: &str = "downloadFailed";
const CHECKSUM_FAILED: &str = "checksumFailed";
const INVALID_PACKAGE: &str = "invalidPackage";
const INSTALL_FAILED: &str = "installFailed";
pub const NOTHING_NEW: &str = "nothingNew";

fn failure(code: &'static str) -> Error {
    coded(code, t!(format!("backend.componentUpdates.{code}")))
}

fn failure_for(code: &'static str, status: &str) -> Error {
    coded(code, t!(format!("backend.componentUpdates.{code}"), status = status, name = status))
}

/// What the last check found, beside the version in use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageUpdates {
    pub checked_at: Option<String>,
    /// Why the last check failed.
    pub error: Option<String>,
    pub latest: Option<String>,
    /// The short source commit of `latest`.
    pub build: Option<String>,
    pub update_available: bool,
}

/// A package [`ComponentPackage::update`] put on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPackage {
    pub version: String,
    pub source_commit: String,
}

/// One component QAQR builds from an organization fork.
pub trait ComponentPackage: Send + Sync {
    /// The newer of the copy shipped with the manager and a downloaded release. Fails when neither can be used.
    fn active(&self) -> Result<Bundle>;
    /// Asks GitHub for a newer release. Without `force` an answer less than a minute old stands.
    /// A failure is kept for [`state`](Self::state).
    fn check(&self, force: bool);
    /// `current` is the version in use, which the caller has read from disk.
    fn state(&self, current: Option<&str>) -> PackageUpdates;
    /// Downloads the release found by the last check. Fails when it is not newer than `current`.
    fn update(&self, current: Option<&str>) -> Result<InstalledPackage>;
}

/// Compares the numbers in two versions, `1.2.2-nhd.30.13` after `1.2.2-nhd.30.9`.
pub fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let numbers = |text: &str| -> Vec<u64> {
        let digits = text.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty());
        digits.map(|part| part.parse().unwrap_or(u64::MAX)).collect()
    };
    let (mut left, mut right) = (numbers(left), numbers(right));
    let length = left.len().max(right.len());
    left.resize(length, 0);
    right.resize(length, 0);
    left.cmp(&right)
}

/// `<upstream version>.<own number>`, with whatever suffix the upstream numbers carry: `1.3.3.15`, `1.2.2-nhd.30.13`.
fn is_version(text: &str) -> bool {
    let mut parts = text.split(['.', '-']);
    let is_word = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric());
    parts.next().is_some_and(|first| !first.is_empty() && first.bytes().all(|byte| byte.is_ascii_digit())) && parts.all(is_word)
}

/// A path below the package that is safe to write: plain names, and never the manifest.
fn is_safe(relative: &str) -> bool {
    let is_plain = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphanumeric())
            && !part.ends_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || "_.()-".contains(c))
    };
    !relative.eq_ignore_ascii_case("component.json") && relative.split('/').all(is_plain)
}

/// The manifest of a released package: where it comes from, its number, and the digest of every file.
fn read_manifest(bytes: &[u8], repository: &str) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| failure(INVALID_RELEASE))?;
    let version = manifest.version.as_deref().unwrap_or_default();
    let known = mi_forks::matches_source(&manifest.source, &mi_forks::source_of(repository))
        && mi_forks::is_hex(&manifest.source_commit, 40)
        && is_version(version)
        && version.len() <= 48;
    let complete = (1..=256).contains(&manifest.files.len())
        && manifest.files.iter().all(|(relative, digest)| is_safe(relative) && mi_forks::is_hex(digest, 64));
    if known && complete { Ok(manifest) } else { Err(failure(INVALID_RELEASE)) }
}

/// A published build: its manifest and the archive, each with the digest GitHub publishes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    tag: String,
    version: String,
    manifest_sha256: String,
    archive_sha256: String,
}

/// The release with the commit its manifest names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Available {
    #[serde(flatten)]
    release: Release,
    source_commit: String,
}

impl Available {
    fn is_valid(&self, name: &str) -> bool {
        let Release { tag, version, manifest_sha256, archive_sha256 } = &self.release;
        is_version(version)
            && *tag == format!("{name}-{version}")
            && [manifest_sha256, archive_sha256].iter().all(|digest| mi_forks::is_hex(digest, 64))
            && mi_forks::is_hex(&self.source_commit, 40)
    }
}

/// The build a release carries, or nothing when it is not a package of this component.
fn release_info(release: &ListedRelease, name: &str) -> Option<Release> {
    let version = release.tag_name.strip_prefix(name)?.strip_prefix('-')?;
    if release.draft || !is_version(version) {
        return None;
    }
    let digest_of = |asset: &str, limit: u64| {
        let asset = release.assets.iter().rfind(|listed| listed.name == asset).filter(|listed| listed.size <= limit)?;
        let digest = asset.digest.as_deref()?.to_ascii_lowercase();
        Some(digest.strip_prefix("sha256:")?.to_owned()).filter(|digest| mi_forks::is_hex(digest, 64))
    };
    Some(Release {
        tag: release.tag_name.clone(),
        version: version.into(),
        manifest_sha256: digest_of("component.json", MAX_MANIFEST)?,
        archive_sha256: digest_of(&format!("{name}.zip"), MAX_PACKAGE)?,
    })
}

/// What a component is: where it is released and what makes a folder one of its packages.
pub struct PackageKind {
    /// The folder it ships in, the first part of its release tags and the name of its archive.
    pub name: &'static str,
    /// In the list of jobs.
    pub label: &'static str,
    /// On `Mira-Tools`.
    pub repository: &'static str,
    pub files: &'static [&'static str],
    /// Whether the files are this component. The flag tells a download from the shipped copy.
    pub accepts: fn(&Bundle, bool) -> bool,
    pub version: fn(&Bundle) -> Option<String>,
}

impl PackageKind {
    fn load(&self, directory: &Path, downloaded: bool) -> Result<Bundle> {
        let bundle = mi_forks::load_bundle_at(directory, self.repository)?;
        let complete = self.files.iter().all(|file| bundle.files.contains_key(*file));
        if complete && (self.accepts)(&bundle, downloaded) {
            Ok(bundle)
        } else {
            Err(coded(INVALID_BUNDLE, t!("settings.mi.fork.invalidBundle")))
        }
    }

    /// A shipped copy from before packages were numbered ranks below every release.
    fn number(&self, bundle: &Bundle) -> String {
        (self.version)(bundle).unwrap_or_else(|| "0".into())
    }
}

/// `catalog.json` beside the downloaded packages. The error is only about this run.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    available: Option<Available>,
    error: Option<String>,
    checked_at: Option<String>,
}

/// The releases of one component.
pub struct ComponentUpdates {
    kind: &'static PackageKind,
    shipped: PathBuf,
    store: PathBuf,
    hosts: Hosts,
    catalog: Mutex<Option<Catalog>>,
    checking: SingleFlight<()>,
    installing: SingleFlight<Result<InstalledPackage, (Option<&'static str>, String)>>,
}

impl ComponentUpdates {
    /// `shipped` is the copy that came with the manager, `store` the folder for downloads.
    pub fn new(kind: &'static PackageKind, shipped: PathBuf, store: PathBuf, hosts: Hosts) -> Self {
        Self {
            kind,
            shipped,
            store,
            hosts,
            catalog: Mutex::default(),
            checking: SingleFlight::new(),
            installing: SingleFlight::new(),
        }
    }

    pub fn kind(&self) -> &'static PackageKind {
        self.kind
    }

    fn catalog_file(&self) -> PathBuf {
        self.store.join("catalog.json")
    }

    fn read_catalog(&self) -> Catalog {
        let value: Value = match json_store::read(&self.catalog_file()) {
            Ok(value) => value,
            Err(error) => {
                let missing = error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound);
                let error = (!missing).then(|| t!("backend.componentUpdates.storageReadFailed"));
                return Catalog { error, ..Default::default() };
            }
        };
        let available = Available::deserialize(&value["available"]).ok();
        Catalog {
            available: available.filter(|available| available.is_valid(self.kind.name)),
            error: None,
            checked_at: value["checkedAt"].as_str().map(str::to_owned),
        }
    }

    fn saved(&self) -> Catalog {
        let mut catalog = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        catalog.get_or_insert_with(|| self.read_catalog()).clone()
    }

    fn persist(&self, next: Catalog) {
        // What was found still holds for this run when it cannot be written.
        if let Err(error) = json_store::write(&self.catalog_file(), &next) {
            warn!("[{}] {error:#}", self.kind.name);
        }
        *self.catalog.lock().unwrap_or_else(PoisonError::into_inner) = Some(next);
    }

    /// The downloaded packages. One that no longer checks out is as good as absent; the shipped copy stands in.
    fn downloaded(&self) -> Vec<(Bundle, String)> {
        let entries = fs::read_dir(&self.store).into_iter().flatten().flatten();
        let commits = entries.filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| mi_forks::is_hex(name, 40));
        let bundles = commits.filter_map(|commit| {
            let bundle = self.kind.load(&self.store.join(&commit), true).ok()?;
            (bundle.manifest.source_commit == commit).then_some(bundle)
        });
        bundles.map(|bundle| (self.kind.number(&bundle), bundle)).map(|(version, bundle)| (bundle, version)).collect()
    }

    /// The package in use, and whether it is a download. A manager update that ships the same or a later build takes
    /// over again by itself.
    pub fn choose(&self) -> Result<(Bundle, bool)> {
        let shipped = if self.shipped.join("component.json").exists() {
            self.kind.load(&self.shipped, false)
        } else {
            Err(mi_forks::missing_bundle())
        };
        let mut best = shipped.map(|bundle| (self.kind.number(&bundle), bundle, false));
        for (bundle, version) in self.downloaded() {
            if best.as_ref().map_or(true, |(best, ..)| compare_versions(&version, best).is_gt()) {
                best = Ok((version, bundle, true));
            }
        }
        best.map(|(_, bundle, downloaded)| (bundle, downloaded))
    }

    fn asset_url(&self, tag: &str, asset: &str) -> String {
        format!("{}/Mira-Tools/{}/releases/download/{tag}/{asset}", self.hosts.site, self.kind.repository)
    }

    fn from_api(&self) -> Result<Release> {
        // `releases/latest` would do, but the list also survives a release of the upstream's kind in the fork.
        let releases = github::releases(&self.hosts, &format!("Mira-Tools/{}", self.kind.repository), PATIENCE)?;
        releases.iter().find_map(|release| release_info(release, self.kind.name)).ok_or_else(|| failure(INVALID_RELEASE))
    }

    /// The REST API allows 60 anonymous requests an hour for each address. The page of the releases lists the same
    /// digests without that limit.
    fn from_page(&self) -> Result<Release> {
        static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").expect("a valid expression"));
        static DIGEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)sha256:[a-f0-9]{64}").expect("a valid expression"));
        let text = |url: String| -> Result<String> {
            let body = github::request(&url, Some("text/html"), 8 << 20, PATIENCE, |_, _| {});
            let body = body.map_err(|error| failure_for(UPDATE_CHECK_FAILED, &github::reason(&error)))?;
            Ok(String::from_utf8_lossy(&body).into_owned())
        };
        let PackageKind { name, repository, .. } = self.kind;
        let page = format!("{}/Mira-Tools/{repository}/releases", self.hosts.site);
        let named = format!(r#"/releases/expanded_assets/({}-\d[0-9A-Za-z.-]*)["']"#, regex::escape(name));
        let listing = text(page.clone())?;
        let tag = Regex::new(&named)?.captures(&listing).ok_or_else(|| failure(INVALID_RELEASE))?[1].to_owned();
        let mut release = ListedRelease { tag_name: tag.clone(), ..Default::default() };
        for row in ROW.captures_iter(&text(format!("{page}/expanded_assets/{tag}"))?) {
            let assets = ["component.json".to_owned(), format!("{name}.zip")];
            let link = |asset: &String| row[1].contains(&format!("/Mira-Tools/{repository}/releases/download/{tag}/{asset}"));
            if let (Some(name), Some(digest)) = (assets.into_iter().find(link), DIGEST.find(&row[1])) {
                release.assets.push(github::ListedAsset { name, size: 0, digest: Some(digest.as_str().to_owned()) });
            }
        }
        release_info(&release, name).ok_or_else(|| failure(INVALID_RELEASE))
    }

    fn manifest_of(&self, release: &Release) -> Result<(Vec<u8>, Manifest)> {
        let url = self.asset_url(&release.tag, "component.json");
        let bytes = github::request(&url, None, MAX_MANIFEST, PATIENCE, |_, _| {})
            .map_err(|error| failure_for(DOWNLOAD_FAILED, &github::reason(&error)))?;
        if hash::sha256(&bytes) != release.manifest_sha256 {
            return Err(failure_for(CHECKSUM_FAILED, "component.json"));
        }
        let manifest = read_manifest(&bytes, self.kind.repository)?;
        if manifest.version.as_ref() == Some(&release.version) { Ok((bytes, manifest)) } else { Err(failure(INVALID_RELEASE)) }
    }

    fn look(&self, known: Option<&Available>) -> Result<Available> {
        let found = self.from_api().or_else(|_| self.from_page())?;
        if let Some(known) = known.filter(|known| known.release == found) {
            return Ok(known.clone());
        }
        let source_commit = self.manifest_of(&found)?.1.source_commit;
        Ok(Available { release: found, source_commit })
    }

    /// The package is complete and verified under a temporary name before it takes its place. Any failure leaves
    /// things as they were.
    fn install(&self, wanted: &Available, job: &JobHandle) -> Result<InstalledPackage> {
        let PackageKind { name, .. } = self.kind;
        let download = || JobProgress::phase("downloads.jobs.phases.download");
        job.progress(download());
        let (manifest_bytes, manifest) = self.manifest_of(&wanted.release)?;
        if manifest.source_commit != wanted.source_commit {
            return Err(failure(INVALID_RELEASE));
        }
        let file = format!("{name}.zip");
        let archive = github::request(&self.asset_url(&wanted.release.tag, &file), None, MAX_PACKAGE, PATIENCE * 2, |done, total| {
            job.progress(download().of(done, total.unwrap_or(0)).bytes());
        });
        let archive = archive.map_err(|error| failure_for(DOWNLOAD_FAILED, &github::reason(&error)))?;
        job.progress(JobProgress::phase("downloads.jobs.phases.install"));
        if hash::sha256(&archive) != wanted.release.archive_sha256 {
            return Err(failure_for(CHECKSUM_FAILED, &file));
        }
        let incoming = self.store.join(format!(".incoming-{}", uuid::Uuid::new_v4()));
        let result = self.unpack(&archive, &manifest_bytes, &manifest, &incoming).and_then(|()| {
            let place = self.store.join(&manifest.source_commit);
            files::remove_path(&place)?;
            // A scanner can hold a file it has just seen written for a moment.
            files::retry(&[150; 4], || fs::rename(&incoming, &place))?;
            Ok(())
        });
        let _ = files::remove_path(&incoming);
        result.map_err(|error| if error_code(&error).is_some() { error } else {
            warn!("[{name}] {error:#}");
            failure(INSTALL_FAILED)
        })?;
        // One download is kept: the shipped copy is what stands behind it.
        self.remove_folders(|folder| mi_forks::is_hex(folder, 40) && folder != manifest.source_commit);
        Ok(InstalledPackage { version: wanted.release.version.clone(), source_commit: manifest.source_commit })
    }

    fn unpack(&self, archive: &[u8], manifest_bytes: &[u8], manifest: &Manifest, incoming: &Path) -> Result<()> {
        fs::create_dir_all(&self.store)?;
        self.remove_folders(|folder| folder.starts_with(".incoming-"));
        let invalid = |_| failure(INVALID_PACKAGE);
        let mut archive = Archive::open(archive).map_err(invalid)?;
        let entries = archive.files().map_err(invalid)?;
        let mut read = |relative: &str, limit| {
            let index = entries.get(relative).ok_or_else(|| failure(INVALID_PACKAGE))?;
            archive.read(*index, limit).map_err(invalid)
        };
        if read("component.json", MAX_MANIFEST)? != manifest_bytes {
            return Err(failure(INVALID_PACKAGE));
        }
        for (relative, digest) in &manifest.files {
            let bytes = read(relative, MAX_ENTRY)?;
            if hash::sha256(&bytes) != *digest {
                return Err(failure_for(CHECKSUM_FAILED, relative));
            }
            let file = incoming.join(relative);
            fs::create_dir_all(file.parent().unwrap_or(incoming))?;
            fs::write(file, bytes)?;
        }
        fs::write(incoming.join("component.json"), manifest_bytes)?;
        // Read back the way it will be read from now on, so a package that would later be refused never lands.
        let bundle = self.kind.load(incoming, true).map_err(|error| {
            warn!("[{}] downloaded component failed validation: {error:#}", self.kind.name);
            coded(INVALID_PACKAGE, t!("desktop.packages.unrecognizedComponent", name = self.kind.label))
        })?;
        let actual = self.kind.number(&bundle);
        let expected = manifest.version.as_deref().ok_or_else(|| failure(INVALID_PACKAGE))?;
        if actual != expected {
            return Err(coded(INVALID_PACKAGE, t!("desktop.packages.versionMismatch", actual = actual, expected = expected)));
        }
        Ok(())
    }

    fn remove_folders(&self, unwanted: impl Fn(&str) -> bool) {
        for entry in fs::read_dir(&self.store).into_iter().flatten().flatten() {
            if unwanted(&entry.file_name().to_string_lossy())
                && let Err(error) = files::remove_path(&entry.path())
            {
                warn!("[{}] {}: {error}", self.kind.name, entry.path().display());
            }
        }
    }
}

impl ComponentPackage for ComponentUpdates {
    fn active(&self) -> Result<Bundle> {
        Ok(self.choose()?.0)
    }

    fn check(&self, force: bool) {
        self.checking.run("", || {
            let saved = self.saved();
            let last = saved.checked_at.as_deref().and_then(|time| DateTime::parse_from_rfc3339(time).ok());
            let age = last.and_then(|last| (Utc::now() - last.to_utc()).to_std().ok());
            if !force && saved.error.is_none() && age.is_some_and(|age| age < FRESH) {
                return;
            }
            let checked_at = Some(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
            let next = match self.look(saved.available.as_ref()) {
                Ok(available) => Catalog { available: Some(available), error: None, checked_at },
                Err(error) => {
                    warn!("[{}] {error:#}", self.kind.name);
                    let message = match error_code(&error) {
                        Some(_) => error.to_string(),
                        None => failure_for(UPDATE_CHECK_FAILED, "network").to_string(),
                    };
                    Catalog { available: saved.available, error: Some(message), checked_at }
                }
            };
            self.persist(next);
        });
    }

    fn state(&self, current: Option<&str>) -> PackageUpdates {
        let Catalog { available, error, checked_at } = self.saved();
        let is_newer = |available: &Available| {
            current.is_none_or(|current| compare_versions(&available.release.version, current).is_gt())
        };
        PackageUpdates {
            checked_at,
            error,
            update_available: available.as_ref().is_some_and(is_newer),
            build: available.as_ref().map(|available| available.source_commit[..12].to_owned()),
            latest: available.map(|available| available.release.version),
        }
    }

    /// Listed among the jobs while it runs. It cannot be stopped half-way: only a verified package lands.
    fn update(&self, current: Option<&str>) -> Result<InstalledPackage> {
        let wanted = self.saved().available.filter(|_| self.state(current).update_available);
        let wanted = wanted.ok_or_else(|| failure(NOTHING_NEW))?;
        let result = self.installing.run(&wanted.release.tag, || {
            let spec = JobSpec::new("component-update", "downloads.jobs.kinds.componentUpdate");
            let spec = spec.value("name", self.kind.label).value("version", &wanted.release.version);
            jobs::track(spec, |job| self.install(&wanted, job)).map_err(|error| (error_code(&error), format!("{error:#}")))
        });
        result.map_err(|(code, message)| match code {
            Some(code) => coded(code, message),
            None => Error::msg(message),
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
