//! Presets, pins, marks and dates name a Mod by its character and folder. When a library is
//! brought into the layout by part, or a version is renamed, they follow: a package becomes the
//! versions made of it. Running it again changes nothing, as the older names are gone from the
//! lists then.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use super::{
    GAME,
    layout::ModName,
    migration::{self, Package, PackageVersion},
    resource_groups::{bundle_of, merged_key, selection_key},
    upkeep::Moved,
};
use crate::{
    characters::catalog,
    config::Config,
    json_store,
    prelude::*,
    support::collate,
};

/// The modification dates of Arknights Mods in `modAddedAt`.
const DATES: &str = "game:arknights";
const APPROVALS: &str = "arknightsConflictApprovals";

fn presets_file() -> PathBuf {
    paths::profile_dir().join("presets.json")
}

/// The Mods the in-game window switched off for a moment.
fn pauses_file() -> PathBuf {
    paths::profile_dir().join("overlay-quick-restore.json")
}

fn read(file: &Path) -> Value {
    if file.exists() { json_store::read(file).unwrap_or(Value::Null) } else { Value::Null }
}

fn canonical(name: &str) -> String {
    catalog::mapping_entry(name, GAME).map_or_else(|| name.to_owned(), |entry| entry.display_name)
}

/// Folders are the same whatever the case of their letters.
fn lookup_name(character_name: &str, mod_name: &str) -> String {
    format!("{}/{mod_name}", canonical(character_name)).to_lowercase()
}

/// The versions an entry of a preset stands for: all of the package's, or the parts it had chosen.
fn chosen<'a>(versions: &'a [PackageVersion], keys: Option<&[String]>) -> Vec<&'a PackageVersion> {
    let Some(keys) = keys else { return versions.iter().collect() };
    let wanted: HashSet<_> = keys.iter().filter_map(|key| selection_key(key)).collect();
    let has = |key: Option<String>| key.is_some_and(|key| wanted.contains(&key));
    let is_chosen = |version: &&PackageVersion| {
        wanted.contains(&version.key) || has(merged_key(&version.key)) || has(bundle_of(&version.key))
    };
    versions.iter().filter(is_chosen).collect()
}

struct Converter<'a>(HashMap<String, &'a Package>);

impl<'a> Converter<'a> {
    fn new(packages: &'a [Package]) -> Self {
        let name = |package: &Package| lookup_name(&package.name.character_name, &package.name.mod_name);
        Self(packages.iter().map(|package| (name(package), package)).collect())
    }

    fn find(&self, character_name: &str, mod_name: &str) -> Option<&'a Package> {
        self.0.get(&lookup_name(character_name, mod_name)).copied()
    }

    /// A list of Mods as presets keep them. Of two packages on one part the later one by name was
    /// what the game showed.
    fn mods(&self, list: &mut Value) {
        let Some(mods) = list.as_array() else { return };
        let (mut known, mut rest) = (Vec::new(), Vec::new());
        for entry in mods {
            let text = |names: [&str; 2]| names.iter().find_map(|name| entry[*name].as_str().filter(|text| !text.is_empty()));
            let package = match (text(["characterName", "character"]), text(["modName", "mod"])) {
                (Some(character), Some(name)) if entry["enabled"] != false => self.find(character, name),
                _ => None,
            };
            match (package, entry.as_object()) {
                (Some(package), Some(fields)) => known.push((package, fields)),
                _ => rest.push(entry.clone()),
            }
        }
        if known.is_empty() {
            return;
        }
        known.sort_by(|a, b| collate::compare(&a.0.name.id(), &b.0.name.id()));
        let mut parts: IndexMap<&str, Value> = IndexMap::new();
        for (package, fields) in known {
            let keys: Option<Vec<String>> = match fields.get("bundleKeys") {
                Some(keys) => serde_json::from_value(keys.clone()).ok(),
                None => package.selection.clone(),
            };
            for version in chosen(&package.versions, keys.as_deref()) {
                let mut fields = fields.clone();
                for name in ["bundleKeys", "character", "mod"] {
                    fields.shift_remove(name);
                }
                fields.insert("characterName".into(), version.name.character_name.as_str().into());
                fields.insert("modName".into(), version.name.mod_name.as_str().into());
                parts.insert(&version.key, fields.into());
            }
        }
        *list = rest.into_iter().chain(parts.into_values()).collect();
    }
}

