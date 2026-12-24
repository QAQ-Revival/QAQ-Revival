//! The outfits of a game as a catalogue: checked, merged and kept in `character-skin-catalogs`.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex, PoisonError},
};

use percent_encoding::percent_decode_str;
use regex::Regex;
use serde::Deserializer;
use url::Url;

use super::{catalog::CharacterConfig, catalog_source::image_url, single_flight::SingleFlight, skin_sources, skins};
use crate::prelude::*;

fn lenient_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// `catalog.json` of a game. Fields this version does not use survive a merge.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SkinCatalog {
    pub schema_version: u32,
    pub game_id: String,
    pub characters: Vec<CatalogCharacter>,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogCharacter {
    #[serde(deserialize_with = "lenient_text")]
    pub name_zh: String,
    #[serde(deserialize_with = "lenient_text")]
    pub name_en: String,
    pub aliases: Vec<String>,
    pub skins: Vec<CatalogSkin>,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogSkin {
    pub id: String,
    /// `skin:` and the id. Mods are assigned by it, so it never changes once it was handed out.
    pub section_id: String,
    #[serde(deserialize_with = "lenient_text")]
    pub name_zh: String,
    #[serde(deserialize_with = "lenient_text")]
    pub name_en: String,
    pub aliases: Vec<String>,
    /// `image`, `sourceImageUrl`, `sourcePageUrl`, `type` and whatever else a source tells.
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

impl CatalogSkin {
    pub fn new(id: String, name_zh: &str, name_en: &str, details: Value) -> Self {
        Self {
            section_id: format!("skin:{id}"),
            id,
            name_zh: name_zh.to_owned(),
            name_en: name_en.to_owned(),
            aliases: unique([name_zh, name_en]),
            details: match details {
                Value::Object(details) => details,
                _ => Map::new(),
            },
        }
    }

    /// A text the source gave, empty without one.
    pub fn text(&self, field: &str) -> &str {
        self.details.get(field).and_then(Value::as_str).unwrap_or_default()
    }

    /// Where the picture comes from.
    pub fn image(&self) -> &str {
        match self.text("sourceImageUrl") {
            "" => self.text("image"),
            url => url,
        }
    }
}

impl SkinCatalog {
    fn skin_count(&self) -> usize {
        self.characters.iter().map(|character| character.skins.len()).sum()
    }
}

/// The form names of characters and outfits are compared in.
pub(super) fn key(value: &str) -> String {
    value.replace('_', " ").trim().to_lowercase()
}

pub(super) fn unique<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for value in values {
        if !value.is_empty() && !found.iter().any(|known| known == value) {
            found.push(value.to_owned());
        }
    }
    found
}

/// A page of a source, however its address is encoded.
fn page_key(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let path = percent_decode_str(url.path()).decode_utf8().ok()?;
    let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{}{port}{}", url.host_str()?, key(&path)))
}

fn validate(catalog: SkinCatalog, game_id: &str) -> Result<SkinCatalog> {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[a-z0-9][a-z0-9._-]{0,140}$").unwrap());
    let characters = &catalog.characters;
    ensure!(
        catalog.game_id == game_id && (1..=1000).contains(&characters.len()),
        t!("backend.characterSkinCatalog.invalidCatalog")
    );
    let mut ids = HashSet::new();
    for character in characters {
        ensure!(
            !character.name_zh.is_empty() || !character.name_en.is_empty(),
            t!("backend.characterSkinCatalog.invalidCharacter")
        );
        for skin in &character.skins {
            ensure!(
                ID.is_match(&skin.id)
                    && skin.section_id.strip_prefix("skin:") == Some(&skin.id)
                    && ids.insert(skin.id.as_str())
                    && !(skin.name_zh.is_empty() && skin.name_en.is_empty()),
                t!("backend.characterSkinCatalog.invalidOrDuplicateAppearance")
            );
            ensure!(image_url(skin.image()).is_some(), t!("backend.characterSkinCatalog.invalidImageUrl"));
        }
    }
    ensure!(ids.len() <= 4000, t!("backend.characterSkinCatalog.catalogTooLarge"));
    ensure!(!ids.is_empty(), t!("backend.characterSkinCatalog.emptyCatalog"));
    Ok(catalog)
}

/// The same outfit under another id: a source may renumber its pages.
fn is_same_skin(known: &CatalogSkin, skin: &CatalogSkin) -> bool {
    if known.id == skin.id {
        return true;
    }
    match (known.text("sourceFashionId"), skin.text("sourceFashionId")) {
        // Outfits of a data table have ids of their own and share the address of the table.
        ("", "") => {
            let page = page_key(skin.text("sourcePageUrl"));
            page.is_some() && page_key(known.text("sourcePageUrl")) == page
                || !skin.name_en.is_empty() && key(&known.name_en) == key(&skin.name_en)
                || !skin.name_zh.is_empty() && key(&known.name_zh) == key(&skin.name_zh)
        }
        (known, id) => known == id,
    }
}

/// Adds the outfits of `incoming` to `base`. Nothing is ever removed: source outages, renamed
/// pages and delisted outfits must not orphan the Mods assigned to them.
pub(super) fn merge_skin_catalog(mut base: SkinCatalog, incoming: &SkinCatalog) -> SkinCatalog {
    for next in &incoming.characters {
        let names: Vec<String> = [&next.name_zh, &next.name_en]
            .into_iter()
            .chain(&next.aliases)
            .map(|name| key(name))
            .filter(|name| !name.is_empty())
            .collect();
        let same = |left: &str, right: &str| !right.is_empty() && key(left) == key(right);
        let found = base
            .characters
            .iter()
            .position(|character| same(&character.name_zh, &next.name_zh))
            .or_else(|| base.characters.iter().position(|character| same(&character.name_en, &next.name_en)))
            .or_else(|| {
                let mut candidates = base.characters.iter().enumerate().filter(|(_, character)| {
                    let own = [&character.name_zh, &character.name_en].into_iter().chain(&character.aliases);
                    own.into_iter().any(|name| names.contains(&key(name)))
                });
                // Only an unambiguous alias counts.
                candidates.next().filter(|_| candidates.next().is_none()).map(|(index, _)| index)
            });
        let index = found.unwrap_or_else(|| {
            base.characters.push(CatalogCharacter { skins: Vec::new(), ..next.clone() });
            base.characters.len() - 1
        });
        let target = &mut base.characters[index];
        target.aliases =
            unique(target.aliases.iter().chain(&names).chain([&next.name_zh, &next.name_en]).map(String::as_str));
        for skin in &next.skins {
            let Some(known) = target.skins.iter_mut().find(|known| is_same_skin(known, skin)) else {
                target.skins.push(skin.clone());
                continue;
            };
            known.aliases = unique(
                known.aliases.iter().chain(&skin.aliases).chain([&known.name_zh, &known.name_en]).map(String::as_str),
            );
            known.details.extend(skin.details.clone());
            for (name, next) in [(&mut known.name_zh, &skin.name_zh), (&mut known.name_en, &skin.name_en)] {
                if !next.is_empty() {
                    name.clone_from(next);
                }
            }
        }
    }
    if let Some(source) = incoming.details.get("source") {
        base.details.insert("source".into(), source.clone());
    }
    base
}

/// `character-skin-catalogs/<game>.json`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedCatalog {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    game_id: String,
    #[serde(default)]
    checked_at: Value,
    catalog: SkinCatalog,
}

