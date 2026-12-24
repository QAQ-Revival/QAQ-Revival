//! The released versions of ReShade and `wwmi-dx12`: which there are, and the files they install.
//!
//! `versions.json` in the package folder keeps what the last check found and what was installed,
//! next to the downloads themselves.

use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read as _},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use chrono::{SecondsFormat, Utc};
use regex::Regex;
use zip::ZipArchive;

use super::{
    components::{Dx12Component, Dx12Source, Dx12Update, Dx12Updates, Origin},
    reshade,
};
use crate::{
    games::genshin::diagnostics::is_x64_program,
    install::{component_updates::compare_versions, mi_forks::Bundle},
    json_store, net,
    prelude::*,
    support::hash::sha256,
};

macro_rules! text {
    ($name:literal $(, $key:ident = $value:expr)*) => {
        t!(concat!("backend.wuwaDx12Components.", $name) $(, $key = $value)*)
    };
}

pub const ADDON: &str = "wwmi_dx12.addon64";
/// ReShade under the name the game loads it by.
pub const RESHADE: &str = "dxgi.dll";
/// Largest download, and largest file inside one.
const LIMIT: u64 = 128 << 20;

/// A download of a component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageInfo {
    pub version: String,
    pub file: String,
    pub url: String,
    pub sha256: Option<String>,
}

/// The version this manager was made with, used until a newer one was installed.
pub fn default_package(component: Dx12Component) -> PackageInfo {
    let (version, file, url, sha256) = match component {
        Dx12Component::Reshade => (
            "6.8.0",
            "ReShade_Setup_6.8.0_Addon.exe",
            "https://reshade.me/downloads/ReShade_Setup_6.8.0_Addon.exe",
            "afe4c8f13048306307983b8b3d41d5bf00a86820440b0e57dea10950e1176445",
        ),
        Dx12Component::Addon => (
            "2026.10.3",
            "wwmi-dx12-2026.10.3.zip",
            "https://github.com/lekarsenten/wwmi-dx12/releases/download/v2026.10.3/wwmi-dx12-2026.10.3.zip",
            "636e0111095b8fa27e509eb557de4333c124605dac18e53ca846f93d80cd4df7",
        ),
    };
    PackageInfo { version: version.into(), file: file.into(), url: url.into(), sha256: Some(sha256.into()) }
}

/// Where the downloads are kept.
pub fn packages_dir() -> PathBuf {
    paths::profile_dir().join("wuwa-dx12").join("packages")
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a version has that many numbers and nothing else.
pub(super) fn is_version(text: &str, parts: std::ops::RangeInclusive<usize>) -> bool {
    parts.contains(&text.split('.').count())
        && text.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(super) fn newer(left: &str, right: &str) -> bool {
    compare_versions(left, right).is_gt()
}

impl PackageInfo {
    /// Lets only the official download of exactly that version through.
    fn checked(self, component: Dx12Component) -> Result<Self> {
        ensure!(is_version(&self.version, 3..=4), text!("invalidVersionInfo"));
        let version = &self.version;
        let (file, url, message) = match component {
            Dx12Component::Reshade => {
                let file = format!("ReShade_Setup_{version}_Addon.exe");
                let url = format!("https://reshade.me/downloads/{file}");
                (file, url, text!("unofficialReShadePackage"))
            }
            Dx12Component::Addon => {
                let file = format!("wwmi-dx12-{version}.zip");
                let url = format!("https://github.com/lekarsenten/wwmi-dx12/releases/download/v{version}/{file}");
                (file, url, text!("invalidWwmiRelease"))
            }
        };
        ensure!(self.file == file && self.url == url, message);
        ensure!(component == Dx12Component::Reshade || self.sha256.is_some(), message);
        ensure!(self.sha256.as_deref().is_none_or(is_digest), text!("invalidChecksum"));
        Ok(self)
    }
}

/// The newest full add-on version ReShade's page links to.
fn newest_reshade(page: &str) -> Result<PackageInfo> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/downloads/ReShade_Setup_(\d+\.\d+\.\d+)_Addon\.exe").unwrap());
    let versions = LINK.captures_iter(page).map(|found| found[1].to_owned());
    let version = versions.max_by(|left, right| compare_versions(left, right)).with_context(|| text!("reShadePackageUnavailable"))?;
    let file = format!("ReShade_Setup_{version}_Addon.exe");
    PackageInfo { url: format!("https://reshade.me/downloads/{file}"), version, file, sha256: None }.checked(Dx12Component::Reshade)
}

/// The newest entry of GitHub's release list. A pre-release counts, a draft does not.
fn newest_addon(releases: &Value) -> Result<PackageInfo> {
    let version = |release: &Value| {
        let tag = release["tag_name"].as_str()?.strip_prefix('v')?;
        (release["draft"] != true && is_version(tag, 3..=4)).then(|| tag.to_owned())
    };
    let found = releases.as_array().into_iter().flatten().find_map(|release| Some((release, version(release)?)));
    let (release, version) = found.with_context(|| text!("invalidWwmiReleaseInfo"))?;
    let file = format!("wwmi-dx12-{version}.zip");
    let asset = release["assets"].as_array().into_iter().flatten().find(|asset| asset["name"] == file.as_str());
    let field = |name: &str| asset.and_then(|asset| asset[name].as_str()).unwrap_or_default().to_owned();
    let sha256 = field("digest").strip_prefix("sha256:").map(str::to_owned);
    PackageInfo { version, url: field("browser_download_url"), file, sha256 }.checked(Dx12Component::Addon)
}

/// Fetches an address: what to accept, the most bytes and the longest wait for the answer to begin.
pub type Fetch = dyn Fn(&str, &str, u64, Duration) -> Result<Vec<u8>> + Send + Sync;

pub fn fetch(url: &str, accept: &str, limit: u64, timeout: Duration) -> Result<Vec<u8>> {
    net::get(url).header("Accept", accept).timeout(timeout).bytes(limit)
}

/// The files of a version by their path below `Client/Binaries/Win64`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    pub version: String,
    /// Nothing for a build of the fork, which is not downloaded from here.
    pub info: Option<PackageInfo>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// The add-on built from the organization fork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    pub version: String,
    pub build: String,
    pub addon_sha256: String,
    files: Vec<(String, PathBuf)>,
}

