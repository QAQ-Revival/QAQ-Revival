//! Shared downloads that are installed separately from QAQR. Only the expected asset of the
//! configured repository is eligible. The published digest is mandatory on both GitHub paths.

use std::{
    cmp::Ordering,
    fs,
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use regex::Regex;

use super::{
    github::{self, Hosts, ListedRelease},
    mi_forks::is_hex,
    xxmi::{COMPONENTS_CHANGED, ComponentSource, ComponentsChanged},
};
use crate::{
    characters::single_flight::SingleFlight,
    games::{
        definitions::{ENDFIELD, NEVERNESS, SILVER_PALACE, WUTHERING_WAVES},
        enhance::model_download,
        update_versions::{compare, version},
    },
    json_store,
    prelude::*,
    system::files::temporary_beside,
};

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub(crate) struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

pub(crate) struct Package {
    pub source: ComponentSource,
    pub id: &'static str,
    repository: &'static str,
    cache: Mutex<Option<(Instant, Release)>>,
}

pub(crate) static AURORA: Package =
    Package { source: ComponentSource::Aurora, id: "aurora", repository: "Daturaxoxo/Aurora", cache: Mutex::new(None) };

pub(crate) static DLSS5: Package =
    Package { source: ComponentSource::Dlss5, id: "dlss5", repository: "RankFTW/rhi-repo", cache: Mutex::new(None) };

fn invalid() -> Error {
    Error::msg(t!("desktop.packages.unavailable"))
}

pub(crate) fn newer(latest: &str, installed: &str) -> bool {
    compare(latest, installed) == Some(Ordering::Greater)
}

impl Package {
    fn version<'a>(&self, tag: &'a str) -> Option<&'a str> {
        let number = match self.source {
            ComponentSource::Aurora => tag.strip_prefix('v')?,
            ComponentSource::Dlss5 => tag.strip_prefix("dlssnr-")?.strip_suffix("-nvidia")?,
            _ => return None,
        };
        let number = version(number)?;
        (matches!(number.split('.').count(), 3 | 4) && number.split('.').all(|n| n.parse::<u16>().is_ok()))
            .then_some(number)
    }

    fn file(&self, number: &str) -> String {
        if self.source == ComponentSource::Aurora {
            "AuroraPortable.zip".into()
        } else {
            format!("nvngx_dlssnr_{number}-nvidia.zip")
        }
    }

    fn release(&self, tag: &str, digest: &str) -> Option<Release> {
        let version = self.version(tag)?;
        let sha256 = digest.strip_prefix("sha256:")?.to_ascii_lowercase();
        if !is_hex(&sha256, 64) {
            return None;
        }
        if self.source == ComponentSource::Dlss5
            && !newer(version, model_download::VERSION)
            && (version != model_download::VERSION || sha256 != model_download::ARCHIVE_SHA256)
        {
            return None;
        }
        let url = format!("https://github.com/{}/releases/download/{tag}/{}", self.repository, self.file(version));
        Some(Release { version: version.into(), sha256, url })
    }

    fn api(&self, hosts: &Hosts) -> Result<Release> {
        let url = format!("{}/repos/{}/releases", hosts.api, self.repository);
        let request = |suffix: &str| {
            github::request(
                &format!("{url}{suffix}"),
                Some("application/vnd.github+json"),
                8 << 20,
                Duration::from_secs(7),
                |_, _| {},
            )
        };
        let listed: ListedRelease = if self.source == ComponentSource::Aurora {
            serde_json::from_slice(&request("/latest")?)?
        } else {
            // The same repository publishes many unrelated tools.
            let releases: Vec<ListedRelease> = serde_json::from_slice(&request("?per_page=100")?)?;
            self.newest(releases.iter().filter(|r| !r.draft).map(|r| r.tag_name.as_str()))
                .and_then(|tag| releases.iter().find(|r| !r.draft && r.tag_name == tag))
                .cloned()
                .ok_or_else(invalid)?
        };
        ensure!(!listed.draft, invalid());
        let tag = &listed.tag_name;
        let file = self.file(self.version(tag).ok_or_else(invalid)?);
        let asset = listed.assets.iter().find(|a| a.name == file).ok_or_else(invalid)?;
        self.release(tag, asset.digest.as_deref().unwrap_or_default()).ok_or_else(invalid)
    }

    fn newest<'a>(&self, tags: impl Iterator<Item = &'a str>) -> Option<&'a str> {
        tags.filter_map(|tag| Some((tag, self.version(tag)?)))
            .max_by(|a, b| compare(a.1, b.1).unwrap_or(Ordering::Equal))
            .map(|(tag, _)| tag)
    }

    fn page(&self, get: impl Fn(&str) -> Result<String>) -> Result<Release> {
        static TAG: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"/releases/expanded_assets/([a-zA-Z0-9.-]+)["']"#).unwrap());
        static ROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>(.*?)</li>").unwrap());
        static DIGEST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"sha256:[a-fA-F0-9]{64}\b").unwrap());
        let suffix = if self.source == ComponentSource::Aurora { "/latest" } else { "?q=dlssnr" };
        let page = get(suffix)?;
        let tags = TAG.captures_iter(&page).filter_map(|m| Some(m.get(1)?.as_str()));
        let tag = self.newest(tags).ok_or_else(invalid)?;
        let file = self.file(self.version(tag).ok_or_else(invalid)?);
        let href = format!("/{}/releases/download/{tag}/{file}", self.repository);
        let assets = get(&format!("/expanded_assets/{tag}"))?;
        ROW.captures_iter(&assets)
            .find_map(|row| {
                if !['"', '\''].iter().any(|q| row[1].contains(&format!("href={q}{href}{q}"))) {
                    return None;
                }
                self.release(tag, DIGEST.find(&row[1])?.as_str())
            })
            .ok_or_else(invalid)
    }

    fn lookup(&self) -> Result<Release> {
        let hosts = Hosts::default();
        self.api(&hosts).or_else(|_| {
            self.page(|suffix| {
                let url = format!("{}/{}/releases{suffix}", hosts.site, self.repository);
                let bytes = github::request(&url, Some("text/html"), 8 << 20, TIMEOUT, |_, _| {})?;
                Ok(String::from_utf8(bytes)?)
            })
        })
    }

    fn record(&self) -> PathBuf {
        paths::profile_dir().join(format!("{}-release.json", self.id))
    }

    /// Only the version is kept across restarts. Download addresses and digests come from GitHub.
    pub fn latest(&self) -> Option<String> {
        let cached = self.cache.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|(_, r)| r.version.clone());
        cached.or_else(|| json_store::read::<String>(&self.record()).ok().filter(|v| version(v).is_some()))
    }

    pub fn check(&self, force: bool) -> Result<Release> {
        static CHECKS: SingleFlight<Result<Release, String>> = SingleFlight::new();
        if !force
            && let Some((at, release)) = &*self.cache.lock().unwrap_or_else(PoisonError::into_inner)
            && at.elapsed() < Duration::from_secs(60)
        {
            return Ok(release.clone());
        }
        CHECKS
            .run(self.id, || {
                let release = self.lookup().map_err(|error| format!("{error:#}"))?;
                if let Err(error) = json_store::write(&self.record(), &release.version) {
                    warn!("{}: {error:#}", self.id);
                }
                *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), release.clone()));
                Ok(release)
            })
            .map_err(Error::msg)
    }

    pub fn changed(&self) {
        let games = if self.source == ComponentSource::Aurora {
            [NEVERNESS, SILVER_PALACE]
        } else {
            [ENDFIELD, WUTHERING_WAVES]
        };
        for id in games {
            COMPONENTS_CHANGED.emit(ComponentsChanged { game_id: id.into(), source: Some(self.source) });
        }
    }
}

