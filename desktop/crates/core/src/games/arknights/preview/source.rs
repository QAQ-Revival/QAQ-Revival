//! What a source is made of: the request the tools read it by, and the name of its results.

use super::*;
use crate::{
    games::arknights::{
        files::{self, ReadOptions, WalkOptions},
        resource_groups::loose_binding,
    },
    support::{collate, hash, js},
};

/// The version of the lists and files the tools write. Results of another one are not used.
/// 13 combines the coverage of independently compressed Spine pages.
const GENERATION: u32 = 13;

/// A source that was found, and the name of the folder its results are kept in.
#[derive(Clone, Debug)]
pub(super) struct Resolved {
    pub key: String,
    /// The fields of the request that say what to read.
    pub request: Map<String, Value>,
    pub character_name: String,
    /// The game bundle the source is, by its logical path.
    pub bundle: Option<String>,
}

impl Resolved {
    pub fn source(&self) -> Option<&str> {
        self.request.get("source")?.as_str()
    }
}

/// The name of a results folder. The Electron manager computes the same one.
pub(super) fn digest(parts: &[Value]) -> String {
    let mut all = vec![json!(GENERATION)];
    all.extend_from_slice(parts);
    hash::sha256(js::stringify(&all))[..24].to_owned()
}

/// A path as the requests and names have it.
pub(super) fn text(path: Option<&Path>) -> String {
    path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Reads what a Mod is made of. Its name changes with its files, not with its folder being
/// switched on or off.
pub(super) fn mod_source(folder: &Path, library: &Path, game: Option<&Path>, version: &str) -> Result<Resolved> {
    let is_mask = |name: &str| {
        let name = name.to_ascii_lowercase();
        ["[alpha].png", "[alphe].png", "_alpha.png"].iter().any(|mark| name.ends_with(mark))
    };
    // One listing of the folders serves both the name and the bindings.
    let (folder, library) = (&*paths::resolve(folder), &*paths::resolve(library));
    let walked = files::walk(folder, WalkOptions::default(), None)?;
    let read = files::read_bindings(folder, ReadOptions { listing: Some(&walked.listing), ..Default::default() })?;
    let root = format!("{}\\", folder.to_string_lossy().to_lowercase().trim_end_matches('\\'));
    let entry = |file: &str, bundle: &str, target: &str| {
        let file = file.strip_prefix(&root).unwrap_or(file).replace('\\', "/");
        json!({ "file": file, "bundle": bundle, "target": target })
    };
    let mut masked = walked.files.iter().any(|file| is_mask(&file.name));
    let mut bindings = Vec::with_capacity(read.bindings.len());
    for (file, binding) in read.bindings.iter() {
        masked |= is_mask(&binding.target);
        bindings.push(entry(file, &binding.bundle, &binding.target));
    }
    for file in walked.files.iter().filter(|file| read.bindings.get(&file.path).is_none()) {
        if let Some(binding) = loose_binding(&file.name) {
            bindings.push(entry(&file.path.to_string_lossy().to_lowercase(), &binding.bundle, &binding.target));
        }
    }
    let own = walked.files.iter().map(|file| (&file.relative, json!([file.relative, file.size, file.modified, file.changed])));
    let documents = read.manifests.iter().map(|file| (&file.relative, json!([file.relative, file.size, file.modified, file.changed])));
    let mut entries: Vec<_> = own.chain(documents).collect();
    entries.sort_by(|left, right| collate::compare(left.0, right.0));
    let mut entries: Vec<Value> = entries.into_iter().map(|(_, entry)| entry).collect();
    if masked {
        // Lists and pictures made before separate masks were combined with their pictures.
        entries.push(json!(["split-alpha-v2"]));
    }
    let place = folder.strip_prefix(library).unwrap_or(folder);
    let place: Vec<_> = place.components().map(|level| level.as_os_str().to_string_lossy()).collect();
    let place = place.iter().map(|level| files::strip_disabled(level)).collect::<Vec<_>>().join("/");
    let game = text(game);
    let key = digest(&[json!(place.to_lowercase()), json!(game.to_lowercase()), json!(version), json!(entries)]);
    let request = json!({ "source": folder, "gamePath": game, "bindings": bindings });
    let Value::Object(request) = request else { unreachable!() };
    Ok(Resolved { key, request, character_name: String::new(), bundle: None })
}
