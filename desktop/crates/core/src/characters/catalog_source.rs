//! Character lists from the games' public data, kept a day in `character-catalogs`.

use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use chrono::{DateTime, NaiveDate, Utc};
use regex::Regex;
use url::Url;

use super::{
    catalog::{self, CharacterConfig, ManualMapping, NamePair},
    fetch::{self, FetchError},
    single_flight::SingleFlight,
    skins::is_safe_path_segment,
};
use crate::prelude::*;

/// One character of an online list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharacterRecord {
    pub name: String,
    pub en: String,
    pub aliases: Vec<String>,
    pub image: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRefresh {
    /// False when the saved list is still the current one.
    pub updated: bool,
    /// Characters in the list, when it was downloaded.
    pub count: Option<usize>,
}

const MB: u64 = 1024 * 1024;

pub(super) const SILVER_PALACE_SOURCE: &str =
    "https://raw.githubusercontent.com/mc-ctrl/SilverPalaceWiki/main/WikiOutput/characters.json";

fn sources(game_id: &str) -> Vec<Cow<'static, str>> {
    let sources: &[&str] = match game_id {
        "arknights" => &[
            "https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/character_table.json",
        ],
        "genshin-impact" => &crate::games::genshin::catalog::CHARACTER_SOURCES,
        "wuthering-waves" => &["https://api.encore.moe/zh-Hans/character", "https://api.encore.moe/en/character"],
        "zzz" => &[
            "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/avatars.json",
            "https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/locs.json",
        ],
        "honkai-star-rail" => &[
            "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/cn/characters.json",
            "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/en/characters.json",
        ],
        "endfield" => &["https://endfield.hypergryph.com/operator"],
        "neverness-to-everness" => {
            &["https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/main/DataTable/Character/DT_Character.json"]
        }
        "silver-palace" => &[SILVER_PALACE_SOURCE],
        "azur-promilia" => {
            return [
                [("action", "ask"), ("query", "[[分类:角色]]|?id|?英文名|?实装日期|limit=500")].as_slice(),
                [
                    ("action", "query"),
                    ("list", "allimages"),
                    ("aiprefix", "Tex_icon_hero_m_"),
                    ("aiprop", "url"),
                    ("ailimit", "500"),
                ]
                .as_slice(),
            ]
            .iter()
            .filter_map(|query| {
                let query = query.iter().chain(&[("format", "json")]);
                Url::parse_with_params("https://wiki.biligame.com/ap/api.php", query).ok()
            })
            .map(|url| Cow::Owned(url.into()))
            .collect();
        }
        _ => &[],
    };
    sources.iter().copied().map(Cow::Borrowed).collect()
}

fn max_bytes(game_id: &str) -> u64 {
    match game_id {
        "arknights" => 48 * MB,
        "silver-palace" => 24 * MB,
        _ => 4 * MB,
    }
}

pub(super) fn resource_folder(game_id: &str) -> Option<&'static str> {
    Some(match game_id {
        "arknights" => "arknights",
        "genshin-impact" => "genshin-impact",
        "wuthering-waves" => "wuwa",
        "zzz" => "zzz",
        "honkai-star-rail" => "honkai-star-rail",
        "endfield" => "endfield",
        "neverness-to-everness" => "neverness-to-everness",
        "silver-palace" => "silver-palace",
        "azur-promilia" => "azur-promilia",
        _ => return None,
    })
}

/// Entries of the roster that are no characters. New characters are listed before them.
const CATEGORIES: [&str; 9] = ["NPC", "其他", "UI", "功能", "大世界", "武器", "载具", "滑翔翼", "光锥"];

/// The folders a library opens with: an empty one gets the game's whole roster, one with
/// characters but no group for anything else (NPC, weapons, interface …) gets those groups. One of
/// them on disk leaves the rest to the user.
pub(crate) fn missing_groups(folders: &[String], roster: &[String]) -> Vec<String> {
    if folders.is_empty() {
        return roster.to_vec();
    }
    let groups: Vec<String> = roster.iter().filter(|name| CATEGORIES.contains(&name.as_str())).cloned().collect();
    if groups.iter().any(|name| folders.contains(name)) { Vec::new() } else { groups }
}

