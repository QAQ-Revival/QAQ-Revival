//! The characters a game has, with every name each of them goes by.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, PoisonError, RwLock},
};

use super::{catalog_source, directories::CharacterEntry, fallbacks, skins};
use crate::prelude::*;

/// `character-config.json` of a game merged with the list from its online source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterConfig {
    pub default_characters: Vec<String>,
    /// By lower-case name.
    pub manual_mappings: HashMap<String, ManualMapping>,
    pub character_name_map: CharacterNameMap,
    /// Portrait URLs by display name.
    pub character_images: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManualMapping {
    pub display_name: String,
    pub canonical_en_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterNameMap {
    pub pairs: Vec<NamePair>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NamePair {
    pub zh: String,
    pub en: String,
    pub jasm_name: String,
    pub aliases: Vec<String>,
}

/// What the catalogue knows about a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingEntry {
    pub display_name: String,
    pub canonical_en_name: String,
    pub jasm_name: Option<String>,
    pub aliases: Vec<String>,
}

/// The folder of a game below `resources/games`.
pub fn resource_folder(game_id: &str) -> Option<&'static str> {
    catalog_source::resource_folder(game_id)
}

/// A game's configuration with its names indexed.
struct Catalog {
    config: Arc<CharacterConfig>,
    roster: HashSet<String>,
    pairs: Vec<MappingEntry>,
    by_display_name: HashMap<String, usize>,
    /// By English name, by the name of the older manager and by alias.
    by_other_name: HashMap<String, usize>,
}

impl Catalog {
    fn new(config: CharacterConfig) -> Self {
        let (mut by_display_name, mut by_other_name) = (HashMap::new(), HashMap::new());
        let mut pairs = Vec::new();
        for pair in &config.character_name_map.pairs {
            let [zh, en, jasm] = [&pair.zh, &pair.en, &pair.jasm_name].map(|name| name.trim().to_owned());
            if zh.is_empty() || en.is_empty() {
                continue;
            }
            let entry = MappingEntry {
                display_name: zh,
                canonical_en_name: en,
                jasm_name: Some(jasm).filter(|name| !name.is_empty()),
                aliases: pair
                    .aliases
                    .iter()
                    .map(|alias| alias.trim().to_owned())
                    .filter(|alias| !alias.is_empty())
                    .collect(),
            };
            by_display_name.insert(normalize_name(&entry.display_name), pairs.len());
            for name in
                [Some(&entry.canonical_en_name), entry.jasm_name.as_ref()].into_iter().flatten().chain(&entry.aliases)
            {
                by_other_name.insert(normalize_name(name), pairs.len());
            }
            pairs.push(entry);
        }
        let roster = config.default_characters.iter().cloned().collect();
        Self { config: Arc::new(config), roster, pairs, by_display_name, by_other_name }
    }

    fn find(&self, key: &str) -> Option<&MappingEntry> {
        let index = self.by_display_name.get(key).or_else(|| self.by_other_name.get(key))?;
        self.pairs.get(*index)
    }

    /// Adds what the pairs of the same character know to an entry.
    fn complete(&self, mut entry: MappingEntry) -> MappingEntry {
        fn names(entry: &MappingEntry) -> impl Iterator<Item = &String> {
            [&entry.display_name, &entry.canonical_en_name].into_iter().chain(&entry.jasm_name).chain(&entry.aliases)
        }
        let mut aliases = entry.aliases.clone();
        let mut jasm_name = entry.jasm_name.clone();
        for name in names(&entry) {
            let Some(pair) = self.find(&normalize_name(name)) else { continue };
            jasm_name = jasm_name.or_else(|| pair.jasm_name.clone());
            for alias in names(pair) {
                if !aliases.contains(alias) {
                    aliases.push(alias.clone());
                }
            }
        }
        entry.jasm_name = jasm_name;
        entry.aliases = aliases;
        entry
    }

