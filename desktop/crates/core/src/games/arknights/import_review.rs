//! Leaves out imported versions the library or the game already has.

use std::fs;

use uuid::Uuid;

use super::{
    comparison_window::{self, ComparedVersion, ComparisonRequest, ReviewSizes},
    files,
    filing::{self, NewVersion},
    import_pc::Stage,
    layout::{self, ModName},
    preview_worker::{self, Priority},
    resource_groups::{bundle_of, loose_binding, selection_key},
    service::{Existing, Paths, SkipReason, SkippedVersion},
    stat::Kind,
};
use crate::{mods::store, prelude::*};

/// Removes a version an import just made. Only the disabled copy that filing created: the folder's
/// identity and its content are compared again after the user answered. False when it is no
/// longer that one.
pub fn discard(version: &NewVersion, places: &Paths, fingerprint: &str) -> Result<bool> {
    let directory = version.path.as_path();
    let owner = store::owner(directory);
    let disabled = layout::identify(&places.library, directory).is_some_and(|found| !found.enabled);
    let same = disabled
        && store::text(&owner, filing::FOLDER)? == Some(filing::identity(directory)?)
        && store::text(&owner, filing::PART)?.as_ref() == Some(&version.key)
        && files::fingerprint(directory)? == fingerprint;
    if !same {
        return Ok(false);
    }
    files::assert_no_links(directory)?;
    let stage = Stage(places.root.join(format!("skipped-import-{}", Uuid::new_v4())));
    files::assert_outside_game(&stage.0, places.game.as_deref())?;
    files::rename_directory(directory, &stage.0)?;
    if let Err(error) = store::transaction(|| filing::remove_rows(&owner)) {
        files::rename_directory(&stage.0, directory)?;
        return Err(error);
    }
    drop(stage);
    if let Some(folder) = directory.parent() {
        layout::prune(&places.library, folder);
    }
    Ok(true)
}

struct Input {
    source: PathBuf,
    bindings: Vec<Value>,
}

/// A version as the worker compares it. Nothing when its resources are not all of one bundle.
fn input(directory: &Path, bundle: &str) -> Result<Option<Input>> {
    let found = files::inspect(directory)?;
    if !found.bundles.is_empty() || !found.collisions.is_empty() || found.identities.is_empty() {
        return Ok(None);
    }
    let mut bindings = Vec::new();
    for row in &found.identities {
        let (own, target) = if row.bundle.is_empty() {
            let Some(binding) = loose_binding(&row.target) else { return Ok(None) };
            (binding.bundle, binding.target)
        } else {
            (row.bundle.clone(), row.target.clone())
        };
        if !own.eq_ignore_ascii_case(bundle) {
            return Ok(None);
        }
        let file = files::slashed(&files::relative(&row.path, directory));
        bindings.push(json!({ "file": file, "target": target }));
    }
    Ok(Some(Input { source: directory.to_path_buf(), bindings }))
}

/// Compares a new version with the others of its part and with the game. Asks about one that is
/// merely similar. Returns what it repeats when it was left out.
pub fn review(version: &NewVersion, places: &Paths) -> Result<Option<SkippedVersion>> {
    let directory = version.path.as_path();
    let Some(key) = selection_key(&version.key).filter(|_| !version.enabled && !version.raw) else { return Ok(None) };
    let bundle = bundle_of(&key).unwrap_or_default();
    let kind = match key.split("::").nth(1) {
        Some(kind) => kind,
        None if bundle.starts_with("avg/characters/") => "story",
        None => "bundle",
    };
    let Some(incoming) = input(directory, &bundle)? else { return Ok(None) };
    let folder = directory.parent().unwrap_or(directory);
    let mut peers = Vec::new();
    for child in files::read_folder(folder)? {
        let peer = folder.join(&child.name);
        let other = child.kind == Kind::Folder && !child.name.starts_with('.') && peer != directory;
        if other && store::text(&store::owner(&peer), filing::PART)?.as_ref() == Some(&key) {
            peers.extend(input(&peer, &bundle)?);
        }
    }
    // The version in use is the one to name when several are alike.
    peers.sort_by_key(|peer| files::is_disabled(&files::file_name(&peer.source)));
    let fingerprint = files::fingerprint(directory)?;
    let versions: Vec<_> = std::iter::once(&incoming)
        .chain(&peers)
        .map(|it| json!({ "source": it.source.to_string_lossy(), "bindings": it.bindings }))
        .collect();
    let game = places.game.as_deref().map(|game| game.to_string_lossy()).unwrap_or_default();
    let request =
        json!({ "action": "review-import", "versions": versions, "bundle": bundle, "kind": kind, "gamePath": game });
    let result = preview_worker::request(request, Priority::User)?;
    let status = match result["status"].as_str() {
        Some("identical") => SkipReason::Identical,
        Some("similar") => SkipReason::Similar,
        _ => return Ok(None),
    };
    let matched = result["index"].as_u64().and_then(|at| peers.get(at as usize));
    let origin = result["origin"].as_str().filter(|origin| !origin.is_empty());
    let name = |directory: &Path| layout::identify(&places.library, directory).map(|found| found.name);
    let Some(own) = name(directory) else { return Ok(None) };
    let prior = matched.and_then(|matched| name(&matched.source));
    let existing = match (&prior, origin) {
        (Some(prior), _) => Existing::Mod(prior.mod_name.clone()),
        (None, Some("game")) => Existing::Game,
        (None, Some(origin)) => Existing::Origin(origin.to_owned()),
        (None, None) => return Ok(None),
    };
    if status == SkipReason::Similar {
        let sizes: ReviewSizes = Deserialize::deserialize(&result["sizes"]).unwrap_or_default();
        if comparison_window::review_import(question(&key, prior.as_ref(), &own), sizes)? {
            return Ok(None);
        }
    }
    if matched.is_some_and(|matched| !matched.source.exists()) || !discard(version, places, &fingerprint)? {
        return Ok(None);
    }
    Ok(Some(SkippedVersion { status, mod_name: own.mod_name, existing }))
}

/// The existing version on the left, the import on the right.
fn question(key: &str, prior: Option<&ModName>, own: &ModName) -> ComparisonRequest {
    let compared = |name: &ModName| ComparedVersion {
        character_name: name.character_name.clone(),
        mod_name: name.mod_name.clone(),
        title: layout::version_label(&name.mod_name).to_owned(),
    };
    ComparisonRequest {
        key: key.to_owned(),
        versions: prior.into_iter().chain([own]).map(compared).collect(),
        initial: Some(if prior.is_some() { [0, 1] } else { [1, 0] }),
        title: format!("{} · {}", own.character_name, layout::part_label(&own.mod_name)),
        ..ComparisonRequest::default()
    }
}

/// Removes what is left of a package that could not be filed. It is a copy of the user's file and
/// must not stay where nobody sees it.
pub fn drop_incoming(directory: &Path, places: &Paths) {
    if files::inside(directory, &places.library.join(layout::INCOMING)) {
        let _ = fs::remove_dir_all(directory);
    }
}
