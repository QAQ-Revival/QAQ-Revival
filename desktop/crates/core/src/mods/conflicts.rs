//! Enabled Mods of one character that replace the same thing.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

use super::ini_files::{self, Script};
use crate::{
    characters::{directories, inventory::ModFolder},
    games::{definitions::DISABLED_PREFIX, pak::files as pak_files, settings},
    prelude::*,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Conflict {
    /// The buffer hash both replace, or `pak:` and the asset's id.
    pub hash: String,
    pub mods: Vec<String>,
    /// How many Unreal assets the same packages share.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<usize>,
}

/// The conflicts of one character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterConflicts {
    pub character_name: String,
    pub conflicts: Vec<Conflict>,
}

/// Marks an asset among the replaced things; everything else is a buffer hash.
const PAK_ASSET: &str = "pak:";

struct Cached {
    signature: Vec<(String, Option<SystemTime>)>,
    conflicts: Vec<Conflict>,
}

fn cache() -> MutexGuard<'static, HashMap<PathBuf, Cached>> {
    static CACHE: LazyLock<Mutex<HashMap<PathBuf, Cached>>> = LazyLock::new(Default::default);
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forgets what was found for a character, or for all of them.
pub fn clear_conflict_cache(character_name: Option<&str>, game_id: &str) {
    match character_name {
        None => cache().clear(),
        Some(name) => {
            if let Some(folder) = directories::resolve_character_path(name, game_id) {
                cache().remove(&folder);
            }
        }
    }
}

/// The hashes a script replaces buffers by.
fn script_hashes(script: &Script) -> Vec<String> {
    let Ok(text) = ini_files::read_script(script) else { return Vec::new() };
    text.lines()
        .filter_map(|line| {
            let (field, value) = line.trim().split_once('=')?;
            let value = value.trim_start();
            let end = value.find(|digit: char| !digit.is_ascii_hexdigit()).unwrap_or(value.len());
            (field.trim_end().eq_ignore_ascii_case("hash") && end > 0).then(|| value[..end].to_ascii_lowercase())
        })
        .collect()
}

/// Everything a Mod replaces: scripts name buffers, Unreal packages assets.
fn replaced(mod_dir: &Path) -> Result<Vec<String>> {
    let mut found: Vec<String> = ini_files::mod_scripts(mod_dir)?.iter().flat_map(script_hashes).collect();
    found.extend(pak_files::assets(mod_dir).into_iter().map(|id| format!("{PAK_ASSET}{id}")));
    Ok(found)
}

fn mod_folders(character_dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut folders = Vec::new();
    for entry in std::fs::read_dir(character_dir).with_context(|| character_dir.display().to_string())? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            folders.push((entry.file_name().to_string_lossy().into_owned(), entry.path()));
        }
    }
    Ok(folders)
}

/// The page has already listed the primary loader's folders. Only those and the pending
/// choices among them participate, never a companion loader's Mods.
pub(super) fn from_listing(character_dir: &Path, folders: &[ModFolder], selected: &[String]) -> Result<Vec<Conflict>> {
    let participating = folders.iter().filter(|folder| folder.enabled || selected.contains(&folder.mod_name));
    let involved = participating.map(|folder| (folder.name.clone(), folder.path.clone())).collect::<Vec<_>>();
    if involved.len() < 2 {
        return Ok(Vec::new());
    }
    if selected.is_empty() { enabled_conflicts(character_dir, involved) } else { compare(involved) }
}

/// The conflicts between the enabled Mods in a character's folder.
pub fn detect_conflicts(character_dir: &Path) -> Result<Vec<Conflict>> {
    let mut enabled = mod_folders(character_dir)?;
    enabled.retain(|(name, _)| !name.starts_with(DISABLED_PREFIX));
    enabled_conflicts(character_dir, enabled)
}

fn enabled_conflicts(character_dir: &Path, enabled: Vec<(String, PathBuf)>) -> Result<Vec<Conflict>> {
    // A Mod's folder changes its time when a script directly inside it is replaced.
    let mut signature: Vec<_> = enabled
        .iter()
        .map(|(name, path)| (name.clone(), path.metadata().and_then(|data| data.modified()).ok()))
        .collect();
    signature.sort();
    if let Some(cached) = cache().get(character_dir)
        && cached.signature == signature
    {
        return Ok(cached.conflicts.clone());
    }
    let conflicts = compare(enabled)?;
    cache().insert(character_dir.to_owned(), Cached { signature, conflicts: conflicts.clone() });
    Ok(conflicts)
}