/// A name from the network that can become a folder.
fn is_safe_name(name: &str) -> bool {
    name.encode_utf16().count() <= 100 && !name.ends_with(' ') && is_safe_path_segment(name)
}

/// The address when it is one of the sites pictures may come from.
pub fn image_url(value: &str) -> Option<String> {
    const HOSTS: [&str; 11] = [
        "api.encore.moe",
        "api-v2.encore.moe",
        "enka.network",
        "raw.githubusercontent.com",
        "web.hycdn.cn",
        "wiki.mysqil.com",
        "patchwiki.biligame.com",
        "static.wikia.nocookie.net",
        "hw-media-cdn-mingchao.kurogame.com",
        "is1-ssl.mzstatic.com",
        "launcher-webstatic.mihoyo.com",
    ];
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?;
    let numbered = host
        .strip_prefix("api-v")
        .and_then(|rest| rest.strip_suffix(".encore.moe"))
        .is_some_and(|version| !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit()));
    (HOSTS.contains(&host) || numbered).then(|| url.to_string())
}

fn normalize_records(records: Vec<CharacterRecord>) -> Result<Vec<CharacterRecord>> {
    ensure!(records.len() <= 2000, t!("backend.characterCatalog.invalidCharacterList"));
    let valid: Vec<_> = records
        .into_iter()
        .filter(|record| is_safe_name(&record.name))
        .map(|record| CharacterRecord {
            name: record.name,
            en: record.en.chars().take(100).collect(),
            aliases: record.aliases.into_iter().filter(|alias| is_safe_name(alias)).take(16).collect(),
            image: record.image.as_deref().and_then(image_url),
        })
        .collect();
    ensure!(valid.len() >= 5, t!("backend.characterCatalog.characterSourceReturnedTooFewValidEntries"));
    Ok(valid)
}

