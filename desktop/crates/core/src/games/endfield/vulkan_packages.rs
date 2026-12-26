//! The upstream's releases of EFMI's Vulkan runtime.
//!
//! `versions.json` in the profile remembers which one is in use and the newest one found. Files come from the
//! installation or the cache; only what neither has is downloaded. Every file is held against the digest GitHub
//! publishes for it.

use std::{
    collections::BTreeMap,
    fs, io,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use regex::Regex;

use crate::{json_store, net, prelude::*, support::hash};

const REPOSITORY: &str = "myparsleycat/XXMI-Libs-Package-Forked";
const RUNTIME: &str = "d3d11.dll";
const MAX_FILE: u64 = 64 << 20;
const MAX_LIBRARIES: usize = 16;
/// The loader and the compiler are not installed with the runtime. A release has them as assets from 2.0.0, and
/// may still not list them.
const NOT_OURS: [&str; 2] = ["3dmloader.dll", "d3dcompiler_47.dll"];
const DEFAULT_LIBRARIES: [&str; 2] = ["dxcompiler.dll", "dxil.dll"];
/// From 2.0.0 the upstream numbers its releases on their own. Before that a release carried the version of the
/// project it built on and its own count: 1.3.4-nhd.44.
const TAG: &str = r"v([0-9]+)\.([0-9]+)\.([0-9]+)(?:-nhd\.([0-9]+))?";
/// The release this version of the manager was checked against.
pub(crate) const PINNED: (&str, [(&str, &str); 4]) = (
    "1.2.2-nhd.27",
    [
        (RUNTIME, "6b2bb820de27c2fd1ed7aa091bc15169db1fb6bb86e6f735605cbd5e765fb098"),
        ("dxcompiler.dll", "78b5e21a91707b4a567ef281a519c52a45b709561202f54c5ad79c5a315847ed"),
        ("dxil.dll", "77e039c905030a641e53658a008b74e90635a5ea9b6b79eabd0f2003bdfca59a"),
        ("SPIRV-Tools-shared.dll", "7cc66528fc09c12cd188296050edf9f31c8734451f661ddd24dd8d4dd7041ef3"),
    ],
);

/// The release in use, beside the newest one the last check found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialUpdates {
    pub checked_at: Option<String>,
    pub error: Option<String>,
    pub version: String,
    pub available: Option<String>,
    pub update_available: bool,
}

/// A release: the libraries it brings, by their digests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFiles {
    pub version: String,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Catalog {
    selected: Option<ReleaseFiles>,
    available: Option<ReleaseFiles>,
    error: Option<String>,
    checked_at: Option<String>,
}

/// A release as GitHub's interface describes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: u64,
}

/// `runtime-dependencies.json` of a release.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Dependencies {
    schema: u32,
    files: Vec<Dependency>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Dependency {
    name: String,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.efmiVulkan.{key}")))
}

/// The four numbers of a tag, the last 0 for a release with its own number.
fn numbers(tag: &str) -> Option<[u64; 4]> {
    static WHOLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("^{TAG}$")).unwrap());
    let found = WHOLE.captures(tag)?;
    let number = |index: usize| found.get(index).map_or(Ok(0), |part| part.as_str().parse()).ok();
    Some([number(1)?, number(2)?, number(3)?, number(4)?])
}

impl ReleaseFiles {
    fn pinned() -> Self {
        let files = PINNED.1.iter().map(|(name, digest)| ((*name).to_owned(), (*digest).to_owned())).collect();
        Self { version: PINNED.0.to_owned(), files }
    }

    fn numbers(&self) -> Option<[u64; 4]> {
        numbers(&format!("v{}", self.version))
    }

    /// Names of files become paths, so nothing but plain library names is taken.
    fn validated(self) -> Result<Self> {
        let is_digest = |text: &String| text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        let is_library = |name: &String| {
            let plain = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
            plain && name.len() > 4 && name.ends_with(".dll") && !NOT_OURS.contains(&name.to_lowercase().as_str())
        };
        let valid = self.numbers().is_some()
            && self.files.contains_key(RUNTIME)
            && self.files.len() <= MAX_LIBRARIES + 1
            && self.files.iter().all(|(name, digest)| is_library(name) && is_digest(digest));
        if valid { Ok(self) } else { Err(failure("invalidRelease")) }
    }