type FetchCatalog = dyn Fn(&str, &SkinCatalog, &CharacterConfig) -> Result<SkinCatalog> + Send + Sync;

struct Service {
    folder: PathBuf,
    fetch: Box<FetchCatalog>,
    /// Called when a refresh of a game succeeded.
    changed: fn(&str),
    loaded: Mutex<HashMap<String, Option<SkinCatalog>>>,
    running: SingleFlight<Result<skins::SkinRefresh, String>>,
}

fn is_supported(game_id: &str) -> bool {
    const SUPPORTED: [&str; 7] = [
        "arknights",
        "genshin-impact",
        "wuthering-waves",
        "zzz",
        "honkai-star-rail",
        "neverness-to-everness",
        "silver-palace",
    ];
    SUPPORTED.contains(&game_id)
}

impl Service {
    fn new(folder: PathBuf, fetch: Box<FetchCatalog>, changed: fn(&str)) -> Self {
        Self { folder, fetch, changed, loaded: Mutex::default(), running: SingleFlight::new() }
    }

    fn file(&self, game_id: &str) -> PathBuf {
        self.folder.join(format!("{game_id}.json"))
    }

    fn merge(&self, game_id: &str, base: SkinCatalog) -> SkinCatalog {
        if !is_supported(game_id) {
            return base;
        }
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let saved = loaded.entry(game_id.to_owned()).or_insert_with(|| {
            let saved: SavedCatalog = crate::json_store::read(&self.file(game_id)).ok()?;
            validate(saved.catalog, game_id).ok()
        });
        match saved {
            Some(saved) => merge_skin_catalog(base, saved),
            None => base,
        }
    }