/// Like [`detect_conflicts`], as if `selected` were enabled too.
pub fn detect_conflicts_with(character_dir: &Path, selected: &[String]) -> Result<Vec<Conflict>> {
    let mut folders = mod_folders(character_dir)?;
    folders.retain(|(name, _)| match name.strip_prefix(DISABLED_PREFIX) {
        Some(name) => selected.iter().any(|selected| selected == name),
        None => true,
    });
    compare(folders)
}

fn compare(folders: Vec<(String, PathBuf)>) -> Result<Vec<Conflict>> {
    let readers: Vec<_> = folders.iter().map(|(_, path)| || replaced(path)).collect();
    let mut order: Vec<String> = Vec::new();
    let mut owners: HashMap<String, Vec<&str>> = HashMap::new();
    for ((name, _), replaced) in folders.iter().zip(task::parallel(readers, 8)) {
        let name = name.strip_prefix(DISABLED_PREFIX).unwrap_or(name);
        for hash in replaced? {
            let mods = owners.entry(hash).or_insert_with_key(|hash| {
                order.push(hash.clone());
                Vec::new()
            });
            if !mods.contains(&name) {
                mods.push(name);
            }
        }
    }
    let mut conflicts: Vec<Conflict> = Vec::new();
    // Two outfits of one character share dozens of assets. That is one conflict to decide on, with a count.
    let mut packages: HashMap<Vec<&str>, usize> = HashMap::new();
    for hash in order {
        let Some(mods) = owners.remove(&hash).filter(|mods| mods.len() > 1) else { continue };
        let names = mods.iter().map(|name| (*name).to_owned()).collect();
        if !hash.starts_with(PAK_ASSET) {
            conflicts.push(Conflict { hash, mods: names, ..Default::default() });
        } else if let Some(place) = packages.get(&mods) {
            conflicts[*place].assets = conflicts[*place].assets.map(|count| count + 1);
        } else {
            packages.insert(mods, conflicts.len());
            conflicts.push(Conflict { hash, mods: names, assets: Some(1), ..Default::default() });
        }
    }
    Ok(conflicts)
}

/// The conflicts of one character of the current game, or of every character that has some.
pub fn detect_mod_conflicts(character_name: Option<&str>) -> Result<Vec<CharacterConflicts>> {
    let game_id = settings::active_game_id();
    let Some(mods_path) = settings::mods_path(&game_id).filter(|folder| folder.exists()) else {
        return Ok(Vec::new());
    };
    if let Some(name) = character_name {
        let Some(entry) = directories::resolve_character_folder(name, &game_id) else { return Ok(Vec::new()) };
        let conflicts = detect_conflicts(&entry.root)?;
        return Ok(vec![CharacterConflicts { character_name: entry.display_name, conflicts }]);
    }
    let mut found = Vec::new();
    for entry in directories::list_character_directories(&mods_path, &game_id) {
        let conflicts = detect_conflicts(&entry.root)?;
        if !conflicts.is_empty() {
            found.push(CharacterConflicts { character_name: entry.display_name, conflicts });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mods_with_a_hash_in_common_conflict_once_they_are_enabled_or_selected() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let file = folder.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        write("A/mod.ini", "[TextureOverrideBody]\nhash = ABCD1234 ; body\nhash=11112222\n; hash = 99999999\n");
        write("B/sub/b.ini", "[TextureOverrideBody]\n  Hash = abcd1234\n");
        write("DISABLED_C/c.ini", "hash = 11112222\nhash = 99999999");
        let conflicts = detect_conflicts(folder.path()).unwrap();
        assert_eq!(conflicts, [Conflict { hash: "abcd1234".into(), mods: vec!["A".into(), "B".into()], ..Default::default() }]);
        let with = detect_conflicts_with(folder.path(), &["C".into()]).unwrap();
        let listed = crate::characters::inventory::read_listing(folder.path()).unwrap().mods;
        assert_eq!(from_listing(folder.path(), &listed, &[]).unwrap(), conflicts);
        assert_eq!(from_listing(folder.path(), &listed, &["C".into()]).unwrap(), with);
        assert_eq!(with.iter().map(|item| (item.hash.as_str(), item.mods.join("/"))).collect::<Vec<_>>(), [
            ("abcd1234", "A/B".to_owned()),
            ("11112222", "A/C".to_owned()),
        ]);
        fs::rename(folder.path().join("B"), folder.path().join("DISABLED_B")).unwrap();
        assert_eq!(detect_conflicts(folder.path()).unwrap(), []);
    }
}
