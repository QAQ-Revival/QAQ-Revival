//! The game's own bundles by logical path, found the way the tools find them. Only ever read.
//!
//! Downloads come first unless they are from before the installed version, and each root names
//! its files, with their content marks, in its hot update list.

use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use regex::Regex;

use super::{files, resource_groups::logical_key, stat};
use crate::{prelude::*, support::collate};

const LIST: &str = "hot_update_list.json";

/// A bundle's file with what identifies its contents.
#[derive(Clone, Debug, PartialEq)]
pub struct BundleFile {
    pub path: PathBuf,
    pub size: u64,
    /// `mtimeMs` as Node gives it.
    pub modified: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateList {
    version_id: Value,
    ab_infos: Vec<BundleInfo>,
}

#[derive(Deserialize)]
struct BundleInfo {
    name: String,
}

struct Listing {
    version: String,
    /// Files below the root by logical path, in the order of the list.
    names: indexmap::IndexMap<String, String>,
}

/// What a root's list says. A root without a readable list holds its files under their plain
/// names.
fn listing(root: &Path) -> Option<Arc<Listing>> {
    type Known = HashMap<PathBuf, ((u64, u128), Option<Arc<Listing>>)>;
    static LISTINGS: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let file = root.join(LIST);
    let stat = fs::metadata(&file).ok()?;
    let modified = stat.modified().ok()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let stamp = (stat.len(), modified);
    let mut listings = LISTINGS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, value)) = listings.get(root).filter(|known| known.0 == stamp) {
        return value.clone();
    }
    let list: Option<UpdateList> = fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
    let value = list.map(|list| {
        let names = list.ab_infos.into_iter().filter_map(|info| Some((logical_key(&info.name)?, info.name)));
        let version = list.version_id.as_str().map_or_else(|| list.version_id.to_string(), str::to_owned);
        Arc::new(Listing { version, names: names.collect() })
    });
    if listings.len() > 8 {
        listings.clear();
    }
    listings.insert(root.to_owned(), (stamp, value.clone()));
    value
}

/// The folders bundles are loaded from, the preferred one first.
fn roots(game: &Path) -> Vec<PathBuf> {
    let data = game.with_file_name("Arknights_Data");
    let downloaded = data.join("PersistentData").join("Bundles");
    let installed = data.join("StreamingAssets").join("AB").join("Windows");
    match (listing(&downloaded), listing(&installed)) {
        (Some(old), Some(current)) if old.version < current.version => vec![installed],
        _ => vec![downloaded, installed],
    }
}

/// Only a positive listing can establish that an old binding needs a relocation check.
pub(super) fn unlisted(game: &Path, bundle: &str) -> bool {
    let Some(key) = logical_key(bundle) else { return false };
    let mut known = false;
    for root in roots(game) {
        if let Some(list) = listing(&root) {
            if list.names.contains_key(&key) {
                return false;
            }
            known |= !list.names.is_empty();
        } else if root.is_dir() {
            // The builder can still load a plain name from a root with no list.
            return false;
        }
    }
    known
}

/// The file the game loads for a logical bundle.
pub fn game_bundle(game: &Path, bundle: &str) -> Option<PathBuf> {
    let key = logical_key(bundle)?;
    roots(game).into_iter().find_map(|root| {
        let name = match listing(&root) {
            Some(list) => list.names.get(&key)?.clone(),
            None => key.clone(),
        };
        let file = root.join(name.replace('/', "\\"));
        let usable = files::inside(&file, &root) && files::assert_no_links(&file).is_ok() && file.is_file();
        usable.then_some(file)
    })
}

/// Every logical bundle the game lists below a folder, `arts/ui/namecardskin/`, in the order
/// people count. The empty prefix gives all of them, unsorted. Reads two list files, no folders.
pub fn game_bundles(game: &Path, prefix: &str) -> Vec<String> {
    static FOLDER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:[a-z0-9_]+(?:/[a-z0-9_]+)*/)?$").expect("a valid pattern"));
    if !FOLDER.is_match(prefix) {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for list in roots(game).iter().filter_map(|root| listing(root)) {
        found.extend(list.names.keys().filter(|key| key.starts_with(prefix) && seen.insert((*key).clone())).cloned());
    }
    if !prefix.is_empty() {
        found.sort_by(|left, right| collate::compare_numeric(left, right));
    }
    found
}

pub fn bundle_file(game: &Path, bundle: &str) -> Option<BundleFile> {
    if !game.exists() {
        return None;
    }
    let path = game_bundle(game, bundle)?;
    let stat = stat::read(&path).ok().flatten()?;
    Some(BundleFile { size: stat.size, modified: stat.modified_ms(), path })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, version: &str, names: &[&str]) {
        for name in names {
            fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            fs::write(folder.join(name), version).unwrap();
        }
        let infos: Vec<_> = std::iter::once("x.idx").chain(names.iter().copied()).map(|name| json!({ "name": name })).collect();
        fs::write(folder.join(LIST), json!({ "versionId": version, "abInfos": infos }).to_string()).unwrap();
    }

    #[test]
    fn a_bundle_is_the_file_the_current_list_names() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Arknights.exe");
        let downloaded = folder.path().join("Arknights_Data/PersistentData/Bundles");
        let installed = folder.path().join("Arknights_Data/StreamingAssets/AB/Windows");
        write(&installed, "26-11-22", &["avg/imgs/avg_img_1_0.aaaaaa.ab", "arts/ui/namecardskin/[uc]nc_a.ab"]);
        write(&downloaded, "26-12-16", &["avg/imgs/avg_img_1_0.bbbbbb.ab", "arts/ui/namecardskin/[uc]nc_b.cccccc.ab"]);
        fs::write(downloaded.join("avg/imgs/stale.ab"), "unlisted").unwrap();
        let find = |bundle| game_bundle(&game, bundle).map(|file| fs::canonicalize(file).unwrap());
        let real = |file: PathBuf| Some(fs::canonicalize(file).unwrap());
        assert_eq!(find("AVG/Imgs/avg_img_1_0.ab"), real(downloaded.join("avg/imgs/avg_img_1_0.bbbbbb.ab")));
        assert_eq!(find("arts/ui/namecardskin/[uc]nc_a.ab"), real(installed.join("arts/ui/namecardskin/[uc]nc_a.ab")));
        assert_eq!(find("avg/imgs/stale.ab"), None);
        assert_eq!(find("../avg/imgs/avg_img_1_0.ab"), None);
        let cards = ["arts/ui/namecardskin/[uc]nc_a.ab", "arts/ui/namecardskin/[uc]nc_b.ab"];
        assert_eq!(game_bundles(&game, "arts/ui/namecardskin/"), cards);
        assert!(game_bundles(&game, "../").is_empty());
        // Downloads from before the installed version are what the game replaces, not what it loads.
        write(&installed, "27-01-01", &["avg/imgs/avg_img_1_0.dddddd.ab"]);
        assert_eq!(find("avg/imgs/avg_img_1_0.ab"), real(installed.join("avg/imgs/avg_img_1_0.dddddd.ab")));
        assert_eq!(find("arts/ui/namecardskin/[uc]nc_b.ab"), None);
    }
}