/// The entries of an object in the order JavaScript gives them: numbers first, ascending. Which
/// of two characters with one name counts depends on it.
pub(super) fn entries(value: &Value) -> Vec<(&str, &Value)> {
    let mut entries: Vec<_> =
        value.as_object().into_iter().flatten().map(|(key, value)| (key.as_str(), value)).collect();
    entries.sort_by_key(|(key, _)| match key.parse::<u32>() {
        Ok(number) if *key == number.to_string() => u64::from(number),
        _ => u64::MAX,
    });
    entries
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// A number, also one written as text.
pub(super) fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

fn join(base: &str, path: &str) -> Option<String> {
    Url::parse(base).ok()?.join(path).ok().map(Into::into)
}

/// Reads the answers of a game's sources, in the order those are listed.
fn parse_source(game_id: &str, texts: &[Vec<u8>], now: DateTime<Utc>) -> Result<Vec<CharacterRecord>> {
    let json = |index: usize| -> Result<Value> { Ok(serde_json::from_slice(&texts[index])?) };
    let records = match game_id {
        "arknights" => arknights(&json(0)?),
        "genshin-impact" => crate::games::genshin::catalog::parse_characters(&json(0)?, &json(1)?)?
            .into_iter()
            .map(|item| CharacterRecord { name: item.name, en: item.en, aliases: item.aliases, image: item.image })
            .collect(),
        "wuthering-waves" => wuthering_waves(&json(0)?, &json(1)?),
        "zzz" => zenless(&json(0)?, &json(1)?),
        "honkai-star-rail" => star_rail(&json(0)?, &json(1)?),
        "endfield" => endfield(&String::from_utf8_lossy(&texts[0])),
        "neverness-to-everness" => neverness(&json(0)?),
        "silver-palace" => silver_palace(&json(0)?),
        "azur-promilia" => promilia(&json(0)?, &json(1)?, now),
        _ => bail!(t!("backend.characterCatalog.unsupportedCharacterSource")),
    };
    normalize_records(records)
}

fn arknights(table: &Value) -> Vec<CharacterRecord> {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^char_\d+_[a-z0-9]+$").unwrap());
    entries(table)
        .into_iter()
        .filter(|(id, item)| ID.is_match(id) && item["isNotObtainable"] != Value::Bool(true))
        .map(|(id, item)| CharacterRecord {
            name: text(&item["name"]),
            en: id.to_owned(),
            aliases: [id.to_owned(), text(&item["appellation"])].into_iter().filter(|name| !name.is_empty()).collect(),
            image: Some(format!(
                "https://raw.githubusercontent.com/ArknightsAssets/ArknightsAssets2/cn/assets/dyn/arts/charavatars/{id}.png"
            )),
        })
        .collect()
}

fn wuthering_waves(chinese: &Value, english: &Value) -> Vec<CharacterRecord> {
    let english: HashMap<String, String> =
        list(&english["roleList"]).map(|item| (item["Id"].to_string(), text(&item["Name"]))).collect();
    list(&chinese["roleList"])
        // Both leads have entries for every element; the bundled list names them.
        .filter(|item| !text(&item["Name"]).starts_with("漂泊者"))
        .map(|item| {
            let name = text(&item["Name"]);
            // The source kept a former translation.
            let renamed = name == "西格莉卡";
            CharacterRecord {
                en: english.get(&item["Id"].to_string()).cloned().unwrap_or_default(),
                image: item["RoleHeadIcon"].as_str().map(str::to_owned),
                aliases: if renamed { vec![name.clone()] } else { Vec::new() },
                name: if renamed { "希格莉卡".to_owned() } else { name },
            }
        })
        .collect()
}

fn zenless(avatars: &Value, texts: &Value) -> Vec<CharacterRecord> {
    entries(avatars)
        .into_iter()
        .map(|(_, item)| {
            let key = item["Name"].as_str().unwrap_or_default();
            CharacterRecord {
                name: text(&texts["zh-cn"][key]).replace(['「', '」'], ""),
                en: text(&texts["en"][key]),
                aliases: Vec::new(),
                image: join("https://enka.network", item["Image"].as_str().unwrap_or_default()),
            }
        })
        .collect()
}

fn star_rail(chinese: &Value, english: &Value) -> Vec<CharacterRecord> {
    entries(chinese)
        .into_iter()
        .filter(|(_, item)| !text(&item["name"]).contains('{'))
        .map(|(id, item)| {
            let id = item["id"].as_str().unwrap_or(id);
            // Several characters share a name with a form of their own.
            let name = match id {
                "1001" => "三月七-存护".to_owned(),
                "1224" => "三月七-巡猎".to_owned(),
                "1213" => "丹恒-饮月".to_owned(),
                "1414" => "丹恒-腾荒".to_owned(),
                _ => text(&item["name"]),
            };
            let image = ["preview", "icon"].iter().filter_map(|key| item[*key].as_str()).find(|path| !path.is_empty());
            CharacterRecord {
                name,
                en: text(&english[id]["name"]),
                aliases: Vec::new(),
                image: image
                    .and_then(|path| join("https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/", path)),
            }
        })
        .collect()
}

fn endfield(page: &str) -> Vec<CharacterRecord> {
    static CARD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?s)background-image:url\((https:[^)]+)\).*?OperatorItem_nameText[^>]*>([^<]+)<",
            r".*?OperatorItem_codename[^>]*>// ([^<]+)<"
        ))
        .unwrap()
    });
    let decode = |text: &str| text.replace("&amp;", "&").replace("&quot;", "\"").trim().to_owned();
    CARD.captures_iter(page)
        .map(|card| {
            let (image, name) = (decode(&card[1]), decode(&card[2]));
            if name != "管理员" {
                return CharacterRecord { name, en: decode(&card[3]), aliases: Vec::new(), image: Some(image) };
            }
            // The site lists the lead twice under one name; only the picture tells the two apart.
            let name = match () {
                _ if image.contains("/endministrator1.") => "女主",
                _ if image.contains("/endministrator2.") => "男主",
                _ => "",
            };
            CharacterRecord { name: name.into(), image: Some(image), ..Default::default() }
        })
        .collect()
}

