//! Characters and outfits from genshin-db, and where the game may be installed.

use std::{collections::HashMap, env, sync::LazyLock};

use regex::Regex;

use super::GAME_ID;
use crate::{characters::catalog_source::CharacterRecord, prelude::*};

pub const EXECUTABLES: [&str; 2] = ["YuanShen.exe", "GenshinImpact.exe"];

/// The Chinese and the English list, in the order [`parse_characters`] takes them.
pub const CHARACTER_SOURCES: [&str; 2] = [
    "https://genshin-db-api.vercel.app/api/v5/characters?query=names&matchCategories=true&verboseCategories=true&resultLanguage=ChineseSimplified",
    "https://genshin-db-api.vercel.app/api/v5/characters?query=names&matchCategories=true&verboseCategories=true&resultLanguage=English",
];
pub const OUTFIT_SOURCES: [&str; 2] = [
    "https://genshin-db-api.vercel.app/api/v5/outfits?query=names&matchCategories=true&verboseCategories=true&resultLanguage=ChineseSimplified",
    "https://genshin-db-api.vercel.app/api/v5/outfits?query=names&matchCategories=true&verboseCategories=true&resultLanguage=English",
];

/// The outfits of one character, as `skins/<game>.json` keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterOutfits {
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub skins: Vec<Outfit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outfit {
    pub id: String,
    pub section_id: String,
    pub source_fashion_id: String,
    pub name_zh: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub release_version: String,
    #[serde(rename = "type")]
    pub kind: Vec<String>,
    pub image: String,
    pub source_image_url: String,
    pub source_page_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitCatalog {
    pub schema_version: u32,
    pub game_id: String,
    pub characters: Vec<CharacterOutfits>,
    pub source: OutfitSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitSource {
    pub name: String,
    pub url: String,
    pub urls: Vec<String>,
    pub license: String,
}

const REPOSITORY: &str = "https://github.com/theBowja/genshin-db";

/// The Traveler has a name of their own for each twin, whatever the player calls them.
fn traveler(id: i64) -> Option<CharacterRecord> {
    let (name, en, aliases) = match id {
        10000005 => ("空", "Aether", ["男主", "旅行者男", "TravelerMale", "TravelerBoy", "PlayerBoy"]),
        10000007 => ("荧", "Lumine", ["女主", "旅行者女", "TravelerFemale", "TravelerGirl", "PlayerGirl"]),
        _ => return None,
    };
    Some(CharacterRecord { name: name.into(), en: en.into(), aliases: aliases.map(str::to_owned).into(), image: None })
}

fn known_aliases(id: i64) -> &'static [&'static str] {
    match id {
        10000002 => &["Ayaka", "绫华"],
        10000033 => &["Childe", "公子"],
        10000047 => &["Kazuha", "万叶"],
        10000052 => &["Raiden", "RaidenShogun", "Shogun", "雷神", "影"],
        10000054 => &["Kokomi", "心海"],
        10000056 => &["Sara", "裟罗"],
        10000057 => &["Itto", "一斗"],
        10000058 => &["Yae", "YaeMiko", "神子"],
        10000059 => &["Heizou", "平藏"],
        10000065 => &["Shinobu", "阿忍"],
        10000066 => &["Ayato", "绫人"],
        10000075 => &["Scaramouche", "散兵"],
        10000109 => &["Mizuki", "瑞希"],
        _ => &[],
    }
}

/// Without empty and repeated names.
fn unique(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for name in names {
        if !name.is_empty() && !kept.contains(&name) {
            kept.push(name);
        }
    }
    kept
}

fn asset_image(name: &str) -> Option<String> {
    let known = name.strip_prefix("UI_").is_some_and(|rest| {
        !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    });
    known.then(|| format!("https://enka.network/ui/{name}.png"))
}

fn list(value: &Value) -> Result<&[Value]> {
    let list = value.as_array().filter(|list| list.len() <= 2000);
    list.map(Vec::as_slice).with_context(|| t!("backend.genshin.invalidCharacterData"))
}

fn text<'a>(item: &'a Value, name: &str) -> &'a str {
    item.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn by_id(list: &[Value]) -> HashMap<i64, &Value> {
    list.iter().filter_map(|item| Some((item.get("id")?.as_i64()?, item))).collect()
}