impl Fork {
    pub fn of(bundle: &Bundle) -> Option<Self> {
        let own = |name: &str| name == ADDON || name.starts_with("wwmi_dx12/");
        let version = bundle.manifest.version.clone().filter(|version| is_version(version, 3..=5))?;
        bundle.files.get(ADDON)?;
        Some(Self {
            version,
            build: bundle.manifest.build(),
            addon_sha256: bundle.manifest.files.get(ADDON)?.clone(),
            files: bundle.files.iter().filter(|(name, _)| own(name)).map(|(name, file)| (name.clone(), file.clone())).collect(),
        })
    }

    pub fn package(&self) -> Result<Package> {
        let files = self.files.iter().map(|(name, file)| Ok((name.clone(), fs::read(file)?)));
        Ok(Package { version: self.version.clone(), info: None, files: files.collect::<Result<_>>()? })
    }
}

/// `versions.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Catalog {
    /// What was installed last, in place of [`default_package`].
    selected: BTreeMap<Dx12Component, PackageInfo>,
    available: BTreeMap<Dx12Component, PackageInfo>,
    /// Why the last check of a component failed. Not carried over to the next run.
    #[serde(skip_deserializing)]
    errors: BTreeMap<Dx12Component, String>,
    checked_at: Option<String>,
}

pub struct Packages {
    /// Packages shipped with the manager.
    bundled_dir: PathBuf,
    cache_dir: PathBuf,
    fetch: Box<Fetch>,
    /// Reads the fork's build. Nothing when there is none that can be used.
    fork: Box<dyn Fn() -> Option<Bundle> + Send + Sync>,
    catalog: Mutex<(Catalog, Option<String>)>,
}

impl Packages {
    pub fn new(
        bundled_dir: PathBuf,
        cache_dir: PathBuf,
        fetch: impl Fn(&str, &str, u64, Duration) -> Result<Vec<u8>> + Send + Sync + 'static,
        fork: impl Fn() -> Option<Bundle> + Send + Sync + 'static,
    ) -> Self {
        let file = cache_dir.join("versions.json");
        let read = || -> Result<Catalog> {
            let catalog: Catalog = json_store::read(&file)?;
            for list in [&catalog.selected, &catalog.available] {
                list.iter().try_for_each(|(component, info)| info.clone().checked(*component).map(drop))?;
            }
            Ok(catalog)
        };
        let catalog = if file.exists() {
            read().map(|catalog| (catalog, None)).unwrap_or_else(|error| {
                warn!("[DX12] {error:#}");
                (Catalog::default(), Some(text!("storageReadFailed")))
            })
        } else {
            Default::default()
        };
        Self { bundled_dir, cache_dir, fetch: Box::new(fetch), fork: Box::new(fork), catalog: Mutex::new(catalog) }
    }