    /// What is taken from a release, by the upstream's contract of its runtime dependencies.
    fn of(release: &Release, dependencies: &Dependencies) -> Result<Self> {
        let invalid = || failure("invalidRelease");
        let version = release.tag_name.strip_prefix('v').filter(|_| !release.draft && numbers(&release.tag_name).is_some());
        let version = version.ok_or_else(invalid)?.to_owned();
        let listed: Vec<&str> = if dependencies.schema == 1 && dependencies.files.len() <= MAX_LIBRARIES {
            dependencies.files.iter().map(|file| file.name.as_str()).collect()
        } else {
            DEFAULT_LIBRARIES.to_vec()
        };
        let digest = |name: &str| {
            let asset = release.assets.iter().find(|asset| asset.name == name && asset.size <= MAX_FILE)?;
            let digest = asset.digest.as_deref()?;
            Some((name.to_owned(), digest.strip_prefix("sha256:").unwrap_or(digest).to_owned()))
        };
        let files = [RUNTIME].into_iter().chain(listed).map(digest).collect::<Option<_>>().ok_or_else(invalid)?;
        Self { version, files }.validated()
    }
}

fn asset_url(version: &str, name: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/v{version}/{name}")
}

/// Reads a release from the page people see. The interface allows 60 requests an hour per address without an
/// account, which a shared address runs out of; the page is not counted and lists the same digests.
fn release_page(page: impl Fn(&str) -> Result<String>) -> Result<Release> {
    static LATEST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r#"/releases/expanded_assets/({TAG})["']"#)).unwrap());
    static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").unwrap());
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"/releases/download/[^/"']+/([A-Za-z0-9._-]+)["']"#).unwrap());
    static DIGEST: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)sha256:([a-f0-9]{64})").unwrap());
    // Newest first, pre-releases included: one is taken as soon as it is out.
    let releases = page(&format!("https://github.com/{REPOSITORY}/releases"))?;
    let tag = LATEST.captures(&releases).ok_or_else(|| failure("invalidRelease"))?[1].to_owned();
    let list = page(&format!("https://github.com/{REPOSITORY}/releases/expanded_assets/{tag}"))?;
    let assets = ROW.captures_iter(&list).filter_map(|row| {
        let name = NAME.captures(&row[1])?[1].to_owned();
        let digest = DIGEST.captures(&row[1])?[1].to_lowercase();
        let is_ours = row[1].contains(&format!("/{REPOSITORY}/releases/download/{tag}/{name}"));
        is_ours.then(|| Asset { name, digest: Some(format!("sha256:{digest}")), size: 0 })
    });
    Ok(Release { assets: assets.collect(), tag_name: tag, draft: false })
}

const PAGE_TIMEOUT: Duration = Duration::from_secs(20);

