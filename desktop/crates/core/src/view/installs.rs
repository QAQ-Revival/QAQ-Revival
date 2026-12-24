//! Words for packages that are not Mods, and for the links of a published Mod.

use crate::{
    install::{managed::ManagedInstallResult, paths::InstallContentType},
    t,
};

/// What a file can be installed as, in the order a menu lists them.
pub const CONTENT_TYPES: [InstallContentType; 3] =
    [InstallContentType::Mod, InstallContentType::GamePackageUpdate, InstallContentType::Fixer];

pub fn content_type_label(content_type: InstallContentType) -> String {
    match content_type {
        InstallContentType::Mod => t!("mods.managedInstall.asMod"),
        InstallContentType::GamePackageUpdate => t!("mods.managedInstall.updateGamePackage"),
        InstallContentType::Fixer => t!("mods.managedInstall.installFixer"),
    }
}

pub fn result_message(result: &ManagedInstallResult) -> String {
    match result.content_type {
        InstallContentType::Fixer => t!("mods.managedInstall.fixerUpdated", fileName = result.file_name),
        _ => t!("mods.managedInstall.gamePackageUpdated", copiedFiles = result.copied_files),
    }
}

/// A cloud drive a Mod can also be downloaded from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Netdisk {
    Baidu,
    Quark,
}

impl Netdisk {
    pub fn label(self) -> String {
        match self {
            Self::Baidu => t!("market.sources.baiduDrive"),
            Self::Quark => t!("market.sources.quarkDrive"),
        }
    }
}

/// The drives with a usable address. `baidu` is a market Mod's `downloadUrl`, `quark` its `quarkDownloadUrl`.
pub fn netdisk_links<'a>(baidu: &'a str, quark: &'a str) -> Vec<(Netdisk, &'a str)> {
    let is_web = |url: &str| {
        let scheme = url.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
        matches!(scheme.as_deref(), Some("http" | "https"))
    };
    let links = [(Netdisk::Baidu, baidu.trim()), (Netdisk::Quark, quark.trim())];
    links.into_iter().filter(|(_, url)| is_web(url)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_links() {
        assert_eq!(netdisk_links(" HTTPS://pan.example/1 ", "market:12"), [(Netdisk::Baidu, "HTTPS://pan.example/1")]);
        assert!(netdisk_links("", "javascript:x").is_empty());
    }
}