/// Reads the two answers of [`CHARACTER_SOURCES`]. One entry per playable character, whatever
/// elements it comes in.
pub fn parse_characters(chinese: &Value, english: &Value) -> Result<Vec<CharacterRecord>> {
    static TRIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)试用|测试|(?-u:\b)(?:Trial|Test)(?-u:\b)").unwrap());
    let translated = by_id(list(english)?);
    let mut seen = Vec::new();
    let mut records = Vec::new();
    for item in list(chinese)? {
        let (Some(id), name) = (item.get("id").and_then(Value::as_i64), text(item, "name")) else { continue };
        if !(10000001..10000900).contains(&id) || name.is_empty() || seen.contains(&id) {
            continue;
        }
        let en = translated.get(&id).map_or("", |item| text(item, "name"));
        if TRIAL.is_match(&format!("{name} {en}")) {
            continue;
        }
        let identity =
            traveler(id).unwrap_or(CharacterRecord { name: name.into(), en: en.into(), ..Default::default() });
        let asset = item.get("images").map_or("", |images| text(images, "filename_icon"));
        let spelled: String = identity
            .en
            .chars()
            .filter(|letter| !letter.is_whitespace() && !matches!(letter, '.' | '\'' | '’' | '(' | ')' | '-'))
            .collect();
        let short = asset.strip_prefix("UI_AvatarIcon_").unwrap_or(asset);
        let known = known_aliases(id).iter().map(|alias| alias.to_string());
        records.push(CharacterRecord {
            aliases: unique(identity.aliases.iter().cloned().chain(known).chain([spelled, short.to_owned()])),
            image: asset_image(asset),
            ..identity
        });
        seen.push(id);
    }
    Ok(records)
}

/// Reads the two answers of [`OUTFIT_SOURCES`]. The looks characters come with are left out.
pub fn parse_outfits(chinese: &Value, english: &Value) -> Result<OutfitCatalog> {
    let translated = by_id(list(english)?);
    let mut seen = Vec::new();
    let mut characters: Vec<(i64, CharacterOutfits)> = Vec::new();
    for item in list(chinese)? {
        let number = |name: &str| item.get(name).and_then(Value::as_i64);
        let (Some(id), Some(character_id)) = (number("id"), number("characterId")) else { continue };
        if item.get("isDefault") != Some(&Value::Bool(false)) || seen.contains(&id) {
            continue;
        }
        let en = |name: &str| translated.get(&id).map_or("", |item| text(item, name));
        let identity = traveler(character_id).unwrap_or(CharacterRecord {
            name: text(item, "characterName").into(),
            en: en("characterName").into(),
            ..Default::default()
        });
        let asset = |name: &str| item.get("images").map_or("", |images| text(images, name));
        let asset = Some(asset("filename_splash")).filter(|name| !name.is_empty()).unwrap_or(asset("filename_icon"));
        let name = text(item, "name");
        let image = asset_image(asset).filter(|_| !identity.name.is_empty() && !name.is_empty());
        let Some(image) = image else { bail!(t!("backend.genshin.outfitDataIncomplete")) };
        let index = characters.iter().position(|(known, _)| *known == character_id).unwrap_or_else(|| {
            characters.push((
                character_id,
                CharacterOutfits {
                    name_zh: identity.name,
                    name_en: identity.en,
                    aliases: identity.aliases,
                    skins: Vec::new(),
                },
            ));
            characters.len() - 1
        });
        let outfit = format!("genshin-outfit-{id}");
        characters[index].1.skins.push(Outfit {
            section_id: format!("skin:{outfit}"),
            id: outfit,
            source_fashion_id: id.to_string(),
            name_zh: name.into(),
            name_en: en("name").into(),
            aliases: unique([name.to_owned(), en("name").to_owned()]),
            release_version: text(item, "version").into(),
            kind: vec!["Character Outfit".into()],
            source_image_url: image.clone(),
            image,
            source_page_url: REPOSITORY.into(),
        });
        seen.push(id);
    }
    ensure!(!seen.is_empty(), t!("backend.genshin.outfitDataMissing"));
    Ok(OutfitCatalog {
        schema_version: 1,
        game_id: GAME_ID.into(),
        characters: characters.into_iter().map(|(_, outfits)| outfits).collect(),
        source: OutfitSource {
            name: "genshin-db / Enka.Network".into(),
            url: REPOSITORY.into(),
            urls: OUTFIT_SOURCES.map(str::to_owned).into(),
            license: "genshin-db: MIT; game images and data belong to HoYoverse".into(),
        },
    })
}