fn neverness(table: &Value) -> Vec<CharacterRecord> {
    let mut found: Vec<CharacterRecord> = Vec::new();
    for (id, row) in entries(&table[0]["Rows"]) {
        let name = match id {
            // Both leads are called 「零」.
            "1046" => "男主",
            "1051" => "女主",
            _ => row["ItemName"]["SourceString"].as_str().unwrap_or_default(),
        };
        // A character may have more rows for the story; the first is the playable one.
        if name.is_empty() || found.iter().any(|record| record.name == name) {
            continue;
        }
        let asset = text(&row["ItemIcon"]["AssetPathName"]).replacen("/Game/UI/", "", 1);
        let asset = asset.split('.').next().unwrap_or_default();
        found.push(CharacterRecord {
            name: name.to_owned(),
            image: Some(format!("https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/main/{asset}.png")),
            ..Default::default()
        });
    }
    found
}

/// The site keeps the game's PNG files as WebP.
pub(super) fn as_webp(path: &str) -> String {
    path.strip_suffix(".png").map_or_else(|| path.to_owned(), |stem| format!("{stem}.webp"))
}

fn silver_palace(data: &Value) -> Vec<CharacterRecord> {
    list(&data["characters"])
        // Other display types are the copies used in trials and in the prologue.
        .filter(|item| number(&item["display_type"]) == Some(2.))
        .map(|item| CharacterRecord {
            name: text(&item["names"]["zh"]),
            en: text(&item["names"]["en"]),
            aliases: vec![text(&item["names"]["zhtw"])],
            image: Some(format!(
                "https://raw.githubusercontent.com/mc-ctrl/SilverPalaceWiki/main/wiki/public{}",
                as_webp(item["icons"]["head"].as_str().unwrap_or_default())
            )),
        })
        .collect()
}

fn promilia(characters: &Value, images: &Value, now: DateTime<Utc>) -> Vec<CharacterRecord> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{4})年(\d{1,2})月(\d{1,2})日$").unwrap());
    let portraits: HashMap<&str, &str> = list(&images["query"]["allimages"])
        .filter_map(|image| Some((image["name"].as_str()?, image["url"].as_str()?)))
        .collect();
    let portrait = |id: &str| portraits.get(format!("Tex_icon_hero_m_{id}.png").as_str()).map(|url| (*url).to_owned());
    let mut found = Vec::new();
    for (name, page) in entries(&characters["query"]["results"]) {
        let printouts = &page["printouts"];
        // An announced character has no full date yet, or a later one.
        let released = DATE.captures(printouts["实装日期"][0].as_str().unwrap_or_default()).and_then(|date| {
            NaiveDate::from_ymd_opt(date[1].parse().ok()?, date[2].parse().ok()?, date[3].parse().ok()?)
        });
        if released.is_none_or(|date| date > now.date_naive()) {
            continue;
        }
        let id = text(&printouts["Id"][0]);
        if id == "199001" {
            // One page covers both leads; the male one is the next number.
            for (name, en, id) in [("女主", "Starborn (Female)", "199001"), ("男主", "Starborn (Male)", "199002")] {
                found.push(CharacterRecord {
                    name: name.into(),
                    en: en.into(),
                    aliases: Vec::new(),
                    image: portrait(id),
                });
            }
            continue;
        }
        found.push(CharacterRecord {
            name: name.to_owned(),
            en: capitalize_words(printouts["英文名"][0].as_str().unwrap_or_default()),
            aliases: Vec::new(),
            image: portrait(&id),
        });
    }
    found
}

fn capitalize_words(text: &str) -> String {
    let mut inside = false;
    text.to_lowercase()
        .chars()
        .map(|letter| {
            let first = !std::mem::replace(&mut inside, letter.is_ascii_alphanumeric() || letter == '_');
            if first { letter.to_ascii_uppercase() } else { letter }
        })
        .collect()
}

