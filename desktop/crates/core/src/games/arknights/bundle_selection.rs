//! What a Mod holds, by part.

use std::collections::{BTreeSet, HashSet};

use super::{
    files::{self, FileEntry, ReadOptions, WalkOptions, extension, is_bundle, resource_key},
    resource_groups::{BundlePart, Resource, group_resources, logical_key, loose_binding, selection_key},
};
use crate::{prelude::*, support::collate};

/// The kinds of file the PC client's loader takes. The extension is in lower case with its dot.
pub fn is_loadable(extension: &str) -> bool {
    matches!(extension, ".png" | ".skel" | ".atlas" | ".json")
}

/// The parts a package of the older layout had switched on, in one spelling and sorted.
pub fn normalize(keys: &[String]) -> Result<Vec<String>> {
    let keys = Some(keys).filter(|keys| !keys.is_empty() && keys.len() <= 20000);
    let unique: Option<BTreeSet<_>> = keys.and_then(|keys| keys.iter().map(|key| selection_key(key)).collect());
    match unique {
        Some(keys) => Ok(keys.into_iter().collect()),
        None => bail!(t!("arknights.errors.invalidManifest")),
    }
}

/// A resource as [`describe_bundles`] takes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Loadable<'a> {
    /// Empty for a loose file.
    pub bundle: &'a str,
    /// The binding's target, or the file's name.
    pub target: &'a str,
    /// In lower case, with its dot. Empty to take the target's.
    pub extension: &'a str,
    pub appearance_aliases: &'a [String],
}

/// What a version holds, by part. A version that could be cut holds one. Nothing for a package
/// with an unconverted bundle.
pub fn describe_bundles(resources: &[Loadable<'_>], enabled: bool) -> Vec<BundlePart> {
    let kind = |item: &Loadable<'_>| {
        if item.extension.is_empty() { extension(item.target) } else { item.extension.to_owned() }
    };
    if resources.iter().any(|item| is_bundle(&kind(item))) {
        return Vec::new();
    }
    let eligible: Vec<_> = resources
        .iter()
        .filter(|item| is_loadable(&kind(item)))
        .filter_map(|item| {
            if logical_key(item.bundle).is_some() {
                Some((item.bundle.to_owned(), item.target, item.appearance_aliases))
            } else if item.bundle.is_empty() {
                loose_binding(item.target).map(|binding| (binding.bundle, item.target, item.appearance_aliases))
            } else {
                None
            }
        })
        .collect();
    let eligible: Vec<_> =
        eligible.iter().map(|(bundle, target, aliases)| Resource { bundle, target, aliases }).collect();
    let mut parts: Vec<_> = group_resources(&eligible)
        .into_iter()
        .map(|group| BundlePart {
            targets: group.resources.iter().map(|at| resource_key(eligible[*at].target)).collect(),
            key: group.key,
            bundle: group.bundle,
            kind: group.kind,
            skin: group.skin,
            stage: group.stage,
            picture: group.picture,
            enabled,
            ..BundlePart::default()
        })
        .collect();
    parts.sort_by(|left, right| collate::compare(&left.key, &right.key));
    parts
}

#[derive(Clone, Debug, Default)]
pub struct Available {
    pub bundles: Vec<BundlePart>,
    /// Some resource belongs to no known part.
    pub loose: bool,
}

/// Reads what a Mod folder holds, limited to the `wanted` bundles when given.
pub fn available(directory: &Path, wanted: Option<&HashSet<String>>) -> Result<Available> {
    let walked = files::walk(directory, WalkOptions::names(), None)?;
    if walked.files.iter().any(|file| is_bundle(&file.extension)) {
        bail!(t!("arknights.errors.convertFirst"));
    }
    let options = ReadOptions { listing: Some(&walked.listing), ..ReadOptions::default() };
    let bindings = files::read_bindings(directory, options)?.bindings;
    let resources: Vec<&FileEntry> = walked.files.iter().filter(|file| is_loadable(&file.extension)).collect();
    let mut loose = false;
    let mut bound = Vec::new();
    for file in resources {
        if let Some(binding) = bindings.get(&file.path) {
            let aliases = binding.appearance_aliases.as_slice();
            bound.push((binding.bundle.clone(), binding.target.as_str(), file.extension.as_str(), aliases));
        } else if let Some(binding) = loose_binding(&file.name) {
            bound.push((binding.bundle, file.name.as_str(), file.extension.as_str(), &[]));
        } else {
            loose = true;
        }
    }
    bound.retain(|(bundle, ..)| wanted.is_none_or(|wanted| wanted.contains(bundle)));
    let bound: Vec<_> = bound
        .iter()
        .map(|(bundle, target, extension, aliases)| Loadable { bundle, target, extension, appearance_aliases: aliases })
        .collect();
    let enabled = !files::is_disabled(&files::file_name(directory));
    Ok(Available { bundles: describe_bundles(&bound, enabled), loose })
}

/// Filing keeps an import together when even one loadable resource is unassigned. A part's card
/// is no authority to delete the other resources in that folder.
pub fn can_remove_part(directory: &Path, key: &str) -> Result<bool> {
    let Available { bundles, loose } = available(directory, None)?;
    Ok(!loose && matches!(bundles.as_slice(), [only] if only.key == key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_part_is_deleted_only_with_a_folder_that_holds_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str| fs::write(folder.path().join(name), "").unwrap();
        let is_removable = |key: &str| can_remove_part(folder.path(), key).unwrap();
        write("illust_char_4133_logos_ambiencesynesthesia#6.png");
        let key = available(folder.path(), None).unwrap().bundles[0].key.clone();
        assert!(is_removable(&key) && !is_removable(&key.replace("illustration", "battle")));
        write("other.png");
        assert!(!is_removable(&key));
        fs::remove_file(folder.path().join("other.png")).unwrap();
        write("build_char_4133_logos_ambiencesynesthesia#6.png");
        assert_eq!(available(folder.path(), None).unwrap().bundles.len(), 2);
        assert!(!is_removable(&key));
        write("char_4133_logos.ab");
        assert!(can_remove_part(folder.path(), &key).is_err());
    }
}