/// Where the game may be, likeliest first. `registry` reads a value of a key such as
/// `HKCU\SOFTWARE\miHoYo\…`; `folders` are places to look in before all others.
pub fn game_path_candidates(registry: impl Fn(&str, &str) -> Option<String>, folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut folders = folders.to_vec();
    for publisher in ["miHoYo", "Cognosphere"] {
        for channel in ["hk4e_cn", "hk4e_global", "hk4e_os", "hk4e_bilibili"] {
            let key = format!(r"HKCU\SOFTWARE\{publisher}\HYP\1_1\{channel}");
            folders.extend(registry(&key, "GameInstallPath").filter(|path| !path.is_empty()).map(PathBuf::from));
        }
    }
    let program_files = |name: &str, usual: &str| {
        PathBuf::from(env::var_os(name).filter(|path| !path.is_empty()).unwrap_or(usual.into()))
    };
    let mut roots: Vec<PathBuf> = ["C", "D", "E", "F", "G"].map(|drive| format!("{drive}:\\").into()).into();
    roots.push(program_files("ProgramFiles", r"C:\Program Files"));
    roots.push(program_files("ProgramFiles(x86)", r"C:\Program Files (x86)"));
    for root in roots {
        for parent in ["", "Games", r"HoYoPlay\games", r"miHoYo Launcher\games", "Genshin Impact", "原神"] {
            for folder in ["Genshin Impact Game", "Genshin Impact", "YuanShen", "原神"] {
                folders.push(if parent.is_empty() { root.join(folder) } else { root.join(parent).join(folder) });
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let programs = folders.iter().flat_map(|folder| EXECUTABLES.map(|program| folder.join(program)));
    programs.filter(|file| seen.insert(file.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(id: i64, name: &str, icon: &str) -> Value {
        json!({ "id": id, "name": name, "images": { "filename_icon": icon } })
    }

    #[test]
    fn a_character_is_listed_once_under_every_name_mods_use() {
        let chinese = json!([
            character(10000005, "旅行者", "UI_AvatarIcon_PlayerBoy"),
            character(10000002, "神里绫华", "UI_AvatarIcon_Ayaka"),
            character(10000002, "神里绫华", "UI_AvatarIcon_Ayaka"),
            character(10000003, "琴", "https://example.com/x.png"),
            character(10000901, "试用角色", "UI_AvatarIcon_X"),
            character(10000004, "测试", "UI_AvatarIcon_X"),
            character(12, "怪物", "UI_AvatarIcon_X"),
        ]);
        let english = json!([{ "id": 10000002, "name": "Kamisato Ayaka" }, { "id": 10000003, "name": "Jean" }]);
        let records = parse_characters(&chinese, &english).unwrap();
        let names: Vec<_> = records.iter().map(|record| record.name.as_str()).collect();
        assert_eq!(names, ["空", "神里绫华", "琴"]);
        assert_eq!(records[1].aliases, ["Ayaka", "绫华", "KamisatoAyaka"]);
        assert_eq!(records[1].image.as_deref(), Some("https://enka.network/ui/UI_AvatarIcon_Ayaka.png"));
        assert_eq!((records[0].en.as_str(), records[0].aliases.last().unwrap().as_str()), ("Aether", "Aether"));
        assert_eq!(records[2].image, None);
        assert!(parse_characters(&json!({}), &english).is_err());
    }

    #[test]
    fn outfits_are_grouped_by_character_and_incomplete_data_is_refused() {
        let outfit = |id: i64, default: bool| {
            json!({ "id": id, "characterId": 10000003, "characterName": "琴", "name": format!("衣装{id}"), "isDefault": default,
                "version": "1.6", "images": { "filename_splash": "", "filename_icon": "UI_AvatarIcon_QinCostume" } })
        };
        let english = json!([{ "id": 200301, "characterName": "Jean", "name": "Sea Breeze Dandelion" }]);
        let catalog = parse_outfits(&json!([outfit(200300, true), outfit(200301, false), outfit(200302, false)]), &english).unwrap();
        assert_eq!(catalog.characters.len(), 1);
        let skins = &catalog.characters[0].skins;
        assert_eq!((catalog.characters[0].name_en.as_str(), skins.len()), ("Jean", 2));
        assert_eq!((skins[0].section_id.as_str(), skins[0].aliases.len()), ("skin:genshin-outfit-200301", 2));
        assert_eq!(skins[0].image, "https://enka.network/ui/UI_AvatarIcon_QinCostume.png");
        assert!(parse_outfits(&json!([outfit(200300, true)]), &english).is_err());
        let mut broken = outfit(200301, false);
        broken["images"] = json!({});
        assert!(parse_outfits(&json!([broken]), &english).is_err());
    }

    #[test]
    fn registered_folders_come_before_guesses() {
        let candidates = game_path_candidates(
            |key, value| (key.ends_with(r"miHoYo\HYP\1_1\hk4e_cn") && value == "GameInstallPath").then(|| r"D:\原神".into()),
            &[PathBuf::from(r"E:\Mine")],
        );
        assert_eq!(candidates[0], Path::new(r"E:\Mine\YuanShen.exe"));
        assert_eq!(candidates[2], Path::new(r"D:\原神\YuanShen.exe"));
        assert!(candidates.contains(&PathBuf::from(r"C:\Program Files\HoYoPlay\games\Genshin Impact Game\GenshinImpact.exe")));
        assert_eq!(candidates.iter().filter(|file| *file == Path::new(r"D:\原神\YuanShen.exe")).count(), 1);
    }
}