fn fetch_characters(game_id: &str, fetch: &Fetch, now: DateTime<Utc>) -> Result<Vec<CharacterRecord>> {
    let sources = sources(game_id);
    ensure!(!sources.is_empty(), t!("backend.characterCatalog.unsupportedGame"));
    let jobs: Vec<_> = sources.iter().map(|url| move || fetch(url, max_bytes(game_id))).collect();
    let texts = task::parallel(jobs, 4).into_iter().collect::<Result<Vec<_>>>()?;
    parse_source(game_id, &texts, now)
}

/// Adds the characters of an online list to the bundled one. Names, categories and aliases that
/// are already there stay as they are.
pub(super) fn merge_characters(mut base: CharacterConfig, records: &[CharacterRecord]) -> CharacterConfig {
    let CharacterConfig {
        default_characters: roster,
        manual_mappings: mappings,
        character_name_map: catalog::CharacterNameMap { pairs },
        character_images: images,
    } = &mut base;
    for record in records {
        let en = record.en.to_lowercase();
        let known =
            |key: &str| mappings.get(key).map(|mapping| mapping.display_name.clone()).filter(|_| !key.is_empty());
        // A saved list may still carry a name that has become an alias.
        let name = if roster.contains(&record.name) {
            record.name.clone()
        } else {
            known(&en)
                .or_else(|| {
                    let pair = pairs.iter().find(|pair| !en.is_empty() && pair.en.to_lowercase() == en)?;
                    Some(pair.zh.clone())
                })
                .or_else(|| known(&record.name.to_lowercase()))
                .unwrap_or_else(|| record.name.clone())
        };
        if !is_safe_name(&name) {
            continue;
        }
        if !roster.contains(&name) {
            let end = roster.iter().position(|item| CATEGORIES.contains(&item.as_str())).unwrap_or(roster.len());
            roster.insert(end, name.clone());
        }
        if let Some(image) = &record.image {
            images.insert(name.clone(), image.clone());
        }
        let english = if record.en.is_empty() { &name } else { &record.en };
        for key in [&record.name, &record.en].into_iter().chain(&record.aliases).filter(|key| !key.is_empty()) {
            mappings
                .entry(key.to_lowercase())
                .or_insert_with(|| ManualMapping { display_name: name.clone(), canonical_en_name: english.clone() });
        }
        if !record.en.is_empty() && !pairs.iter().any(|pair| pair.zh == name) {
            pairs.push(NamePair { zh: name, en: record.en.clone(), jasm_name: record.en.clone(), aliases: Vec::new() });
        }
    }
    base
}

/// `character-catalogs/<game>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedList {
    #[serde(default)]
    schema_version: u32,
    game_id: String,
    checked_at: i64,
    records: Vec<CharacterRecord>,
}

/// The game's list as saved and when it was last asked for.
#[derive(Default)]
struct State {
    loaded: HashMap<String, Option<SavedList>>,
    attempted: HashMap<String, i64>,
}

type Fetch = dyn Fn(&str, u64) -> Result<Vec<u8>> + Send + Sync;

struct Service {
    folder: PathBuf,
    fetch: Box<Fetch>,
    /// Called after a refresh brought another list.
    changed: fn(),
    state: Mutex<State>,
    running: SingleFlight<Result<CatalogRefresh, String>>,
}

impl Service {
    fn new(folder: PathBuf, fetch: Box<Fetch>, changed: fn()) -> Self {
        Self { folder, fetch, changed, state: Mutex::default(), running: SingleFlight::new() }
    }

    fn file(&self, game_id: &str) -> PathBuf {
        self.folder.join(format!("{game_id}.json"))
    }