/// Lets the lists follow a library that was brought over. The first time they are kept as they
/// were, for going back.
pub fn convert(packages: &[Package], root: &Path) -> Result<()> {
    if packages.is_empty() {
        return Ok(());
    }
    let before = config::read(|config| {
        json!({
            "pinnedMods": config.value("pinnedMods"), "modOrders": config.value("modOrders"),
            "marked": config.value("markedMods")[GAME], "dates": config.value("modAddedAt")[DATES],
            "approvals": config.value(APPROVALS),
        })
    });
    let kept = json!({
        "presets": read(&presets_file())["presetsByGame"][GAME],
        "pauses": read(&pauses_file())["games"][GAME],
        "config": before,
    });
    migration::keep_settings(root, &kept)?;
    apply(packages, |config| config.unset(APPROVALS))
}

/// Lets the lists follow versions that were renamed or moved.
pub fn follow(moves: &[Moved]) -> Result<()> {
    if moves.is_empty() {
        return Ok(());
    }
    let package = |Moved { from, to }: &Moved| Package {
        name: from.clone(),
        versions: vec![PackageVersion { name: to.clone(), key: to.id(), path: PathBuf::new() }],
        selection: None,
    };
    apply(&moves.iter().map(package).collect::<Vec<_>>(), |_| {})
}

fn apply(packages: &[Package], change: impl FnOnce(&mut Config)) -> Result<()> {
    let converter = Converter::new(packages);
    let (presets_file, pauses_file) = (presets_file(), pauses_file());
    let mut presets = read(&presets_file);
    let own = presets.pointer_mut("/presetsByGame/arknights/presets").and_then(Value::as_array_mut);
    if let Some(own) = own {
        own.iter_mut().filter_map(|preset| preset.get_mut("mods")).for_each(|mods| converter.mods(mods));
        json_store::write_pretty(&presets_file, &presets)?;
    }
    let mut pauses = read(&pauses_file);
    if let Some(paused) = pauses.pointer_mut("/games/arknights").filter(|paused| paused.is_object()) {
        if let Some(all) = paused.pointer_mut("/all/mods") {
            converter.mods(all);
        }
        let characters = paused.get_mut("characters").and_then(Value::as_object_mut);
        for mods in characters.into_iter().flat_map(Map::values_mut).filter_map(|entry| entry.get_mut("mods")) {
            converter.mods(mods);
        }
        json_store::write_pretty(&pauses_file, &pauses)?;
    }
    config::update(|config| {
        for field in ["pinnedMods", "modOrders"] {
            rename_in_lists(config.0.get_mut(field), &converter);
        }
        rename_marks(config.0.get_mut("markedMods").and_then(|marks| marks.get_mut(GAME)), packages, &converter);
        if let Some(Value::Object(dates)) = config.0.get_mut("modAddedAt").and_then(|dates| dates.get_mut(DATES)) {
            move_dates(dates, packages);
        }
        change(config);
        Ok(())
    })
}

/// Lists of Mod names by character.
fn rename_in_lists(lists: Option<&mut Value>, converter: &Converter<'_>) {
    for (character, list) in lists.and_then(Value::as_object_mut).into_iter().flatten() {
        let Some(names) = list.as_array() else { continue };
        let find = |name: &Value| converter.find(character, name.as_str()?);
        if !names.iter().any(|name| find(name).is_some()) {
            continue;
        }
        let own = canonical(character);
        let mut renamed: Vec<Value> = Vec::new();
        for name in names {
            let next = match find(name) {
                // Versions filed under another character, such as a portrait of it, are listed there.
                Some(package) => {
                    let here = package.versions.iter().filter(|version| canonical(&version.name.character_name) == own);
                    here.map(|version| Value::from(version.name.mod_name.as_str())).collect()
                }
                None => vec![name.clone()],
            };
            renamed.extend(next.into_iter().filter(|name| !renamed.contains(name)).collect::<Vec<_>>());
        }
        *list = renamed.into();
    }
}

/// Marked Mods: an entry with the Mod's name and folder, by character and Mod name.
fn rename_marks(marks: Option<&mut Value>, packages: &[Package], converter: &Converter<'_>) {
    let Some(marks) = marks.and_then(Value::as_object_mut) else { return };
    if packages.is_empty() {
        return;
    }
    let mut taken = Vec::new();
    for (character, mods) in marks.iter_mut() {
        let Some(mods) = mods.as_object_mut() else { continue };
        let known: Vec<_> = mods.keys().filter_map(|name| Some((name.clone(), converter.find(character, name)?))).collect();
        for (name, package) in known {
            taken.extend(mods.shift_remove(&name).map(|entry| (package, entry)));
        }
    }
    for (package, entry) in taken {
        for PackageVersion { name: ModName { character_name, mod_name }, path, .. } in &package.versions {
            let mut entry = entry.clone();
            let path = path.to_string_lossy();
            entry["name"] = mod_name.as_str().into();
            entry["characterName"] = character_name.as_str().into();
            entry["path"] = path.as_ref().into();
            entry["originalPath"] = path.as_ref().into();
            let own = marks.entry(character_name).or_insert_with(|| json!({}));
            own[mod_name] = entry;
        }
    }
}