    fn mapping_entry(&self, name: &str) -> Option<MappingEntry> {
        let key = normalize_name(name);
        let entry = match self.config.manual_mappings.get(&key) {
            _ if key.is_empty() => return None,
            Some(manual) => MappingEntry {
                display_name: manual.display_name.clone(),
                canonical_en_name: manual.canonical_en_name.clone(),
                jasm_name: None,
                aliases: Vec::new(),
            },
            None => self.find(&key)?.clone(),
        };
        Some(self.complete(entry))
    }
}

/// A bundled `character-config.json`; what it lacks comes from the fallbacks.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundledConfig {
    default_characters: Option<Vec<String>>,
    manual_mappings: Option<HashMap<String, ManualMapping>>,
    character_name_map: Option<CharacterNameMap>,
    character_images: Option<HashMap<String, String>>,
}

fn fallback_config(game_id: &str) -> CharacterConfig {
    let mapping = |(name, display_name, en): &(&str, &str, &str)| {
        ((*name).to_owned(), ManualMapping { display_name: (*display_name).into(), canonical_en_name: (*en).into() })
    };
    CharacterConfig {
        default_characters: fallbacks::default_characters(game_id).iter().map(|name| (*name).to_owned()).collect(),
        manual_mappings: fallbacks::manual_mappings(game_id).iter().map(mapping).collect(),
        ..Default::default()
    }
}

fn load(game_id: &str) -> CharacterConfig {
    let fallback = fallback_config(game_id);
    let Some(folder) = resource_folder(game_id) else { return fallback };
    let file = paths::resources_dir().join("games").join(folder).join("character-config.json");
    if !file.exists() {
        return fallback;
    }
    let bundled: BundledConfig = match crate::json_store::read(&file) {
        Ok(bundled) => bundled,
        Err(error) => {
            warn!("could not read the characters of {game_id}: {error:#}");
            return fallback;
        }
    };
    let roster = bundled
        .default_characters
        .map(|names| names.iter().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).collect());
    let config = CharacterConfig {
        default_characters: roster.unwrap_or(fallback.default_characters),
        manual_mappings: bundled.manual_mappings.unwrap_or(fallback.manual_mappings),
        character_name_map: bundled.character_name_map.unwrap_or_default(),
        character_images: bundled.character_images.unwrap_or_default(),
    };
    catalog_source::merge(game_id, config)
}

type Cache = Option<HashMap<String, Arc<Catalog>>>;
static CATALOGS: RwLock<Cache> = RwLock::new(None);

fn catalog(game_id: &str) -> Arc<Catalog> {
    let find = |cache: &Cache| cache.as_ref()?.get(game_id).cloned();
    if let Some(catalog) = find(&CATALOGS.read().unwrap_or_else(PoisonError::into_inner)) {
        return catalog;
    }
    // Loading holds the lock: a list read before an update must not be kept after it.
    let mut cache = CATALOGS.write().unwrap_or_else(PoisonError::into_inner);
    if let Some(catalog) = find(&cache) {
        return catalog;
    }
    let catalog = Arc::new(Catalog::new(load(game_id)));
    cache.get_or_insert_default().insert(game_id.to_owned(), catalog.clone());
    catalog
}