    fn read(&self, game_id: &str) -> Option<SavedList> {
        resource_folder(game_id)?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let load = || {
            let mut saved: SavedList = crate::json_store::read(&self.file(game_id)).ok()?;
            let usable = saved.game_id == game_id && saved.checked_at <= Utc::now().timestamp_millis();
            saved.records = normalize_records(saved.records).ok().filter(|_| usable)?;
            Some(saved)
        };
        state.loaded.entry(game_id.to_owned()).or_insert_with(load).clone()
    }

    fn refresh(&self, game_id: &str, force: bool) -> Result<CatalogRefresh> {
        ensure!(resource_folder(game_id).is_some(), t!("backend.characterCatalog.gameSourceUnavailable"));
        self.running
            .run(game_id, || self.download(game_id, force).map_err(|error| format!("{error:#}")))
            .map_err(Error::msg)
    }

    fn download(&self, game_id: &str, force: bool) -> Result<CatalogRefresh> {
        let now = Utc::now();
        let time = now.timestamp_millis();
        let cached = self.read(game_id);
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            // A list saved without any picture came from a source that had changed its addresses.
            let fresh = cached.as_ref().is_some_and(|saved| {
                time - saved.checked_at < 86_400_000 && saved.records.iter().any(|record| record.image.is_some())
            });
            let tried = state.attempted.get(game_id).is_some_and(|last| time - last < 3_600_000);
            if !force && (fresh || tried) {
                return Ok(CatalogRefresh { updated: false, count: None });
            }
            state.attempted.insert(game_id.to_owned(), time);
        }
        let update = || -> Result<CatalogRefresh> {
            let records = fetch_characters(game_id, &*self.fetch, now)?;
            let next = SavedList { schema_version: 1, game_id: game_id.to_owned(), checked_at: time, records };
            crate::json_store::write(&self.file(game_id), &next)?;
            let refresh = CatalogRefresh {
                updated: cached.is_none_or(|saved| saved.records != next.records),
                count: Some(next.records.len()),
            };
            self.state.lock().unwrap_or_else(PoisonError::into_inner).loaded.insert(game_id.to_owned(), Some(next));
            if refresh.updated {
                (self.changed)();
            }
            Ok(refresh)
        };
        update().map_err(|error| Error::msg(t!("backend.characterCatalog.updateFailed", reason = format!("{error:#}"))))
    }
}

fn service() -> &'static Service {
    static SERVICE: LazyLock<Service> = LazyLock::new(|| {
        let fetch = |url: &str, limit: u64| {
            fetch::get(url, Duration::from_secs(12), limit).map_err(|error| match error {
                FetchError::Status(status) => {
                    Error::msg(t!("backend.characterCatalog.characterSourceReturnedHTTP", status = status))
                }
                FetchError::TooLarge => Error::msg(t!("backend.characterCatalog.characterSourceTooLarge")),
                FetchError::Other(error) => error,
            })
        };
        Service::new(paths::profile_dir().join("character-catalogs"), Box::new(fetch), catalog::forget)
    });
    &SERVICE
}

/// Downloads the list of a game. Without `force` only when the saved one is a day old.
pub fn refresh(game_id: &str, force: bool) -> Result<CatalogRefresh> {
    service().refresh(game_id, force)
}