    fn refresh(&self, game_id: &str, base: SkinCatalog, config: &CharacterConfig) -> Result<skins::SkinRefresh> {
        ensure!(is_supported(game_id), t!("backend.characterSkinCatalog.onlineCatalogUnavailable"));
        let update = || -> Result<skins::SkinRefresh> {
            let current = self.merge(game_id, base);
            let before = current.skin_count();
            let incoming = validate((self.fetch)(game_id, &current, config)?, game_id)?;
            let next = validate(merge_skin_catalog(current, &incoming), game_id)?;
            let count = next.skin_count();
            let saved = SavedCatalog {
                schema_version: 1,
                game_id: game_id.to_owned(),
                checked_at: chrono::Utc::now().timestamp_millis().into(),
                catalog: next,
            };
            crate::json_store::write(&self.file(game_id), &saved)?;
            self.loaded.lock().unwrap_or_else(PoisonError::into_inner).insert(game_id.to_owned(), Some(saved.catalog));
            (self.changed)(game_id);
            Ok(skins::SkinRefresh { added: count - before, count })
        };
        self.running
            .run(game_id, || update().map_err(|error| format!("{error:#}")))
            .map_err(|reason| Error::msg(t!("backend.characterSkinCatalog.updateFailed", reason = reason)))
    }
}

fn service() -> &'static Service {
    static SERVICE: LazyLock<Service> = LazyLock::new(|| {
        let folder = paths::profile_dir().join("character-skin-catalogs");
        Service::new(folder, Box::new(skin_sources::fetch_skin_catalog), skins::forget_catalog)
    });
    &SERVICE
}

/// The bundled catalogue with the saved online one on top.
pub(super) fn merge(game_id: &str, base: SkinCatalog) -> SkinCatalog {
    service().merge(game_id, base)
}

