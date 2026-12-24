//! Converts an imported game bundle to loose resources, against the bundles of the installed game.
//! The original is kept outside the Mods, and the version keeps its identity and metadata.

use std::{collections::HashSet, fs};

use uuid::Uuid;

use super::{
    files::{self, is_disabled},
    service::{self, Paths},
};
use crate::{mods::store, prelude::*};

pub enum Converted {
    /// It was loose resources already.
    Nothing,
    /// Everything in it is what the game has.
    Identical { fingerprint: String },
    Done {
        /// Resources of the bundle the game has no place for.
        unmatched: usize,
    },
}

/// One of the worker's plans that writes something.
fn is_change(plan: &&Value) -> bool {
    plan["matched"] == true && has_bundle(plan) && plan["comparison"] != "identical"
}

fn has_bundle(plan: &Value) -> bool {
    plan["bundle"].as_str().is_some_and(|bundle| !bundle.is_empty())
}

pub fn convert(source: &Path, places: &Paths, character_ids: &[String]) -> Result<Converted> {
    let input = files::inspect(source)?;
    let Some(raw) = input.bundles.first() else { return Ok(Converted::Nothing) };
    let alone = input.bundles.len() == 1 && input.manifests.is_empty() && input.identities.is_empty();
    ensure!(is_disabled(&files::file_name(source)) && alone, t!("arknights.errors.splitUnbound"));
    let game = places.game.as_deref().filter(|game| game.exists());
    let game = game.with_context(|| t!("arknights.preview.errors.noGame"))?;
    let fingerprint = files::fingerprint(source)?;
    let request = |more: Value| {
        let mut request = json!({
            "source": source.to_string_lossy(), "gamePath": game.to_string_lossy(), "characterIds": character_ids,
        });
        if let (Value::Object(all), Value::Object(more)) = (&mut request, more) {
            all.extend(more);
        }
        request
    };
    let changed = || crate::error::anyhow!(t!("arknights.errors.changed"));
    let analysis = service::run_worker(&request(json!({})), None)?;
    let all = analysis["plans"].as_array().cloned().unwrap_or_default();
    let is_bundle = analysis["kind"] == "bundle";
    let baseline = analysis["baselineFingerprint"].as_str().is_some_and(|text| !text.is_empty());
    let identical = |plan: &Value| plan["matched"] == true && has_bundle(plan) && plan["comparison"] == "identical";
    if is_bundle && baseline && !all.is_empty() && all.iter().all(identical) && files::fingerprint(source)? == fingerprint {
        return Ok(Converted::Identical { fingerprint });
    }
    let plans: Vec<&Value> = all.iter().filter(is_change).collect();
    let bundles: HashSet<_> = plans.iter().map(|plan| plan["bundle"].as_str()).collect();
    ensure!(is_bundle && baseline && bundles.len() == 1, t!("arknights.errors.autoMatch"));
    let ids: Vec<_> = plans.iter().map(|plan| &plan["id"]).collect();
    let id = Uuid::new_v4().to_string();
    let stage = Stage(places.root.join(format!("conversion-{id}")));
    let kept = Path::new("OriginalBundles").join(&id).join(&raw.name);
    let original = places.root.join(&kept);
    files::assert_outside_game(&stage.0, Some(game))?;
    files::assert_outside_game(&original, Some(game))?;
    ensure!(!files::inside(&original, source) && !stage.0.exists(), t!("arknights.errors.invalidPath"));
    let result =
        service::run_worker(&request(json!({ "output": stage.0.to_string_lossy(), "selectedIds": ids })), None)?;
    let as_planned = result["written"] == plans.len()
        && result["baselineFingerprint"] == analysis["baselineFingerprint"]
        && result["plans"] == analysis["plans"];
    if !as_planned || files::fingerprint(source)? != fingerprint {
        return Err(changed());
    }
    let written = files::assert_loadable(&stage.0, None)?;
    let bound = written.identities.iter().all(|identity| !identity.bundle.is_empty());
    ensure!(written.identities.len() == plans.len() && bound, t!("arknights.errors.invalidManifest"));
    let (output, destination) = (stage.0.join("resources"), source.join("resources"));
    if destination.exists() || !written.resources.iter().all(|file| files::inside(&file.path, &output)) {
        return Err(changed());
    }
    if let Some(folder) = original.parent() {
        fs::create_dir_all(folder)?;
    }
    let owner = store::owner(source);
    let (mut saved, mut moved) = (false, false);
    let stored = store::transaction(|| {
        files::store_bindings(&stage.0, source)?;
        let conversion = json!({
            "schemaVersion": 1, "kind": "bundle", "plans": plans, "warnings": result["warnings"],
            "sourceSha256": fingerprint, "original": kept.to_string_lossy(),
        });
        store::set_json(&owner, "conversion", &conversion)?;
        files::rename_directory(&raw.path, &original)?;
        saved = true;
        files::rename_directory(&output, &destination)?;
        moved = true;
        files::assert_loadable(source, None)
    });
    if let Err(error) = stored {
        if moved {
            files::rename_directory(&destination, &output)?;
        }
        if saved {
            files::rename_directory(&original, &raw.path)?;
        }
        return Err(error);
    }
    Ok(Converted::Done { unmatched: all.iter().filter(|plan| plan["matched"] != true).count() })
}

/// A folder that is gone at the end, whatever happened.
pub(super) struct Stage(pub PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