/// The bundled list with the saved online one on top.
pub(super) fn merge(game_id: &str, base: CharacterConfig) -> CharacterConfig {
    match service().read(game_id) {
        Some(saved) => merge_characters(base, &saved.records),
        None => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    fn records() -> Vec<CharacterRecord> {
        ["新角色", "安可", "今汐", "散华", "吟霖"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| CharacterRecord {
                name: name.into(),
                en: format!("Character {index}"),
                aliases: Vec::new(),
                image: Some("https://api.encore.moe/portrait.webp".into()),
            })
            .collect()
    }

    fn answer(records: &[CharacterRecord]) -> Vec<u8> {
        let roles: Vec<_> = records
            .iter()
            .enumerate()
            .map(|(id, record)| json!({ "Id": id, "Name": record.name, "RoleHeadIcon": record.image }))
            .collect();
        serde_json::to_vec(&json!({ "roleList": roles })).unwrap()
    }

    fn parse(game_id: &str, answers: &[Value]) -> Vec<CharacterRecord> {
        parse_on(game_id, answers, "2026-12-25T00:00:00Z")
    }

    fn parse_on(game_id: &str, answers: &[Value], day: &str) -> Vec<CharacterRecord> {
        let texts: Vec<_> = answers.iter().map(|value| serde_json::to_vec(value).unwrap()).collect();
        parse_source(game_id, &texts, day.parse().unwrap()).unwrap()
    }

    fn names(records: &[CharacterRecord]) -> Vec<&str> {
        records.iter().map(|record| record.name.as_str()).collect()
    }

    #[test]
    fn merging_keeps_custom_categories_canonical_aliases_and_the_order() {
        let base = CharacterConfig {
            default_characters: ["人工分类", "安可", "NPC"].map(String::from).to_vec(),
            manual_mappings: [(
                "character 0".to_owned(),
                ManualMapping { display_name: "人工分类".into(), ..Default::default() },
            )]
            .into(),
            ..Default::default()
        };
        let merged = merge_characters(base, &records());
        assert_eq!(merged.default_characters, ["人工分类", "安可", "今汐", "散华", "吟霖", "NPC"]);
        assert_eq!(merged.manual_mappings["新角色"].display_name, "人工分类");
        assert_eq!(merged.character_images["人工分类"], "https://api.encore.moe/portrait.webp");
    }

    #[test]
    fn a_list_saved_under_former_names_does_not_bring_those_characters_back() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../runtime-resources/games/neverness-to-everness/character-config.json");
        let base: CharacterConfig = crate::json_store::read(&file).unwrap();
        let former: Vec<_> = ["法蒂亚", "凛子", "黑鸟", "达芙迪尔", "埃德加"]
            .map(|name| CharacterRecord {
                name: name.into(),
                image: Some("https://wiki.mysqil.com/images/characters/a.webp".into()),
                ..Default::default()
            })
            .to_vec();
        let merged = merge_characters(base.clone(), &former);
        assert_eq!(merged.default_characters, base.default_characters);
        assert!(merged.character_images["法帝娅"].contains("mysqil"));
    }

    #[test]
    fn only_pictures_of_known_sites_are_used() {
        for url in [
            "file:///secret",
            "data:image/svg+xml,secret",
            "http://localhost/a.png",
            "https://evil.test/a.png",
            "https://user:pass@api.encore.moe/a.png",
        ] {
            assert_eq!(image_url(url), None);
        }
        let numbered = "https://api-v2.encore.moe/resource/T_IconRoleHead256_77_UI.webp";
        assert_eq!(image_url(numbered).as_deref(), Some(numbered));
        let mut unsafe_names = records();
        unsafe_names.push(CharacterRecord { name: "../escape".into(), ..Default::default() });
        assert_eq!(normalize_records(unsafe_names).unwrap().len(), 5);
        assert!(normalize_records(records()[..1].to_vec()).is_err());
    }

    #[test]
    fn endfield_tells_its_two_leads_apart_by_the_picture() {
        let card = |name: &str, picture: &str| {
            format!(
                "<div style=\"background-image:url(https://web.hycdn.cn/media/{picture}.c391b13d.png)\">\
                 <p class=\"OperatorItem_nameText__a\">{name}</p>\n<p class=\"OperatorItem_codename__a\">// X</p></div>"
            )
        };
        let mut page = card("管理员", "endministrator1") + &card("管理员", "endministrator2");
        page.extend(["佩丽卡", "余烬", "弧光", "秋栗"].map(|name| card(name, "x")));
        let found = parse_source("endfield", &[page.into_bytes()], Utc::now()).unwrap();
        assert_eq!(names(&found), ["女主", "男主", "佩丽卡", "余烬", "弧光", "秋栗"]);
    }

    #[test]
    fn neverness_lists_every_playable_character_once_and_names_both_leads() {
        let row = |name: &str, icon: &str| json!({ "ItemName": { "SourceString": name }, "ItemIcon": { "AssetPathName": format!("/Game/UI/A/{icon}.{icon}") } });
        let table = json!([{ "Rows": {
            "1091": row("安魂曲", "story"), "1004": row("安魂曲", "player_004"), "1046": row("「零」", "a"),
            "1051": row("「零」", "b"), "1078": row("妮夏", "c"), "1074": row("Exe", "d"),
            "1999": { "ItemName": {}, "ItemIcon": { "AssetPathName": "" } }
        } }]);
        let found = parse("neverness-to-everness", &[table]);
        assert_eq!(names(&found), ["安魂曲", "男主", "女主", "Exe", "妮夏"]);
        assert!(found[0].image.as_deref().unwrap().ends_with("/NTE_Assets/main/A/player_004.png"));
    }

    #[test]
    fn promilia_splits_its_lead_and_waits_for_the_release_of_announced_characters() {
        let row =
            |id: &str, en: &str, date: &str| json!({ "printouts": { "Id": [id], "英文名": [en], "实装日期": [date] } });
        let characters = json!({ "query": { "results": {
            "源千代": row("104001", "MINAMOTO CHIYO", "2026年12月17日"), "星临者": row("199001", "STARBORN", "2026年11月26日"),
            "洛卿": row("101006", "LUO QING", "2027年xx月xx日"), "佩佩": row("101008", "PEIPEI", "2026年11月26日"),
            "阿比": row("107003", "ABBY", "2026年11月26日"), "明年": row("1", "LATER", "2027年1月5日")
        } } });
        let images = json!({ "query": { "allimages": [
            { "name": "Tex_icon_hero_m_199002.png", "url": "https://patchwiki.biligame.com/images/ap/199002.png" }
        ] } });
        let answers = [characters, images];
        let found = parse("azur-promilia", &answers);
        assert_eq!(names(&found), ["源千代", "女主", "男主", "佩佩", "阿比"]);
        assert_eq!(found[0].en, "Minamoto Chiyo");
        assert!(found[2].image.as_deref().unwrap().ends_with("/199002.png"));
        assert!(names(&parse_on("azur-promilia", &answers, "2027-01-06T00:00:00Z")).contains(&"明年"));
    }

    #[test]
    fn a_list_is_saved_asked_for_once_a_day_and_kept_when_offline() {
        let folder = tempfile::tempdir().unwrap();
        let (calls, offline) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let service = |folder: &Path| {
            let (calls, offline) = (calls.clone(), offline.clone());
            let fetch = move |_: &str, _: u64| {
                calls.fetch_add(1, Ordering::SeqCst);
                ensure!(!offline.load(Ordering::SeqCst), "offline");
                Ok(answer(&records()))
            };
            Service::new(folder.to_path_buf(), Box::new(fetch), || {})
        };
        let game = "wuthering-waves";
        let first = service(folder.path());
        assert_eq!(first.refresh(game, true).unwrap(), CatalogRefresh { updated: true, count: Some(5) });
        assert_eq!(first.refresh(game, false).unwrap(), CatalogRefresh { updated: false, count: None });
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        offline.store(true, Ordering::SeqCst);
        assert!(first.refresh(game, true).unwrap_err().to_string().contains("offline"));
        assert!(first.refresh("../escape", true).is_err());
        // Another start reads the file and does not ask again on the same day.
        let second = service(folder.path());
        assert_eq!(second.read(game).unwrap().records.len(), 5);
        assert!(!second.refresh(game, false).unwrap().updated);

        // A list saved without pictures is fetched again at once.
        let mut saved = second.read(game).unwrap();
        saved.records.iter_mut().for_each(|record| record.image = None);
        crate::json_store::write(&folder.path().join("wuthering-waves.json"), &saved).unwrap();
        offline.store(false, Ordering::SeqCst);
        let third = service(folder.path());
        assert!(third.refresh(game, false).unwrap().updated);
        assert!(third.read(game).unwrap().records[0].image.is_some());
    }
}
