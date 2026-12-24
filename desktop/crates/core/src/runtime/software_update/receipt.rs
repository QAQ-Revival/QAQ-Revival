//! The receipt of a local build that was deployed over a release.
//!
//! It is written by the deployment tool, `tools/software-update-receipt.cjs`, which the person who
//! deploys runs with an independent copy of the build. The digest is sealed for this Windows
//! account, so editing a file and its digest in the same folder is not enough to pass.

use std::{collections::BTreeMap, sync::LazyLock};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::Regex;
use sha2::{Digest, Sha256};

use super::payload::FileEntry;
use crate::{
    prelude::*,
    support::{hash, js},
    system::windows::unprotect,
};

pub const RECEIPT: &str = "local-deployment-receipt.json";
pub const FORMAT: &str = "QAQ-Revival/local-deployment/1";

/// The part of a receipt the seal covers.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReceiptData {
    pub format: String,
    /// Digest of the folder's path, so a receipt cannot be carried to another installation.
    pub location: String,
    pub original: String,
    /// Digest of the release manifest the build was deployed over.
    pub base: String,
    pub version: String,
    pub files: Vec<ReceiptFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReceiptFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// Identifies an installation folder.
pub fn location(root: &Path) -> std::io::Result<String> {
    let real = std::fs::canonicalize(root)?.to_string_lossy().into_owned();
    let real = match real.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => real.trim_start_matches(r"\\?\").to_owned(),
    };
    Ok(hash::sha256(real.to_lowercase()))
}

/// Whether a file may be part of a local build. `original` are the files of the release.
pub fn is_eligible(name: &str, original: &BTreeMap<String, FileEntry>) -> bool {
    static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|/)(?:\.env|\.git|logs?|backups?|userdata|profiles?|savegames?|presets?)(?:/|$)|\.(?:log|bak|tmp|sav)$").unwrap()
    });
    static COMPONENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^local-components/(?:xxmi-installer|arknights-tools|efmi-core|efmr|xxmi-runtime-vulkan|wwmi-dx12-qaqr|",
            r"xxmi-runtime|eff|endfield-hdr|efmi-vulkan|wwmi-dx12|optiscaler|apmi-core)/"
        ))
        .unwrap()
    });
    static APPLICATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^resources/app/out/(?:(?:main|preload|renderer|shared)/.+\.(?:[cm]?js|css|html)|",
            r"shared/i18n/locales/[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\.json|renderer/\.vite/manifest\.json|",
            r"main/(?:games/[A-Za-z0-9_-]+/)?licenses/[A-Za-z0-9_.-]+\.txt|main/games/wuwa/wuwa-dx12-launch\.ps1)$"
        ))
        .unwrap()
    });
    // Code, although its folder is called like one of the user's.
    if ["resources/app/out/main/presets/service.cjs", "resources/texconv.exe", "resources/LICENSE-DirectXTex.txt"].contains(&name) {
        return true;
    }
    !PERSONAL.is_match(name) && (original.contains_key(name) || COMPONENT.is_match(name) || APPLICATION.is_match(name))
}

fn fingerprint(data: &Value) -> Vec<u8> {
    Sha256::digest(js::stringify(data)).to_vec()
}

/// Whether `seal` was made for `data` by this Windows account.
pub fn is_sealed(data: &Value, seal: &str) -> bool {
    (1..=4096).contains(&seal.len())
        && STANDARD.decode(seal).ok().and_then(|sealed| unprotect(&sealed, FORMAT).ok()).is_some_and(|digest| digest == fingerprint(data))
}

#[cfg(test)]
pub fn seal(data: &Value) -> String {
    STANDARD.encode(crate::system::windows::protect(&fingerprint(data), FORMAT).unwrap())
}
