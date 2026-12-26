//! The page of an archive that the Electron manager downloaded from the QAQM catalog.
//!
//! Such archives are still in the download folders of users. Their page is in the Mod store, or it
//! follows from the cached catalog, `mod-market-cache*.json`, whose entries name their archive.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use super::{
    downloads::{resume_path, safe_file_name},
    lenient::as_text,
    settings,
};
use crate::{
    games::settings::{active_game_id, market_game_id},
    json_store,
    mods::{
        source_links::{file_stamp, public_page},
        store,
    },
    prelude::*,
    support::hash,
};

const FIELD: &str = "download-source";

/// The page a file was downloaded from, for as long as it is the same file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Remembered {
    stamp: String,
    /// Empty when two downloads of different pages led to the same file.
    page: String,
}

/// The owner of a file's entry in the Mod store. Only files directly in the download folder have one.
fn owner(file: &Path) -> Option<String> {
    let folder = file.parent().filter(|_| file.is_absolute())?;
    paths::same(folder, settings::cache_dir()).then(|| format!("market/{}", hash::sha256(paths::comparable(file))))
}

fn catalog_file(game_id: &str) -> PathBuf {
    let name = match game_id {
        "endfield" => "mod-market-cache.json".to_owned(),
        _ => format!("mod-market-cache-{game_id}.json"),
    };
    paths::profile_dir().join(name)
}

/// The page of every archive in the catalog, by the path the downloader gave it. Nothing where two
/// entries lead to the same file.
fn read_pages(catalog: &Path, folder: &Path, game_id: &str) -> Result<HashMap<String, Option<String>>> {
    let cache: Value = json_store::read(catalog)?;
    let mut pages = HashMap::new();
    // What only an account may see does not name pages for everyone.
    let scope = cache["authScope"].as_str().unwrap_or_default();
    let access = &cache["marketAccess"];
    if access["controlled"] == true || access["allowed"] == false || !["", "anonymous"].contains(&scope) {
        return Ok(pages);
    }
    for entry in cache["mods"].as_array().into_iter().flatten() {
        let of_game = as_text(&entry["gameId"]);
        if !of_game.is_empty() && of_game != game_id {
            continue;
        }
        let download = [&entry["download"], &entry["directInstall"], entry].into_iter().find(|item| item.is_object());
        let text = |item: &Value, name: &str| Some(as_text(&item[name])).filter(|text| !text.is_empty());
        let download = download.unwrap_or(entry);
        let name = text(download, "fileName").or_else(|| text(entry, "fileName"));
        let identity =
            text(download, "sha256").or_else(|| text(download, "objectKey")).or_else(|| text(entry, "id"));
        let (Some(name), Some(identity)) = (name, identity) else { continue };
        let path = paths::comparable(resume_path(folder, &safe_file_name(&name), &identity));
        let addresses = ["sourceUrl", "sourcePageUrl", "postUrl", "originalUrl"];
        let page = addresses.iter().find_map(|field| public_page(entry[field].as_str()?, None));
        pages.entry(path).and_modify(|known| *known = None).or_insert(page);
    }
    Ok(pages)
}

/// The last catalog read, with what it was read for.
struct Known {
    key: (PathBuf, PathBuf, String),
    pages: HashMap<String, Option<String>>,
}

fn catalog_page(file: &Path) -> Option<String> {
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    if !pattern!(r"(?i)^[a-f0-9]{16}-.+\.(?:zip|rar|7z|mp4|bem)$").is_match(&file.file_name()?.to_string_lossy()) {
        return None;
    }
    let game_id = market_game_id(&active_game_id());
    let (catalog, folder) = (catalog_file(&game_id), file.parent()?);
    let key = (catalog.clone(), folder.to_owned(), file_stamp(&catalog)?);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if known.as_ref().is_none_or(|known| known.key != key) {
        let pages = read_pages(&catalog, folder, &game_id).ok()?;
        *known = Some(Known { key, pages });
    }
    known.as_ref()?.pages.get(&paths::comparable(file))?.clone()
}

/// The page of a file in the download folder, if it is one of those archives.
pub fn source_url_for(file: &Path) -> Option<String> {
    let (owner, stamp) = (owner(file)?, file_stamp(file)?);
    match store::json::<Remembered>(&owner, FIELD) {
        Some(known) if known.stamp == stamp => public_page(&known.page, None),
        Some(_) => None,
        None => catalog_page(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_gets_its_page_only_from_the_one_public_entry_that_names_it() {
        let folder = tempfile::tempdir().unwrap();
        let (catalog, cache) = (folder.path().join("catalog.json"), folder.path().join("downloads"));
        let page = "https://gamebanana.com/mods/42";
        let entry = json!({
            "id": 17, "fileName": "Mod.zip", "sourceUrl": format!("{page}?ticket=private"),
            "downloadUrl": "https://mega.nz/file/AbcdEF12#private"
        });
        let other = json!({ "id": 17, "fileName": "Mod.zip", "sourceUrl": "https://gamebanana.com/mods/44" });
        let file = paths::comparable(resume_path(&cache, "Mod.zip", "17"));
        let read = |content: Value| {
            json_store::write(&catalog, &content).unwrap();
            read_pages(&catalog, &cache, "endfield").unwrap().get(&file).cloned().flatten()
        };
        assert_eq!(read(json!({ "mods": [entry] })).as_deref(), Some(page));
        assert_eq!(read(json!({ "mods": [entry, other] })), None);
        assert_eq!(read(json!({ "mods": [entry], "authScope": "token:fixture" })), None);
        assert_eq!(read(json!({ "mods": [entry], "marketAccess": { "controlled": true, "allowed": false } })), None);
        assert_eq!(read(json!({ "mods": [{ "id": 17, "fileName": "Mod.zip", "gameId": "zzz", "sourceUrl": page }] })), None);
    }
}