/// A new, private directory on the destination volume. Publishing a verified file needs only a rename.
pub(crate) struct Staging(pub PathBuf);

impl Staging {
    pub fn new(destination: &Path) -> Result<Self> {
        let path = temporary_beside(destination, "incoming");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_use_the_right_archive_and_only_its_own_digest() {
        let sha = "a".repeat(64);
        let page = r#"<a href="/releases/expanded_assets/v2.4.1"></a>"#;
        let assets = format!(
            r#"<li><a href="/Daturaxoxo/Aurora/releases/download/v2.4.1/AuroraPortable.zip.bad">bad</a>sha256:{sha}</li>"#
        );
        let read = |html: &str| AURORA.page(|suffix| Ok(if suffix == "/latest" { page } else { html }.into()));
        assert!(read(&assets).is_err());
        assert_eq!(read(&assets.replace(".zip.bad", ".zip")).unwrap().sha256, sha);
        assert!(DLSS5.release("dlssnr-310.9.16-nvidia", &format!("sha256:{sha}")).is_none());
        assert!(DLSS5.release("dlssnr-310.10.1-nvidia", &format!("sha256:{sha}")).is_some());
        assert!(newer("310.10.1", "310.9.16.0"));
        assert!(!newer("310.9.16", "310.9.16.0"));
        assert!(!newer("310.9.16", "310.9.160"));
        let tags = ["dlssnr-310.10.1-nvidia", "dlssnr-310.9.16-nvidia", "other-900.9.1", "dlssnr-310.10.2-beta"];
        assert_eq!(DLSS5.newest(tags.into_iter()), Some(tags[0]));
    }
}
