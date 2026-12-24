//! What the game shows with the enabled Mods: one bundle merged as the loader merges it, for the
//! preview alone.

use std::{collections::HashMap, fs};

use super::{
    deployment::{self, Deploy, ModEntry},
    files,
    preview::{ItemKind, ObjectType, PreviewItem, Role},
    quality::Quality,
    resource_groups::logical_key,
    service,
};
use crate::prelude::*;

pub(super) struct Merge<'a> {
    /// Where the merged bundle is kept.
    pub folder: &'a Path,
    pub bundle: &'a str,
    /// The Mods that replace something in it, in the order they are deployed.
    pub entries: Vec<ModEntry>,
    pub quality: &'a Quality,
    pub original_hd: bool,
}

/// Merges a bundle with the same projection and builder a live reload uses, in a folder of its
/// own that the game never sees.
pub(super) fn merge(merge: Merge<'_>) -> Result<PathBuf> {
    let service::Paths { library, game, .. } = service::paths();
    let invalid = || crate::error::anyhow!(t!("arknights.preview.errors.invalid"));
    ensure!(logical_key(merge.bundle).as_deref() == Some(merge.bundle) && !merge.entries.is_empty(), invalid());
    let target = merge.folder.join(merge.bundle.rsplit('/').next().unwrap_or_default());
    files::assert_outside_game(&target, game.as_deref())?;
    if target.exists() {
        return Ok(target);
    }
    fs::create_dir_all(merge.folder)?;
    let work = Work(merge.folder.join(format!("build-{}", uuid::Uuid::new_v4().simple())));
    let (resources, output, scope) = (work.0.join("Resources"), work.0.join("out"), work.0.join("scope"));
    fs::create_dir_all(&scope)?;
    let mut ids: Vec<&String> = merge.entries.iter().flat_map(|entry| &entry.character_ids).collect();
    ids.sort();
    ids.dedup();
    let request = json!({
        "action": "build-bundles", "source": resources, "gamePath": game, "output": output, "scopeSource": scope,
        "affectedBundles": [merge.bundle], "characterIds": ids, "quality": merge.quality, "originalHD": merge.original_hd,
        "hashStore": null
    });
    let plan = deployment::prepare(merge.entries, None)?;
    let options = Deploy {
        library: &library,
        destination: &resources,
        game: game.as_deref(),
        changed: None,
        force: false,
        can_reuse_build: None,
    };
    deployment::deploy(options, &plan)?;
    let built = service::run_worker(&request, None)?;
    let rows = built["bundles"].as_array().into_iter().flatten();
    let mut rows = rows.filter(|row| row["logical"].as_str().and_then(logical_key).as_deref() == Some(merge.bundle));
    let replacement = rows.find_map(|row| row["replacement"].as_str().filter(|file| !file.is_empty()));
    let replacement = replacement.context(t!("arknights.preview.errors.missing"))?;
    let file = paths::resolve(output.join(replacement));
    ensure!(files::inside(&file, &output), invalid());
    files::assert_no_links(&file)?;
    files::rename_directory(&file, &target)?;
    Ok(target)
}

/// A folder that is removed when the work is over.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Pairs the items of the game's list with those of the merged bundle, by id. The list of an
/// operator names full paths, that of a single file its own name, so what an item is tells them
/// apart, and its place among items that are alike.
pub(super) fn match_items<'a>(
    original: impl Iterator<Item = &'a PreviewItem>,
    merged: &'a [PreviewItem],
) -> HashMap<&'a str, &'a str> {
    type Identity<'a> = (ItemKind, &'a str, Option<Role>, Option<ObjectType>, usize);
    fn identities<'a>(items: impl Iterator<Item = &'a PreviewItem>) -> impl Iterator<Item = (Identity<'a>, &'a str)> {
        let mut seen = HashMap::new();
        items.map(move |item| {
            let place = seen.entry((item.kind, item.name.as_str(), item.role, item.object)).or_insert(0);
            *place += 1;
            ((item.kind, item.name.as_str(), item.role, item.object, *place), item.id.as_str())
        })
    }
    let merged: HashMap<_, _> = identities(merged.iter()).collect();
    identities(original).filter_map(|(identity, id)| Some((id, *merged.get(&identity)?))).collect()
}