/// The newest release as GitHub lists it, pre-releases included.
fn newest_release() -> Result<Release> {
    // `/releases/latest` leaves pre-releases out.
    let listed = net::get(format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=10"))
        .header("Accept", "application/vnd.github+json")
        .timeout(PAGE_TIMEOUT)
        .json::<Vec<Release>>();
    let found = listed.ok().and_then(|releases| {
        releases.into_iter().find(|release| !release.draft && numbers(&release.tag_name).is_some())
    });
    // A partial API answer may name the tag while omitting attachments or their digests.
    match found.filter(|release| {
        release.assets.iter().any(|asset| asset.name == RUNTIME)
            && release.assets.iter().filter(|asset| asset.name.ends_with(".dll")).all(|asset| {
                asset.digest.as_deref().is_some_and(|digest| {
                    crate::install::mi_forks::is_hex(digest.strip_prefix("sha256:").unwrap_or(digest), 64)
                })
            })
    }) {
        Some(release) => Ok(release),
        None => release_page(|url| net::get(url).header("Accept", "text/html").timeout(PAGE_TIMEOUT).text()),
    }
    .map_err(explain)
}

fn explain(error: Error) -> Error {
    match net::errors::status_of(&error) {
        Some(status) => Error::msg(t!("backend.efmiVulkan.updateCheckFailed", status = status)),
        None => error,
    }
}

fn download(version: &str, name: &str) -> Result<Vec<u8>> {
    net::get(asset_url(version, name)).timeout(Duration::from_secs(120)).bytes(MAX_FILE).map_err(|error| {
        let status = net::errors::status_of(&error).map_or_else(|| error.to_string(), |status| status.to_string());
        Error::msg(t!("backend.efmiVulkan.downloadFailed", status = status))
    })
}

pub(super) type Files = BTreeMap<String, Vec<u8>>;

pub(super) struct Packages {
    /// The releases shipped with the manager, a folder per version.
    bundled: PathBuf,
    cache: PathBuf,
    catalog: Mutex<Catalog>,
}

impl Packages {
    pub fn open(bundled: PathBuf, cache: PathBuf) -> Self {
        let read = json_store::read::<Catalog>(&cache.join("versions.json"));
        let missing = |error: &Error| {
            error.downcast_ref::<io::Error>().is_some_and(|error| error.kind() == io::ErrorKind::NotFound)
        };
        let checked = |release: Option<ReleaseFiles>| release.map(ReleaseFiles::validated).transpose();
        let catalog = read.and_then(|catalog| {
            let (selected, available) = (checked(catalog.selected)?, checked(catalog.available)?);
            Ok(Catalog { selected, available, error: None, checked_at: catalog.checked_at })
        });
        let catalog = catalog.unwrap_or_else(|error| Catalog {
            error: (!missing(&error)).then(|| t!("backend.efmiVulkan.storageReadFailed")),
            ..Default::default()
        });
        Self { bundled, cache, catalog: Mutex::new(catalog) }
    }

    fn catalog(&self) -> Catalog {
        self.catalog.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn update(&self, change: impl FnOnce(&mut Catalog)) -> Result<()> {
        let mut catalog = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = catalog.clone();
        change(&mut next);
        json_store::write(&self.cache.join("versions.json"), &next)?;
        *catalog = next;
        Ok(())
    }

    pub fn selected(&self) -> ReleaseFiles {
        self.catalog().selected.unwrap_or_else(ReleaseFiles::pinned)
    }

    /// The newest release the last check found.
    pub fn pending(&self) -> Option<ReleaseFiles> {
        self.catalog().available
    }

    /// Reads the files of a release, and downloads what is not on the disk.
    pub fn ensure(&self, release: &ReleaseFiles) -> Result<Files> {
        let release = release.clone().validated()?;
        let folder = self.cache.join(&release.version);
        let mut files = Files::new();
        for (name, digest) in &release.files {
            let held = [self.bundled.join(&release.version), folder.clone()]
                .iter()
                .filter_map(|folder| fs::read(folder.join(name)).ok())
                .find(|bytes| hash::sha256(bytes) == *digest);
            let bytes = match held {
                Some(bytes) => bytes,
                None => {
                    let bytes = download(&release.version, name)?;
                    ensure!(hash::sha256(&bytes) == *digest, t!("backend.efmiVulkan.checksumFailed", name = name));
                    fs::create_dir_all(&folder)?;
                    fs::write(folder.join(name), &bytes)?;
                    bytes
                }
            };
            files.insert(name.clone(), bytes);
        }
        Ok(files)
    }

    /// Asks GitHub for the newest release. A failure is kept for [`state`](Self::state).
    pub fn check_updates(&self) -> Result<()> {
        self.check_with(newest_release, |version| {
            let url = asset_url(version, "runtime-dependencies.json");
            net::get(url).timeout(PAGE_TIMEOUT).json().ok()
        })
    }

    fn check_with(&self, newest: impl FnOnce() -> Result<Release>, dependencies: impl FnOnce(&str) -> Option<Dependencies>) -> Result<()> {
        let found = newest().and_then(|release| {
            let version = release.tag_name.strip_prefix('v').unwrap_or_default();
            ReleaseFiles::of(&release, &dependencies(version).unwrap_or_default())
        });
        self.update(|catalog| {
            catalog.checked_at = Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            match found {
                Ok(release) => (catalog.available, catalog.error) = (Some(release), None),
                Err(error) => catalog.error = Some(error.to_string()),
            }
        })
    }

    /// Makes a release the one in use.
    pub fn commit(&self, release: ReleaseFiles) -> Result<()> {
        let release = release.validated()?;
        self.update(|catalog| catalog.selected = Some(release))
    }

    pub fn state(&self) -> OfficialUpdates {
        let (catalog, selected) = (self.catalog(), self.selected());
        OfficialUpdates {
            update_available: catalog.available.as_ref().is_some_and(|found| found.numbers() > selected.numbers()),
            version: selected.version,
            available: catalog.available.map(|found| found.version),
            error: catalog.error,
            checked_at: catalog.checked_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, names: &[&str]) -> Release {
        let digest = Some(format!("sha256:{}", "1".repeat(64)));
        let assets = names.iter().map(|name| Asset { name: (*name).into(), digest: digest.clone(), size: 10 });
        Release { tag_name: tag.into(), draft: false, assets: assets.collect() }
    }

    fn listing(names: &[&str]) -> Dependencies {
        Dependencies { schema: 1, files: names.iter().map(|name| Dependency { name: (*name).into() }).collect() }
    }

    fn names(release: &ReleaseFiles) -> Vec<&str> {
        release.files.keys().map(String::as_str).collect()
    }

    const ASSETS: [&str; 8] = [
        RUNTIME, "dxcompiler.dll", "dxil.dll", "SPIRV-Tools-shared.dll", "unrelated.zip", "3dmloader.dll",
        "d3dcompiler_47.dll", "D3DCompiler_47.dll",
    ];

    #[test]
    fn a_release_is_read_by_its_dependency_contract() {
        let known = release("v1.2.2-nhd.28", &ASSETS);
        let spirv = listing(&["SPIRV-Tools-shared.dll"]);
        assert_eq!(names(&ReleaseFiles::of(&known, &spirv).unwrap()), ["SPIRV-Tools-shared.dll", RUNTIME]);
        // Without a list the older contract applies.
        let older = ReleaseFiles::of(&known, &Dependencies::default()).unwrap();
        assert_eq!(names(&older), [RUNTIME, "dxcompiler.dll", "dxil.dll"]);
        assert_eq!(ReleaseFiles::of(&release("v2.0.0", &ASSETS), &spirv).unwrap().version, "2.0.0");
        for tag in ["latest", "v2.0.0-rc.1", "2.0.0"] {
            assert!(ReleaseFiles::of(&release(tag, &ASSETS), &spirv).is_err(), "{tag}");
        }
        assert!(ReleaseFiles::of(&Release { draft: true, ..known.clone() }, &spirv).is_err());
        for name in ["missing.dll", r"..\evil.dll", "3dmloader.dll", "d3dcompiler_47.dll", "D3DCompiler_47.dll"] {
            assert!(ReleaseFiles::of(&known, &listing(&[name])).is_err(), "{name}");
        }
    }

    #[test]
    fn a_release_with_its_own_number_is_newer_than_every_older_kind() {
        let folder = tempfile::tempdir().unwrap();
        let open = || Packages::open(folder.path().join("bundled"), folder.path().join("cache"));
        let packages = open();
        let check = |tag: &str| {
            packages.check_with(|| Ok(release(tag, &ASSETS)), |_| None).unwrap();
            let state = packages.state();
            (state.available.unwrap(), state.update_available)
        };
        assert_eq!(check("v1.3.4-nhd.44"), ("1.3.4-nhd.44".into(), true));
        packages.commit(packages.pending().unwrap()).unwrap();
        assert!(!packages.state().update_available);
        assert_eq!(check("v2.0.0"), ("2.0.0".into(), true));
        packages.commit(packages.pending().unwrap()).unwrap();
        packages.check_with(|| Err(Error::msg("offline")), |_| None).unwrap();
        assert_eq!(packages.state().error.as_deref(), Some("offline"));
        // What was chosen is read back from the disk the next time the manager starts.
        assert_eq!((open().selected().version, open().state().update_available), ("2.0.0".into(), false));
        fs::write(folder.path().join("cache/versions.json"), "{").unwrap();
        assert_eq!((open().selected().version.as_str(), open().state().error.is_some()), (PINNED.0, true));
    }

    #[test]
    fn the_release_page_names_the_same_files_and_digests() {
        let tag = "v1.2.2-nhd.31";
        let row = |owner: &str, name: &str, digit: &str| {
            format!("<li class=\"Box-row\"><a href=\"/{owner}/releases/download/{tag}/{name}\">{name}</a>\n<span>sha256:{}</span></li>", digit.repeat(64))
        };
        let page = |url: &str| -> Result<String> {
            Ok(if url.ends_with("/releases") {
                [tag, "v1.2.2-nhd.30"].map(|tag| format!("<include-fragment src=\"https://github.com/{REPOSITORY}/releases/expanded_assets/{tag}\"></include-fragment>")).concat()
            } else {
                assert!(url.ends_with(&format!("expanded_assets/{tag}")));
                row(REPOSITORY, RUNTIME, "a") + &row(REPOSITORY, "dxcompiler.dll", "b") + &row(REPOSITORY, "dxil.dll", "c") + &row("someone/else", RUNTIME, "f")
            })
        };
        let found = ReleaseFiles::of(&release_page(page).unwrap(), &Dependencies::default()).unwrap();
        assert_eq!((found.version.as_str(), found.files[RUNTIME].as_str()), ("1.2.2-nhd.31", "a".repeat(64).as_str()));
        assert!(release_page(|_| Err(Error::msg("503"))).is_err());
    }

    #[test]
    fn files_on_the_disk_are_used_only_while_they_match() {
        let folder = tempfile::tempdir().unwrap();
        let packages = Packages::open(folder.path().join("bundled"), folder.path().join("cache"));
        let files = BTreeMap::from([(RUNTIME.to_owned(), hash::sha256("runtime"))]);
        let release = ReleaseFiles { version: "2.0.0".into(), files };
        for (place, contents) in [("bundled", "damaged"), ("cache", "runtime")] {
            let folder = folder.path().join(place).join("2.0.0");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(RUNTIME), contents).unwrap();
        }
        assert_eq!(packages.ensure(&release).unwrap()[RUNTIME], b"runtime");
    }
}