    fn catalog(&self) -> MutexGuard<'_, (Catalog, Option<String>)> {
        self.catalog.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, change: impl FnOnce(&mut Catalog)) -> Result<()> {
        let mut catalog = self.catalog();
        let mut next = catalog.0.clone();
        change(&mut next);
        json_store::write(&self.cache_dir.join("versions.json"), &next)?;
        *catalog = (next, None);
        Ok(())
    }

    fn selected(&self, component: Dx12Component) -> PackageInfo {
        self.catalog().0.selected.get(&component).cloned().unwrap_or_else(|| default_package(component))
    }

    /// The newer of what was found and what would be installed anyway.
    fn candidate(&self, component: Dx12Component) -> PackageInfo {
        let selected = self.selected(component);
        let available = self.catalog().0.available.get(&component).cloned();
        available.filter(|info| newer(&info.version, &selected.version)).unwrap_or(selected)
    }

    /// Reads a version from the manager's own packages or an earlier download, or downloads it.
    fn load(&self, component: Dx12Component, info: PackageInfo) -> Result<Package> {
        let info = info.checked(component)?;
        let local = info.sha256.as_ref().and_then(|digest| {
            let files = [&self.bundled_dir, &self.cache_dir].map(|folder| folder.join(&info.file));
            files.iter().filter_map(|file| fs::read(file).ok()).find(|bytes| sha256(bytes) == *digest)
        });
        let bytes = match local {
            Some(bytes) => bytes,
            None => self.download(&info)?,
        };
        let files = match component {
            Dx12Component::Reshade => unpack_reshade(&bytes)?,
            Dx12Component::Addon => unpack_addon(&bytes)?,
        };

        let folder = self.cache_dir.join("verify").join(component.id()).join(&info.version);
        fs::create_dir_all(&folder)?;
        for (name, contents) in files.iter().filter(|(name, _)| name.ends_with(".dll") || name.ends_with(".addon64")) {
            let file = folder.join(name.rsplit('/').next().unwrap_or(name));
            fs::write(&file, contents)?;
            ensure!(is_x64_program(&file), text!("runtimeChecksumFailed"));
        }
        if component == Dx12Component::Reshade {
            let runtime = reshade::inspect(&folder.join(RESHADE))?;
            ensure!(runtime.ok && runtime.version.as_deref() == Some(&info.version), text!("reShadeRuntimeInvalid"));
        }
        let info = PackageInfo { sha256: Some(sha256(&bytes)), ..info };
        Ok(Package { version: info.version.clone(), info: Some(info), files })
    }

    fn download(&self, info: &PackageInfo) -> Result<Vec<u8>> {
        let bytes = (self.fetch)(&info.url, "*/*", LIMIT, Duration::from_secs(90)).map_err(|error| {
            if error_code(&error) == Some(net::errors::MISMATCH) {
                Error::msg(text!("downloadTooLarge"))
            } else if let Some(status) = net::errors::status_of(&error) {
                Error::msg(text!("downloadFailed", status = status))
            } else {
                error
            }
        })?;
        ensure!(info.sha256.as_ref().is_none_or(|digest| sha256(&bytes) == *digest), text!("downloadChecksumFailed"));
        fs::create_dir_all(&self.cache_dir)?;
        fs::write(self.cache_dir.join(&info.file), &bytes)?;
        Ok(bytes)
    }

    fn look_for(&self, component: Dx12Component) -> Result<PackageInfo> {
        const TIMEOUT: Duration = Duration::from_secs(20);
        let ask = |url: &str, accept: &str| {
            (self.fetch)(url, accept, 16 << 20, TIMEOUT).map_err(|error| match net::errors::status_of(&error) {
                Some(status) => Error::msg(text!("updateCheckFailed", status = status)),
                None => error,
            })
        };
        match component {
            Dx12Component::Reshade => newest_reshade(&String::from_utf8_lossy(&ask("https://reshade.me/", "text/html")?)),
            Dx12Component::Addon => {
                let url = "https://api.github.com/repos/lekarsenten/wwmi-dx12/releases?per_page=10";
                ask(url, "application/vnd.github+json")
                    .and_then(|bytes| newest_addon(&serde_json::from_slice(&bytes)?))
                    // The API answers only so many requests an hour from one address; the page has no such limit.
                    .or_else(|_| self.addon_from_page())
            }
        }
    }

    fn addon_from_page(&self) -> Result<PackageInfo> {
        static TAG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"https://github\.com/lekarsenten/wwmi-dx12/releases/expanded_assets/v(\d+(?:\.\d+){2,3})["']"#).unwrap()
        });
        static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").unwrap());
        static DIGEST: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)sha256:([a-f0-9]{64})").unwrap());
        const RELEASES: &str = "https://github.com/lekarsenten/wwmi-dx12/releases";
        let page = |url: &str| {
            let answer = (self.fetch)(url, "text/html", 16 << 20, Duration::from_secs(15));
            answer.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).map_err(|error| match net::errors::status_of(&error) {
                Some(status) => Error::msg(text!("releasePageFailed", status = status)),
                None => error,
            })
        };
        // Newest first, pre-releases included.
        let releases = page(RELEASES)?;
        let version = TAG.captures(&releases).map(|found| found[1].to_owned()).with_context(|| text!("releaseVersionMissing"))?;
        let file = format!("wwmi-dx12-{version}.zip");
        let relative = format!("/lekarsenten/wwmi-dx12/releases/download/v{version}/{file}");
        let assets = page(&format!("{RELEASES}/expanded_assets/v{version}"))?;
        let ours = |row: &&str| ['"', '\''].iter().any(|quote| row.contains(&format!("href={quote}{relative}{quote}")));
        let row = ROW.captures_iter(&assets).filter_map(|found| Some(found.get(1)?.as_str())).find(ours);
        let sha256 = row.and_then(|row| DIGEST.captures(row)).map(|found| found[1].to_lowercase());
        PackageInfo { url: format!("https://github.com{relative}"), version, file, sha256 }.checked(Dx12Component::Addon)
    }
}