/// An online list changed: everything is read again.
pub(super) fn forget() {
    *CATALOGS.write().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The same `Arc` until an update of the list changes something.
pub fn character_config(game_id: &str) -> Arc<CharacterConfig> {
    catalog(game_id).config.clone()
}

pub fn default_characters(game_id: &str) -> Vec<String> {
    character_config(game_id).default_characters.clone()
}

/// An empty folder of some other game's roster. Known characters don't need those catalogues loaded.
pub(super) fn is_foreign_default(name: &str, game_id: &str) -> bool {
    !catalog(game_id).roster.contains(name)
        && fallbacks::GAMES.into_iter().any(|other| other != game_id && catalog(other).roster.contains(name))
}

/// The form names are compared in: trimmed and in lower case.
pub fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Looks a character up by any of its names.
pub fn mapping_entry(name: &str, game_id: &str) -> Option<MappingEntry> {
    catalog(game_id).mapping_entry(name)
}

/// The name the manager shows for a character, the given one when the catalogue does not know it.
pub fn display_name(name: &str, game_id: &str) -> String {
    mapping_entry(name, game_id).map_or_else(|| name.to_owned(), |entry| entry.display_name)
}

/// Every name of a character, the given one first. `known` adds the names of its folder.
pub fn alias_candidates(character_name: &str, game_id: &str, known: Option<&CharacterEntry>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    };
    add(character_name);
    add(&skins::catalog_identity(character_name, game_id));
    let mapping = mapping_entry(character_name, game_id);
    if let Some(entry) = &mapping {
        add(&entry.display_name);
        add(&entry.canonical_en_name);
        entry.jasm_name.iter().chain(&entry.aliases).for_each(|name| add(name));
    }
    if let Some(entry) = known {
        add(&entry.display_name);
        add(&entry.disk_name);
        entry.canonical_en_name.iter().for_each(|name| add(name));
    }
    if game_id == crate::games::arknights::GAME {
        let name = mapping.as_ref().map_or(character_name, |entry| &entry.display_name);
        crate::games::arknights::operators::extra(name).into_iter().flatten().for_each(|id| add(id));
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled(folder: &str) -> Catalog {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../runtime-resources/games")
            .join(folder)
            .join("character-config.json");
        let config: BundledConfig = crate::json_store::read(&file).unwrap();
        Catalog::new(CharacterConfig {
            default_characters: config.default_characters.unwrap(),
            manual_mappings: config.manual_mappings.unwrap(),
            character_name_map: config.character_name_map.unwrap(),
            character_images: config.character_images.unwrap(),
        })
    }

    #[test]
    fn names_lead_to_one_character_each_including_the_spellings_of_game_banana() {
        let expected = [
            ("silver-palace", "Captain Kaboom", "咯噔队长"),
            ("silver-palace", "Ashley", "厄什栗"),
            ("silver-palace", "Cynthia II", "馨西亚二世"),
            ("silver-palace", "女主", "雾宁"),
            ("azur-promilia", "Peng Peng", "芃芃"),
            ("azur-promilia", "Starborn (F)", "女主"),
            ("azur-promilia", "星临者（男）", "男主"),
            ("neverness-to-everness", "NPCs and Entities", "NPC"),
            ("neverness-to-everness", "Zero (F)", "女主"),
            ("neverness-to-everness", "尼察", "妮夏"),
        ];
        for (folder, name, character) in expected {
            assert_eq!(bundled(folder).mapping_entry(name).unwrap().display_name, character, "{name}");
        }
        for folder in ["silver-palace", "azur-promilia", "neverness-to-everness"] {
            let catalog = bundled(folder);
            for pair in &catalog.config.character_name_map.pairs {
                assert!(catalog.config.default_characters.contains(&pair.zh));
                assert!(catalog_source::image_url(&catalog.config.character_images[&pair.zh]).is_some());
                for name in [&pair.zh, &pair.en, &pair.jasm_name].into_iter().chain(&pair.aliases) {
                    assert_eq!(catalog.mapping_entry(name).unwrap().display_name, pair.zh, "{name}");
                }
            }
        }
    }

    #[test]
    fn every_bundled_list_can_be_read_and_a_manual_mapping_gains_the_names_of_its_pair() {
        for folder in ["arknights", "endfield", "genshin-impact", "honkai-star-rail", "wuwa", "zzz"] {
            assert!(bundled(folder).config.default_characters.len() > 30);
        }
        let entry = bundled("endfield").mapping_entry(" Chen Qianyu ").unwrap();
        assert_eq!((entry.display_name.as_str(), entry.canonical_en_name.as_str()), ("陈千语", "ChenQianyu"));
        assert!(entry.aliases.contains(&"陈千语".to_owned()));
    }
}
