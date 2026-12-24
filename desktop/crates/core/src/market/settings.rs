//! Where downloads are kept, `market-download-settings.json`.

use crate::{
    dialogs::{self, PickOptions},
    json_store,
    prelude::*,
    system::windows::probe_writable_directory,
};

fn file() -> PathBuf {
    paths::profile_dir().join("market-download-settings.json")
}

/// The download folder and where it would be without a choice of the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSettings {
    pub cache_dir: PathBuf,
    pub default_cache_dir: PathBuf,
    pub is_default: bool,
}

fn load() -> Map<String, Value> {
    if !file().exists() {
        return Map::new();
    }
    json_store::read(&file()).unwrap_or_else(|error| {
        warn!("download settings were not read: {error:#}");
        Map::new()
    })
}

fn save(settings: &Map<String, Value>) -> Result<()> {
    json_store::write_pretty(&file(), settings)
}

/// Every folder downloads may have been put into without a choice of the user.
pub fn default_cache_dirs() -> [PathBuf; 2] {
    // Next to the program; a development build keeps its downloads out of the repository's root.
    let base = match paths::repository() {
        Some(repository) => repository.join("desktop/target"),
        None => paths::install_dir().to_path_buf(),
    };
    ["QAQR_DownloadCache", "QAQM_DownloadCache"].map(|name| base.join(name))
}

pub fn default_cache_dir() -> PathBuf {
    let [current, legacy] = default_cache_dirs();
    if !current.exists() && legacy.exists() { legacy } else { current }
}

/// The folder downloads go to. A chosen folder inside a Mod library is ignored: the loader would
/// read what is unpacked there.
pub fn cache_dir() -> PathBuf {
    let settings = load();
    let chosen = settings.get("cacheDir").and_then(Value::as_str).unwrap_or_default().trim();
    if chosen.is_empty() {
        return default_cache_dir();
    }
    let in_library = config::read(|config| {
        config.games().iter().any(|game| paths::is_inside(chosen, game.text("modFolderPath")))
    });
    if in_library || pattern!(r"(?i)(^|[\\/])Mods([\\/]|$)").is_match(chosen) {
        return default_cache_dir();
    }
    chosen.into()
}

/// The download folder, made if missing. Fails when it cannot be written to.
pub fn ensure_cache_dir() -> Result<PathBuf> {
    let folder = cache_dir();
    probe_writable_directory(&folder, &t!("backend.validation.downloadCacheDirectory"))?;
    Ok(folder)
}

pub fn read() -> DownloadSettings {
    let (cache_dir, default_cache_dir) = (cache_dir(), default_cache_dir());
    DownloadSettings { is_default: paths::same(&cache_dir, &default_cache_dir), cache_dir, default_cache_dir }
}

/// Asks for another folder. Nothing when the user closed the dialog.
pub fn select_cache_dir() -> Result<Option<DownloadSettings>> {
    let Some(folder) = dialogs::pick_folder(&PickOptions {
        title: t!("backend.market.downloads.chooseDownloadCache"),
        default_path: Some(cache_dir()),
        ..Default::default()
    }) else {
        return Ok(None);
    };
    probe_writable_directory(&folder, &t!("backend.validation.downloadCacheDirectory"))?;
    let mut settings = load();
    settings.insert("cacheDir".into(), folder.to_string_lossy().into());
    save(&settings)?;
    Ok(Some(read()))
}

pub fn reset_cache_dir() -> Result<DownloadSettings> {
    let mut settings = load();
    settings.shift_remove("cacheDir");
    save(&settings)?;
    Ok(read())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing::exclusive;

    #[test]
    fn a_chosen_folder_counts_unless_a_loader_would_read_it() {
        let _alone = exclusive();
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("library");
        config::update(|config| {
            config.set("games", json!([{ "id": "demo", "modFolderPath": library }]));
            Ok(())
        })
        .unwrap();
        for (chosen, used) in [("downloads", true), ("library/cache", false), ("Mods/cache", false)] {
            let chosen = paths::resolve(folder.path().join(chosen));
            save(&json!({ "cacheDir": chosen, "future": 1 }).as_object().unwrap().clone()).unwrap();
            assert_eq!(read().cache_dir == chosen, used, "{}", chosen.display());
        }
        assert!(reset_cache_dir().unwrap().is_default);
        assert_eq!(load(), *json!({ "future": 1 }).as_object().unwrap());
    }
}