/// What the DX12 service asks of the packages.
pub trait Versions: Send + Sync {
    /// The version the next installation of the official component takes.
    fn version(&self, component: Dx12Component) -> String;
    fn official(&self, component: Dx12Component) -> Result<Package>;
    fn fork(&self) -> Option<Fork>;
    fn state(&self, sources: &BTreeMap<Dx12Component, Dx12Source>) -> Dx12Updates;
    /// Looks for newer versions. What fails for a component is kept for [`state`](Self::state).
    fn check(&self) -> Result<()>;
    /// The files of a version newer than `current`, or than the selected one.
    fn prepare_update(&self, component: Dx12Component, current: Option<&str>) -> Result<Package>;
    /// Makes a version the one installed from now on.
    fn commit_update(&self, component: Dx12Component, package: &Package) -> Result<()>;
}

impl Versions for Packages {
    fn version(&self, component: Dx12Component) -> String {
        self.selected(component).version
    }

    fn official(&self, component: Dx12Component) -> Result<Package> {
        self.load(component, self.selected(component))
    }

    fn fork(&self) -> Option<Fork> {
        Fork::of(&(self.fork)()?)
    }

    fn state(&self, sources: &BTreeMap<Dx12Component, Dx12Source>) -> Dx12Updates {
        let components = Dx12Component::ALL.map(|component| {
            let selected = self.selected(component).version;
            let installed = sources.get(&component).filter(|source| source.origin == Origin::Managed);
            let current_version = installed.map_or_else(|| selected.clone(), |source| source.version.clone());
            let update = Dx12Update {
                update_available: newer(&self.candidate(component).version, &current_version),
                available_version: self.catalog().0.available.get(&component).map(|info| info.version.clone()),
                bundled_version: selected,
                current_version,
            };
            (component, update)
        });
        let catalog = self.catalog();
        Dx12Updates {
            checked_at: catalog.0.checked_at.clone(),
            errors: catalog.0.errors.clone(),
            storage_error: catalog.1.clone(),
            components: components.into(),
        }
    }