pub(super) fn refresh(game_id: &str, base: SkinCatalog, config: &CharacterConfig) -> Result<skins::SkinRefresh> {
    service().refresh(game_id, base, config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    };

    fn skin(id: &str, details: Value) -> CatalogSkin {
        let mut skin = CatalogSkin::new(id.into(), id, id, details);
        skin.details.entry("image").or_insert("https://static.wikia.nocookie.net/example/skin.png".into());
        skin
    }

    fn catalog(skins: Vec<CatalogSkin>) -> SkinCatalog {
        SkinCatalog {
            game_id: "zzz".into(),
            characters: vec![CatalogCharacter {
                name_zh: "安比".into(),
                name_en: "Anby".into(),
                skins,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn updates_keep_section_ids_and_omitted_outfits_and_the_last_catalogue_on_failure() {
        const PAGE: &str = "https://zenless-zone-zero.fandom.com/wiki/An_Outfit";
        let folder = tempfile::tempdir().unwrap();
        let base = catalog(vec![skin("old-id", json!({ "sourcePageUrl": PAGE })), skin("retained", json!({}))]);
        let mode = Arc::new(AtomicU8::new(0));
        let answer = mode.clone();
        let fetch = move |_: &str, _: &SkinCatalog, _: &CharacterConfig| {
            ensure!(answer.load(Ordering::SeqCst) != 1, "offline");
            let mut renamed = skin("new-generated-id", json!({ "sourcePageUrl": PAGE.replace('_', "%20") }));
            renamed.name_zh = "更新后的名称".into();
            let private = json!({ "image": "file:///private" });
            Ok(catalog(vec![
                renamed,
                skin("new-skin", if answer.load(Ordering::SeqCst) == 2 { private } else { json!({}) }),
            ]))
        };
        let service = Service::new(folder.path().into(), Box::new(fetch), |_| {});
        let config = CharacterConfig::default();
        assert_eq!(service.refresh("zzz", base.clone(), &config).unwrap(), skins::SkinRefresh { added: 1, count: 3 });
        let merged = service.merge("zzz", base.clone());
        let skins = &merged.characters[0].skins;
        assert_eq!(skins.iter().map(|skin| skin.id.as_str()).collect::<Vec<_>>(), ["old-id", "retained", "new-skin"]);
        assert_eq!((skins[0].section_id.as_str(), skins[0].name_zh.as_str()), ("skin:old-id", "更新后的名称"));

        let saved = std::fs::read(folder.path().join("zzz.json")).unwrap();
        for failure in [1, 2] {
            mode.store(failure, Ordering::SeqCst);
            assert!(service.refresh("zzz", base.clone(), &config).is_err());
        }
        assert_eq!(std::fs::read(folder.path().join("zzz.json")).unwrap(), saved);
        let restarted = Service::new(folder.path().into(), Box::new(|_, _, _| bail!("offline")), |_| {});
        assert_eq!(restarted.merge("zzz", base.clone()), merged);
        assert!(restarted.refresh("endfield", base, &config).is_err());
    }

    #[test]
    fn outfits_of_one_data_table_stay_apart_by_their_own_ids() {
        let details = |id: &str| json!({ "sourceFashionId": id, "sourcePageUrl": "https://github.com/a/table.json" });
        let base = catalog(vec![skin("nte-first", details("First"))]);
        let merged =
            merge_skin_catalog(base, &catalog(vec![skin("x", details("First")), skin("y", details("Second"))]));
        let ids: Vec<_> = merged.characters[0].skins.iter().map(|skin| skin.id.as_str()).collect();
        assert_eq!(ids, ["nte-first", "y"]);
    }

    #[test]
    fn bundled_catalogues_survive_a_round_trip() {
        let games = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runtime-resources/games");
        for folder in
            ["arknights", "genshin-impact", "honkai-star-rail", "neverness-to-everness", "silver-palace", "wuwa", "zzz"]
        {
            let text = crate::json_store::read_text(&games.join(folder).join("character-skins/catalog.json")).unwrap();
            let catalog: SkinCatalog = serde_json::from_str(&text).unwrap();
            let game_id = catalog.game_id.clone();
            let mut before: Value = serde_json::from_str(&text).unwrap();
            // Names and aliases a source has nothing to say about are written out empty.
            let complete = |item: &mut Value| {
                let item = item.as_object_mut().unwrap();
                item.entry("aliases").or_insert_with(|| json!([]));
                item.entry("nameEn").or_insert_with(|| json!(""));
            };
            for character in before["characters"].as_array_mut().unwrap() {
                complete(character);
                character["skins"].as_array_mut().unwrap().iter_mut().for_each(complete);
            }
            assert_eq!(serde_json::to_value(&catalog).unwrap(), before, "{folder}");
            validate(catalog, &game_id).unwrap();
        }
    }
}
