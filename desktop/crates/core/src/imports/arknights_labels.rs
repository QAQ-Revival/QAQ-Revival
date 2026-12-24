//! Tags and notes our own converters once wrote into Arknights packages.

use std::fs;

use crate::{
    mods::{
        arknights_import_labels::{self as labels, BoundResource, Evidence, LabelRule},
        store,
    },
    prelude::*,
};

const LARGEST_DOCUMENT: u64 = 8 << 20;

/// The contents of a document of the package itself; links and unlikely sizes are not read.
fn read(payload: &Path, name: &str) -> Option<Vec<u8>> {
    let file = payload.join(name);
    let data = fs::symlink_metadata(&file).ok()?;
    if data.is_file() && data.len() <= LARGEST_DOCUMENT { fs::read(file).ok() } else { None }
}

fn document(payload: &Path, name: &str) -> Option<Value> {
    read(payload, name).map_or(Some(Value::Null), |bytes| serde_json::from_slice(&bytes).ok())
}

/// The rule that hides them for the package in `payload`, a private import folder. Nothing when
/// the package does not prove that a converter wrote them: an author's tags stay as they are.
pub fn import_rule(payload: &Path, destination: &Path) -> Option<LabelRule> {
    let tags = read(payload, "tags.json")?;
    let author: Value = serde_json::from_slice(&tags).ok()?;
    if !labels::known_batch(&author) {
        return None;
    }
    let manifest = document(payload, ".qaqr-resources.json")?;
    if manifest["schemaVersion"] != 1 {
        return None;
    }
    let resources = manifest["resources"].as_array()?;
    let resources = resources.iter().map(BoundResource::deserialize).collect::<std::result::Result<_, _>>().ok()?;
    // A name given to a new import can be the user's own. Only the conversion of an old library
    // knows the name a package was installed under, so names are left alone here.
    labels::decide(&Evidence {
        author,
        source_hash: &store::digest(&tags),
        name: &labels::folder_name(destination),
        source: document(payload, ".qaqr-source.json")?,
        ownership: document(payload, ".qaqr-import-owned.json")?,
        conversion: document(payload, ".qaqr-conversion.json")?,
        resources,
        ..Default::default()
    })
}