    fn check(&self) -> Result<()> {
        let found = task::parallel(Dx12Component::ALL.map(|component| move || (component, self.look_for(component))).into(), 2);
        self.save(|catalog| {
            catalog.errors.clear();
            catalog.checked_at = Some(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
            for (component, result) in found {
                match result {
                    Ok(info) => {
                        catalog.available.insert(component, info);
                    }
                    Err(error) => {
                        catalog.errors.insert(component, error.to_string());
                    }
                }
            }
        })
    }

    fn prepare_update(&self, component: Dx12Component, current: Option<&str>) -> Result<Package> {
        let info = self.candidate(component);
        let current = current.map_or_else(|| self.version(component), str::to_owned);
        ensure!(newer(&info.version, &current), text!("bundledVersionCurrent"));
        self.load(component, info)
    }

    fn commit_update(&self, component: Dx12Component, package: &Package) -> Result<()> {
        let Some(info) = package.info.clone() else { return Ok(()) };
        let info = info.checked(component)?;
        self.save(|catalog| {
            catalog.selected.insert(component, info);
        })
    }
}

/// The official setup holds a ZIP at a 512-byte boundary. It is read as data; the installer and
/// what it does to the registry and shaders never run.
fn unpack_reshade(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let is_entry = |start: &usize| {
        bytes[*start..].starts_with(b"PK\x03\x04") && bytes.get(start + 4..start + 30).is_some_and(|rest| rest.iter().any(|byte| *byte != 0))
    };
    let start = (0..bytes.len()).step_by(512).find(is_entry).with_context(|| text!("reShadeRuntimeMissing"))?;
    let mut archive = ZipArchive::new(Cursor::new(&bytes[start..]))?;
    let mut library = Vec::new();
    match archive.by_name("ReShade64.dll") {
        Ok(entry) if entry.size() <= LIMIT => entry.take(LIMIT).read_to_end(&mut library)?,
        _ => bail!(text!("reShadeX64Missing")),
    };
    let license = include_bytes!("../licenses/ReShade-LICENSE.txt").to_vec();
    Ok(vec![(RESHADE.into(), library), ("wwmi_dx12/licenses/ReShade-LICENSE.md".into(), license)])
}

fn unpack_addon(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let name = entry.name().replace('\\', "/");
        if entry.is_dir() || name != ADDON && !name.starts_with("wwmi_dx12/") {
            continue;
        }
        let safe = name.split('/').all(|part| !matches!(part, "" | "." | "..") && !part.contains([':', '\0']));
        ensure!(safe && files.len() < 256 && entry.size() <= LIMIT, text!("invalidArchiveStructure"));
        let mut contents = Vec::new();
        entry.take(LIMIT).read_to_end(&mut contents)?;
        files.push((name, contents));
    }
    for name in [
        ADDON,
        "wwmi_dx12/IbVbHash.cso",
        "wwmi_dx12/BufCopy.cso",
        "wwmi_dx12/dxc/dxcompiler.dll",
        "wwmi_dx12/dxc/dxil.dll",
        "wwmi_dx12/LICENSE",
    ] {
        ensure!(files.iter().any(|(file, _)| file == name), text!("archiveFileMissing", name = name));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::{io::Write as _, sync::Arc};

    use super::*;
    use crate::games::{genshin::diagnostics::tests::library, wuwa::dx12::tests::addon_files};

    fn archive(files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in files {
            writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_check_finds_new_versions_and_a_download_stays_selected() {
        let folder = tempfile::tempdir().unwrap();
        let bytes = archive(&addon_files("new"));
        let digest = sha256(&bytes);
        let url = "https://github.com/lekarsenten/wwmi-dx12/releases/download/v2026.11.1/wwmi-dx12-2026.11.1.zip";
        let offline = Arc::new(Mutex::new(false));
        let answer = {
            let (offline, digest) = (offline.clone(), digest.clone());
            move |address: &str, _: &str, _: u64, _: Duration| -> Result<Vec<u8>> {
                let offline = *offline.lock().unwrap();
                let release = |tag: &str, draft: bool| {
                    json!({ "tag_name": tag, "draft": draft, "prerelease": true, "assets": [{ "name": "wwmi-dx12-2026.11.1.zip",
                        "browser_download_url": url, "digest": format!("sha256:{digest}") }] })
                };
                Ok(match address {
                    "https://reshade.me/" if offline => bail!("offline"),
                    "https://reshade.me/" => b"/downloads/ReShade_Setup_6.8.9_Addon.exe /downloads/ReShade_Setup_6.10.0_Addon.exe".to_vec(),
                    "https://api.github.com/repos/lekarsenten/wwmi-dx12/releases?per_page=10" if offline => {
                        return Err(net::errors::status(net::StatusCode::FORBIDDEN));
                    }
                    "https://api.github.com/repos/lekarsenten/wwmi-dx12/releases?per_page=10" => {
                        json!([release("v2026.12.0", true), release("v2026.11.1", false), release("v2026.10.4", false)]).to_string().into()
                    }
                    "https://github.com/lekarsenten/wwmi-dx12/releases" => {
                        br#"src="https://github.com/lekarsenten/wwmi-dx12/releases/expanded_assets/v2026.11.1""#.to_vec()
                    }
                    "https://github.com/lekarsenten/wwmi-dx12/releases/expanded_assets/v2026.11.1" => {
                        format!("<li>other</li><li><a href=\"{}\">x</a>\nsha256:{digest}</li>", &url[18..]).into()
                    }
                    address if address == url => bytes.clone(),
                    address => bail!("unexpected request {address}"),
                })
            }
        };
        let open = |fetch| Packages::new(folder.path().join("bundled"), folder.path().join("packages"), fetch, || None);
        let packages = Packages::new(folder.path().join("bundled"), folder.path().join("packages"), answer, || None);
        packages.check().unwrap();
        let state = packages.state(&BTreeMap::new());
        assert_eq!(state.components[&Dx12Component::Reshade].available_version.as_deref(), Some("6.10.0"));
        assert!(state.components[&Dx12Component::Addon].update_available && state.errors.is_empty());
        assert!(packages.prepare_update(Dx12Component::Addon, Some("2026.11.1")).is_err());
        let package = packages.prepare_update(Dx12Component::Addon, None).unwrap();
        assert_eq!((package.version.as_str(), package.files.len()), ("2026.11.1", addon_files("").len()));
        packages.commit_update(Dx12Component::Addon, &package).unwrap();

        let next = open(|address: &str, _: &str, _: u64, _: Duration| bail!("unexpected request {address}"));
        assert_eq!(next.official(Dx12Component::Addon).unwrap(), package);
        assert!(!next.state(&BTreeMap::new()).components[&Dx12Component::Addon].update_available);
        *offline.lock().unwrap() = true;
        packages.check().unwrap();
        let state = packages.state(&BTreeMap::new());
        assert_eq!(state.errors, BTreeMap::from([(Dx12Component::Reshade, "offline".to_owned())]));
        assert_eq!(state.components[&Dx12Component::Addon].available_version.as_deref(), Some("2026.11.1"));

        fs::write(folder.path().join("packages/versions.json"), r#"{"selected":{"addon":{"version":"9.9.9","file":"x","url":"https://example.com"}}}"#).unwrap();
        let damaged = open(|address: &str, _: &str, _: u64, _: Duration| bail!("unexpected request {address}"));
        assert!(damaged.state(&BTreeMap::new()).storage_error.is_some());
        assert_eq!(damaged.version(Dx12Component::Addon), "2026.10.3");
    }

    #[test]
    fn only_official_downloads_are_taken() {
        let release = |url: &str, tag: &str| {
            newest_addon(&json!([{ "tag_name": tag, "assets": [{ "name": format!("wwmi-dx12-{}.zip", &tag[1..]),
                "browser_download_url": url, "digest": format!("sha256:{}", "a".repeat(64)) }] }]))
        };
        let own = "https://github.com/lekarsenten/wwmi-dx12/releases/download/v2026.11.0.5/wwmi-dx12-2026.11.0.5.zip";
        assert_eq!(release(own, "v2026.11.0.5").unwrap().version, "2026.11.0.5");
        assert!(release("https://example.com/wwmi-dx12-2026.11.0.5.zip", "v2026.11.0.5").is_err());
        assert!(release(own, "v2026.11.0.6").is_err());
        assert!(newer("2026.11.0.5", "2026.11.0") && !newer("2026.11", "2026.11.0"));
        for component in Dx12Component::ALL {
            default_package(component).checked(component).unwrap();
        }
        let mut files = addon_files("");
        files.push(("wwmi_dx12/../evil.dll".into(), library("")));
        assert!(unpack_addon(&archive(&files)).is_err());
        assert!(unpack_addon(&archive(&addon_files("")[1..])).is_err());
    }
}
