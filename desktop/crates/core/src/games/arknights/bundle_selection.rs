//! What a Mod holds, by part.

use std::collections::HashSet;

use super::{files, resource_groups::BundlePart};
use crate::prelude::*;

/// The kinds of file the PC client's loader takes. The extension is in lower case with its dot.
pub fn is_loadable(extension: &str) -> bool {
    matches!(extension, ".png" | ".skel" | ".atlas" | ".json")
}

/// The parts a package of the older layout had switched on, in one spelling and sorted.
pub fn normalize(_keys: &[String]) -> Result<Vec<String>> {
    todo!()
}

/// A resource as [`describe_bundles`] takes it.
#[derive(Clone, Debug, Default)]
pub struct Loadable<'a> {
    /// Empty for a loose file.
    pub bundle: &'a str,
    /// The binding's target, or the file's name.
    pub target: &'a str,
    /// In lower case, with its dot.
    pub extension: &'a str,
    pub appearance_aliases: &'a [String],
}

/// What a version holds, by part. A version that could be cut holds one. Nothing for a package
/// with an unconverted bundle.
pub fn describe_bundles(_resources: &[Loadable<'_>], _enabled: bool) -> Vec<BundlePart> {
    todo!()
}

#[derive(Clone, Debug, Default)]
pub struct Available {
    pub bundles: Vec<BundlePart>,
    /// Some resource belongs to no known part.
    pub loose: bool,
}

/// Reads what a Mod folder holds, limited to the `wanted` bundles when given.
pub fn available(_directory: &Path, _wanted: Option<&HashSet<String>>) -> Result<Available> {
    todo!()
}

/// Filing keeps an import together when even one loadable resource is unassigned. A part's card
/// is no authority to delete the other resources in that folder.
pub fn can_remove_part(directory: &Path, key: &str) -> Result<bool> {
    let Available { bundles, loose } = available(directory, None)?;
    Ok(!loose && matches!(bundles.as_slice(), [only] if only.key == key))
}

#[allow(unused_imports)]
use files as _;
