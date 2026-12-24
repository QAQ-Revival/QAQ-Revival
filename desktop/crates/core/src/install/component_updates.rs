//! Newer builds of a component, published by its fork, `install/component-updates.cjs`.

use super::mi_forks::Bundle;
use crate::prelude::*;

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
        text.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    let (mut left, mut right) = (numbers(left), numbers(right));
    let length = left.len().max(right.len());
    left.resize(length, 0);
    right.resize(length, 0);
    left.cmp(&right)
}
