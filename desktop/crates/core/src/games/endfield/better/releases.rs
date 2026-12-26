//! Upstream publishes a Windows setup wizard, not a portable archive.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use regex::Regex;

use crate::{
    install::{
        github::{self, ListedRelease},
        mi_forks,
    },
    net,
    prelude::*,
    system::launch,
};

const REPO: &str = "Dr-hydra/Better-Endfield";
const TIMEOUT: Duration = Duration::from_secs(25);
const LIMIT: u64 = 512 << 20;
static LATEST: Mutex<Option<Release>> = Mutex::new(None);

#[derive(Clone)]
struct Release {
    version: String,
    asset: String,
    digest: String,
    size: u64,
}

fn setup(tag: &str) -> Option<(String, String)> {
    let version = tag.strip_prefix('v')?;
    let parts: Vec<_> = version
        .split('.')
        .map(str::parse::<u16>)
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.len() != 3 || parts[0] != 4 || parts.iter().map(u16::to_string).collect::<Vec<_>>().join(".") != version {
        return None;
    }
    Some((version.into(), format!("BetterEndfieldNext-{version}-Setup.exe")))
}

fn listed(release: &ListedRelease) -> Option<Release> {
    let (version, asset) = setup(&release.tag_name)?;
    let file = release.assets.iter().find(|candidate| candidate.name == asset)?;
    let digest = file.digest.as_ref()?.strip_prefix("sha256:")?.to_lowercase();
    (!release.draft && file.size <= LIMIT && mi_forks::is_hex(&digest, 64)).then_some(Release {
        version,
        asset,
        digest,
        size: file.size,
    })
}

fn from_page(hosts: &github::Hosts) -> Result<Release> {
    let page = format!("{}/{REPO}/releases", hosts.site);
    let html = |url: &str| -> Result<String> {
        Ok(String::from_utf8(github::request(
            url,
            Some("text/html"),
            8 << 20,
            TIMEOUT,
            |_, _| {},
        )?)?)
    };
    let listing = html(&page)?;
    let pattern = Regex::new(r#"/releases/expanded_assets/(v4\.\d+\.\d+)["']"#)?;
    let tag = pattern
        .captures(&listing)
        .ok_or_else(|| Error::msg(t!("desktop.better.noRelease")))?[1]
        .to_owned();
    let (_, asset) = setup(&tag).ok_or_else(|| Error::msg(t!("desktop.better.noRelease")))?;
    let assets = html(&format!("{page}/expanded_assets/{tag}"))?;
    let link = format!("/{REPO}/releases/download/{tag}/{asset}");
    let digest = Regex::new(r"(?i)sha256:[0-9a-f]{64}")?;
    let row = Regex::new(r"(?is)<li\b[^>]*>.*?</li>")?
        .find_iter(&assets)
        .find(|row| row.as_str().contains(&link))
        .ok_or_else(|| Error::msg(t!("desktop.better.noRelease")))?;
    let digest = digest.find(row.as_str()).map(|hash| hash.as_str().to_owned());
    let asset = github::ListedAsset {
        name: asset,
        size: 0,
        digest,
    };
    listed(&ListedRelease {
        tag_name: tag,
        assets: vec![asset],
        ..Default::default()
    })
    .ok_or_else(|| Error::msg(t!("desktop.better.noRelease")))
}

pub fn latest() -> Option<String> {
    LATEST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|release| release.version.clone())
}

pub fn check() -> Result<()> {
    let hosts = github::Hosts::default();
    let release = match github::releases(&hosts, REPO, TIMEOUT)
        .ok()
        .and_then(|items| items.iter().find_map(listed))
    {
        Some(release) => release,
        None => from_page(&hosts)?,
    };
    *LATEST.lock().unwrap_or_else(PoisonError::into_inner) = Some(release);
    Ok(())
}

pub fn install() -> Result<()> {
    static BUSY: task::Solo = task::Solo::new();
    let _busy = BUSY.begin().ok_or_else(|| Error::msg(t!("desktop.better.busy")))?;
    super::super::vulkan::assert_endfield_stopped()?;
    let token = CancelToken::new();
    jobs::track(JobSpec::new("be-setup", "desktop.better.download").cancel(&token), |job| {
        if latest().is_none() {
            check()?;
        }
        ensure!(!super::status().current, t!("desktop.better.current"));
        let release = LATEST
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| Error::msg(t!("desktop.better.noRelease")))?;
        let url = format!(
            "https://github.com/{REPO}/releases/download/v{}/{}",
            release.version, release.asset
        );
        let dir = paths::data_root().join("BetterEndfield");
        let file = dir.join(&release.asset);
        let mut options = net::DownloadOptions::default().limit(LIMIT).sha256(release.digest);
        if release.size != 0 {
            options = options.size(release.size);
        }
        net::download_to_file(
            &url,
            &file,
            options,
            |done, total| {
                job.progress(
                    JobProgress::phase("desktop.better.download")
                        .of(done, total.unwrap_or_default())
                        .bytes(),
                );
            },
            &token,
        )?;
        token.check()?;
        super::super::vulkan::assert_endfield_stopped()?;
        let target = super::root().unwrap_or_else(|| dir.join("Program"));
        launch::start(&file, &dir, &[format!("/DIR={}", target.display())])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_the_windows_installer_and_its_digest() {
        let mut release = ListedRelease {
            tag_name: "v4.4.4".into(),
            assets: vec![github::ListedAsset {
                name: "BetterEndfieldNext-4.4.4-Setup.exe".into(),
                digest: Some(format!("sha256:{}", "ab".repeat(32))),
                size: 1,
            }],
            ..Default::default()
        };
        assert_eq!(listed(&release).unwrap().version, "4.4.4");
        release.assets[0].digest = None;
        assert!(listed(&release).is_none());
        assert!(setup("v4.4.4/../../tool").is_none());
        assert!(setup("v3.5.0").is_none());
    }
}