/// When each Mod was added, by `character/Mod`.
fn move_dates(dates: &mut Map<String, Value>, packages: &[Package]) {
    let id = |name: &ModName| format!("{}/{}", canonical(&name.character_name), name.mod_name);
    for package in packages {
        let former = id(&package.name);
        let Some(date) = dates.get(&former).filter(|date| date.is_number()).cloned() else { continue };
        dates.shift_remove(&former);
        for version in &package.versions {
            dates.insert(id(&version.name), date.clone());
        }
    }
}

/// Puts the lists back as they were before the first conversion.
pub fn restore(root: &Path) -> Result<()> {
    let Some(saved) = migration::saved_settings(root) else { return Ok(()) };
    let file = presets_file();
    let mut presets = read(&file);
    if presets["presetsByGame"].is_object() && !saved["presets"].is_null() {
        presets["presetsByGame"][GAME] = saved["presets"].clone();
        json_store::write_pretty(&file, &presets)?;
    }
    config::update(|config| {
        let kept = |name: &str| Some(&saved["config"][name]).filter(|value| !value.is_null()).cloned();
        for (field, key) in [("pinnedMods", "pinnedMods"), ("modOrders", "modOrders"), (APPROVALS, "approvals")] {
            if let Some(value) = kept(key) {
                config.set(field, value);
            }
        }
        for (field, game, key) in [("markedMods", GAME, "marked"), ("modAddedAt", DATES, "dates")] {
            if let Some(value) = kept(key) {
                let mut all = config.value(field).as_object().cloned().unwrap_or_default();
                all.insert(game.into(), value);
                config.set(field, all);
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_names_the_versions_a_package_became() {
        let bundle = "skinpack/char_377_gdglow.ab";
        let key = |kind: &str| format!("{bundle}::{kind}::char_377_gdglow_summer#12");
        let package = |letter: &str, selection| Package {
            name: ModName::new("澄闪", format!("夏卉（{letter}版）")),
            versions: ["illustration", "battle"]
                .map(|kind| PackageVersion {
                    name: ModName::new("澄闪", format!("{kind}›{letter}版")),
                    key: key(kind),
                    path: PathBuf::new(),
                })
                .to_vec(),
            selection,
        };
        let packages = [package("A", None), package("B", Some(vec![key("illustration")]))];
        let converter = Converter::new(&packages);
        let entry = |letter: &str| json!({ "characterName": "澄闪", "modName": format!("夏卉（{letter}版）"), "enabled": true });
        let names = |mut list: Value| {
            converter.mods(&mut list);
            let list = list.as_array().unwrap().clone();
            list.iter().map(|entry| entry["modName"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        // The later package by name wins the part both have.
        assert_eq!(names(json!([entry("B"), entry("A")])), ["illustration›B版", "battle›A版"]);
        // A preset can have chosen other parts than the library had on.
        let mut battle = entry("B");
        battle["bundleKeys"] = json!([key("battle")]);
        assert_eq!(names(json!([entry("A"), battle])), ["illustration›A版", "battle›B版"]);
        let mut whole = entry("B");
        whole["bundleKeys"] = json!([bundle]);
        assert_eq!(names(json!([whole])), ["illustration›B版", "battle›B版"]);
        let other = json!([{ "characterName": "别人", "modName": "x", "bundleKeys": null }]);
        assert_eq!(names(other), ["x"]);

        let mut lists = json!({ "澄闪": ["其他", "夏卉（A版）"], "别人": ["夏卉（A版）"] });
        rename_in_lists(Some(&mut lists), &converter);
        assert_eq!(lists, json!({ "澄闪": ["其他", "illustration›A版", "battle›A版"], "别人": ["夏卉（A版）"] }));
        let mut marks = json!({ "澄闪": { "夏卉（A版）": { "note": 1 } } });
        rename_marks(Some(&mut marks), &packages, &converter);
        assert_eq!(marks["澄闪"]["battle›A版"]["name"], "battle›A版");
        assert_eq!(marks["澄闪"]["illustration›A版"]["note"], 1);
        assert_eq!(marks["澄闪"].as_object().unwrap().len(), 2);
    }
}
