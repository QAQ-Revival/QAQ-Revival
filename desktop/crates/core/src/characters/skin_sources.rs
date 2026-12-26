//! Where outfits are looked up: Fandom wikis for three games, data tables for the others.

use std::{collections::HashMap, sync::LazyLock, time::Duration};

use fancy_regex::Regex as LookRegex;
use indexmap::IndexMap;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use url::Url;

use super::{
    catalog::CharacterConfig,
    catalog_source::{SILVER_PALACE_SOURCE, as_webp, entries, image_url, number},
    cleanup::contains_chinese,
    fetch::{self, FetchError},
    skin_catalog_source::{CatalogCharacter, CatalogSkin, SkinCatalog, key, unique},
};
use crate::{games::genshin::catalog as genshin, prelude::*};

const MB: u64 = 1024 * 1024;
const NTE_REPO: &str = "https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets";
const NTE_APPEARANCES: &str = "DataTable/Character/Appearance/DT_AppearanceData.json";
const NTE_CHARACTERS: &str = "DataTable/Character/DT_Character.json";
const NTE_DEFAULTS: &str = "DataTable/Character/Appearance/DT_DefaultAppearanceData.json";
const SILVER_PALACE_ART: &str = "https://raw.githubusercontent.com/mc-ctrl/SilverPalaceWiki/main/wiki/public";

struct Wiki {
    host: &'static str,
    categories: [&'static str; 3],
}

fn wiki(game_id: &str) -> Option<Wiki> {
    let (host, categories) = match game_id {
        "wuthering-waves" => ("wutheringwaves.fandom.com", ["Signature Outfits", "Deluxe Outfits", "Premium Outfits"]),
        "zzz" => {
            ("zenless-zone-zero.fandom.com", ["Paid Outfits", "Event Reward Outfits", "Commission Reward Outfits"])
        }
        "honkai-star-rail" => (
            "honkai-star-rail.fandom.com",
            ["Alternate Outfits", "Outfit Trailblaze Fashion", "Stellar Couture Outfits"],
        ),
        _ => return None,
    };
    Some(Wiki { host, categories })
}

/// Whose outfit it is, as far as the source names the character.
#[derive(Clone, Debug, Default, PartialEq)]
struct Owner {
    name_zh: String,
    name_en: String,
    aliases: Vec<String>,
}

struct Outfit {
    owner: Owner,
    skin: CatalogSkin,
}

fn fetch_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>> {
    fetch::get(url, Duration::from_secs(15), max_bytes).map_err(|error| match error {
        FetchError::Status(status) => Error::msg(t!("backend.characterSkinSources.requestFailed", status = status)),
        FetchError::TooLarge => Error::msg(t!("backend.characterSkinSources.responseTooLarge")),
        FetchError::Other(error) => error,
    })
}

fn fetch_json(url: &str, max_bytes: u64) -> Result<Value> {
    Ok(serde_json::from_slice(&fetch_bytes(url, max_bytes)?)?)
}

/// This repository publishes tables on main, without releases. Pin all three to the same commit.
fn nte_revision(get: impl Fn(&str, u64) -> Result<Vec<u8>>) -> Result<String> {
    let api = "https://api.github.com/repos/Waifus-Grace/NTE_Assets/commits/main";
    let commit = get(api, 8 * MB).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if let Some(sha) = commit.as_ref().map(|commit| text(commit, "/sha")).filter(|sha| crate::install::mi_forks::is_hex(sha, 40)) {
        return Ok(sha.to_owned());
    }
    static MAIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""refInfo":\{"name":"main",[^{}]*?"currentOid":"([0-9a-f]{40})""#).unwrap()
    });
    let page = get("https://github.com/Waifus-Grace/NTE_Assets/tree/main", 8 * MB)?;
    MAIN.captures(&String::from_utf8_lossy(&page))
        .map(|found| found[1].to_owned())
        .with_context(|| t!("backend.characterSkinSources.invalidNevernessDataVersion"))
}

fn text<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or_default()
}

/// Plain text of a wiki value: links keep their label.
fn clean(value: &str) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[(?:[^|\]]+\|)?([^\]]+)\]\]").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    let value = LINK.replace_all(value, "$1");
    TAG.replace_all(&value, "").replace("&amp;", "&").replace("&quot;", "\"").trim().to_owned()
}

/// The fields of a template in a wiki page, by lower-case name.
fn template_fields(page: &str, template: &str) -> Option<HashMap<String, String>> {
    static FIELD: LazyLock<LookRegex> =
        LazyLock::new(|| LookRegex::new(r"(?m)^\|\s*(\w+)\s*=\s*([\s\S]*?)(?=^\|\s*\w+\s*=|\z)").unwrap());
    let body = Regex::new(&format!(r"(?mi)\{{\{{{template}\b((?s:.*?))^\}}\}}", template = regex::escape(template)))
        .ok()?
        .captures(page)?
        .get(1)?
        .as_str();
    let fields = FIELD.captures_iter(body).flatten();
    Some(fields.map(|field| (field[1].to_lowercase(), field[2].trim().to_owned())).collect())
}

/// The character some names stand for, as the catalogue or the character list calls it.
fn resolve_owner(names: &[&str], base: &SkinCatalog, config: &CharacterConfig) -> Owner {
    let aliases = || unique(names.iter().copied());
    let wanted: Vec<String> = names.iter().map(|name| key(name)).filter(|name| !name.is_empty()).collect();
    let known = base.characters.iter().find(|character| {
        [&character.name_zh, &character.name_en]
            .into_iter()
            .chain(&character.aliases)
            .any(|name| wanted.contains(&key(name)))
    });
    if let Some(known) = known {
        return Owner {
            name_zh: known.name_zh.clone(),
            name_en: known.name_en.clone(),
            aliases: unique(known.aliases.iter().map(String::as_str).chain(names.iter().copied())),
        };
    }
    let pairs = &config.character_name_map.pairs;
    let pair = pairs.iter().find(|pair| wanted.contains(&key(&pair.en)) || wanted.contains(&key(&pair.zh)));
    let mapped = names.iter().find_map(|name| config.manual_mappings.get(&key(name)));
    // The first of the names either list knows decides, and any of them can match a pair.
    let first = names.first().and_then(|name| config.manual_mappings.get(&key(name)));
    if let Some(mapped) = if pair.is_some() { first } else { mapped } {
        return Owner {
            name_zh: mapped.display_name.clone(),
            name_en: mapped.canonical_en_name.clone(),
            aliases: aliases(),
        };
    }
    if let Some(pair) = pair {
        return Owner { name_zh: pair.zh.clone(), name_en: pair.en.clone(), aliases: aliases() };
    }
    // Some wikis use full names where the game's own list has a short one. Accept only an
    // unambiguous match of whole words.
    let candidates: Vec<_> = pairs
        .iter()
        .filter(|pair| {
            let en = key(&pair.en);
            let begins = |long: &str, short: &str| long.strip_prefix(short).is_some_and(|rest| rest.starts_with(' '));
            !en.is_empty() && wanted.iter().any(|name| begins(name, &en) || begins(&en, name))
        })
        .collect();
    if unique(candidates.iter().map(|pair| pair.zh.as_str())).len() == 1 {
        return Owner { name_zh: candidates[0].zh.clone(), name_en: candidates[0].en.clone(), aliases: aliases() };
    }
    let first = |chinese: bool| {
        names.iter().find(|name| contains_chinese(name) == chinese).map(|name| (*name).to_owned()).unwrap_or_default()
    };
    Owner { name_zh: first(true), name_en: first(false), aliases: aliases() }
}

/// The pictures a gallery or a field names, without what is commented out.
fn image_files(source: &str) -> Vec<String> {
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    static FILE: LazyLock<LookRegex> = LazyLock::new(|| {
        LookRegex::new(r"(?i)(?:^|\n|<gallery[^>]*>\s*)([^\n<>|]+\.(?:png|webp|jpe?g))(?=\||\s*(?:\n|$|<))").unwrap()
    });
    let source = COMMENT.replace_all(source, "");
    let files: Vec<String> = FILE
        .captures_iter(source.trim())
        .flatten()
        .map(|found| {
            let file = clean(&found[1]);
            match file.get(..5) {
                Some(prefix) if prefix.eq_ignore_ascii_case("File:") => file[5..].to_owned(),
                _ => file,
            }
        })
        .collect();
    unique(files.iter().map(String::as_str))
}

#[derive(Clone, Copy, PartialEq)]
enum Gender {
    Male,
    Female,
}

impl Gender {
    fn code(self) -> &'static str {
        if self == Self::Male { "m" } else { "f" }
    }

    fn is_in(self, file: &str) -> bool {
        static MALE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bMale\b|\(M\)").unwrap());
        static FEMALE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bFemale\b|\(F\)").unwrap());
        if self == Self::Male { MALE.is_match(file) } else { FEMALE.is_match(file) }
    }
}

/// How well a picture shows an outfit.
fn picture_rank(file: &str) -> u8 {
    static PORTRAIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)Portrait|Splash Art").unwrap());
    static ICON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)Icon|^Item ").unwrap());
    if PORTRAIT.is_match(file) { 2 } else { u8::from(ICON.is_match(file)) }
}

fn page_text(page: &Value) -> &str {
    text(page, "/revisions/0/slots/main/content")
}

/// The outfits a wiki page describes: one, or two for a lead whose looks differ. Pages of
/// unreleased outfits and of a character's own look have none.
fn parse_wiki_page(game_id: &str, page: &Value, base: &SkinCatalog, config: &CharacterConfig) -> Result<Vec<Outfit>> {
    static UNRELEASED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\{\{\s*(Upcoming|Unreleased|Beta)\b").unwrap());
    // `encodeURIComponent`.
    const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    let title = text(page, "/title");
    let source = page_text(page);
    ensure!(
        page.pointer("/revisions/0/slots/main/content").is_some_and(Value::is_string),
        t!("backend.characterSkinSources.wikiBodyMissing")
    );
    if UNRELEASED.is_match(source) {
        return Ok(Vec::new());
    }
    let Some(info) = template_fields(source, "Outfit Infobox") else { return Ok(Vec::new()) };
    let field = |name: &str| info.get(name).map(String::as_str).unwrap_or_default();
    let owner = clean(if field("character").is_empty() { field("agent") } else { field("character") });
    let kind = field("type");
    ensure!(
        !owner.is_empty() && !field("image").is_empty() && !kind.is_empty(),
        t!("backend.characterSkinSources.pageFormatChanged", title = title)
    );
    if kind.eq_ignore_ascii_case("Original") || kind.eq_ignore_ascii_case("Default") {
        return Ok(Vec::new());
    }
    if game_id == "honkai-star-rail" && kind == "Trailblaze Fashion" && field("subtype") != "Outfit" {
        return Ok(Vec::new());
    }
    let languages = template_fields(source, "Other Languages").unwrap_or_default();
    let name = |language: &str| languages.get(language).map(|name| clean(name)).unwrap_or_default();
    let (name_zh, mut name_en) = (name("zhs"), name("en"));
    if name_en.is_empty() {
        name_en = title.to_owned();
    }
    let Some(wiki) = wiki(game_id) else { return Ok(Vec::new()) };
    let page_url = title.replace(' ', "_");
    let page_url = format!("https://{}/wiki/{}", wiki.host, utf8_percent_encode(&page_url, COMPONENT));
    let owners: Vec<(&str, &str, Option<Gender>)> = match (game_id, owner.as_str()) {
        ("wuthering-waves", "Rover") => {
            vec![("男主", "Rover (Male)", Some(Gender::Male)), ("女主", "Rover (Female)", Some(Gender::Female))]
        }
        ("honkai-star-rail", "Trailblazer") => {
            vec![("男主", "Caelus", Some(Gender::Male)), ("女主", "Stelle", Some(Gender::Female))]
        }
        _ => vec![("", owner.as_str(), None)],
    };
    let all_files = image_files(source);
    owners
        .into_iter()
        .map(|(zh, en, gender)| {
            let names: Vec<&str> = [zh, en].into_iter().filter(|name| !name.is_empty()).collect();
            let owner = resolve_owner(&names, base, config);
            let identity = |zh: &str, en: &str| key(if zh.is_empty() { en } else { zh });
            let wanted = identity(&owner.name_zh, &owner.name_en);
            let known = base.characters.iter().find(|item| identity(&item.name_zh, &item.name_en) == wanted).and_then(
                |character| {
                    let same = |skin: &&CatalogSkin| {
                        key(&skin.name_en) == key(&name_en) || skin.text("sourcePageUrl") == page_url
                    };
                    character.skins.iter().find(same)
                },
            );
            let known_file = known.map(|skin| key(skin.text("sourceImageFile"))).filter(|file| !file.is_empty());
            let kept = known_file.and_then(|known| all_files.iter().find(|file| key(file) == known)).cloned();
            let image_file = kept.or_else(|| {
                let mut files = match gender {
                    Some(gender) => all_files.iter().filter(|file| gender.is_in(file)).cloned().collect(),
                    None => image_files(field("image")),
                };
                files.sort_by_key(|file| std::cmp::Reverse(picture_rank(file)));
                files.into_iter().next()
            });
            let image_file =
                image_file.with_context(|| t!("backend.characterSkinSources.usableImageMissing", title = title))?;
            let suffix = gender.map(|gender| format!("-{}", gender.code())).unwrap_or_default();
            let mut details = json!({
                "type": kind.split(';').map(clean).collect::<Vec<_>>(),
                "sourcePageUrl": page_url,
                "sourceImageFile": image_file,
            });
            if let Some(gender) = gender {
                details["genderVariant"] = gender.code().into();
            }
            let id = format!("{game_id}-wiki-{}{suffix}", page["pageid"]);
            Ok(Outfit { owner, skin: CatalogSkin::new(id, &name_zh, &name_en, details) })
        })
        .collect()
}

/// Collects the outfits by character.
fn group(game_id: &str, outfits: Vec<Outfit>, source: Value) -> Result<SkinCatalog> {
    let mut characters: IndexMap<String, CatalogCharacter> = IndexMap::new();
    for Outfit { owner, skin } in outfits {
        let identity = key(if owner.name_zh.is_empty() { &owner.name_en } else { &owner.name_zh });
        ensure!(!identity.is_empty(), t!("backend.characterSkinSources.characterMissing"));
        let character = characters.entry(identity).or_insert_with(|| CatalogCharacter {
            name_zh: owner.name_zh,
            name_en: owner.name_en,
            aliases: owner.aliases,
            ..Default::default()
        });
        character.skins.push(skin);
    }
    ensure!(!characters.is_empty(), t!("backend.characterSkinSources.validAppearanceMissing"));
    Ok(SkinCatalog {
        schema_version: 1,
        game_id: game_id.to_owned(),
        characters: characters.into_values().collect(),
        details: [("source".to_owned(), source)].into_iter().collect(),
    })
}

fn fetch_wiki_skins(game_id: &str, wiki: &Wiki, base: &SkinCatalog, config: &CharacterConfig) -> Result<SkinCatalog> {
    let api = |params: &[(&str, &str)]| -> Result<Value> {
        let fixed = [("format", "json"), ("formatversion", "2")];
        let url = Url::parse_with_params(&format!("https://{}/api.php", wiki.host), fixed.iter().chain(params))?;
        let answer = fetch_json(url.as_str(), 8 * MB)?;
        ensure!(answer["error"].is_null(), t!("backend.characterSkinSources.wikiApiFailed"));
        Ok(answer)
    };
    let answered = |answer: &Value| answer["query"]["pages"].as_array().cloned().unwrap_or_default();
    let mut pages: IndexMap<String, Value> = IndexMap::new();
    for category in wiki.categories {
        let title = format!("Category:{category}");
        let mut continuation = Vec::new();
        for batch in 0..20 {
            let mut params = vec![
                ("action", "query"),
                ("generator", "categorymembers"),
                ("gcmtitle", title.as_str()),
                ("gcmnamespace", "0"),
                ("gcmlimit", "50"),
                ("prop", "revisions"),
                ("rvprop", "content"),
                ("rvslots", "main"),
            ];
            params.extend(continuation.iter().map(|(name, value): &(String, String)| (name.as_str(), value.as_str())));
            let answer = api(&params)?;
            pages.extend(answered(&answer).into_iter().map(|page| (page["pageid"].to_string(), page)));
            let Some(next) = answer["continue"].as_object() else { break };
            ensure!(batch < 19, t!("backend.characterSkinSources.tooManyPages"));
            continuation = next
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().map_or_else(|| value.to_string(), str::to_owned)))
                .collect();
        }
    }
    let mut outfits = Vec::new();
    for page in pages.values() {
        outfits.extend(parse_wiki_page(game_id, page, base, config)?);
    }
    let unknown = unique(
        outfits.iter().filter(|outfit| outfit.owner.name_zh.is_empty()).map(|outfit| outfit.owner.name_en.as_str()),
    );
    ensure!(unknown.len() <= 40, t!("backend.characterSkinSources.unmatchedCharacters"));
    if !unknown.is_empty() {
        let answer = api(&[
            ("action", "query"),
            ("titles", &unknown.join("|")),
            ("redirects", "1"),
            ("prop", "revisions"),
            ("rvprop", "content"),
            ("rvslots", "main"),
        ])?;
        for page in answered(&answer) {
            let field = |template: &str, name: &str| {
                let fields = template_fields(page_text(&page), template).unwrap_or_default();
                fields.get(name).map(|value| clean(value)).unwrap_or_default()
            };
            let title = text(&page, "/title");
            let (brief, chinese) = (field("Agent Infobox", "brief_name"), field("Other Languages", "zhs"));
            let names: Vec<&str> = [title, &brief, &chinese].into_iter().filter(|name| !name.is_empty()).collect();
            let owner = resolve_owner(&names, base, config);
            if owner.name_zh.is_empty() {
                continue;
            }
            for outfit in &mut outfits {
                if key(&outfit.owner.name_en) == key(title) {
                    outfit.owner = owner.clone();
                }
            }
        }
    }
    let files = unique(outfits.iter().map(|outfit| outfit.skin.text("sourceImageFile")));
    let mut images = HashMap::new();
    for files in files.chunks(40) {
        let titles: Vec<_> = files.iter().map(|file| format!("File:{file}")).collect();
        let titles = titles.join("|");
        let answer = api(&[("action", "query"), ("titles", &titles), ("prop", "imageinfo"), ("iiprop", "url")])?;
        for page in answered(&answer) {
            let title = text(&page, "/title");
            let file = title.split_once(':').filter(|(space, _)| space.eq_ignore_ascii_case("file"));
            let file = file.map_or(title, |(_, file)| file);
            images.insert(key(file), image_url(text(&page, "/imageinfo/0/url")));
        }
    }
    for Outfit { skin, .. } in &mut outfits {
        let image = images.get(&key(skin.text("sourceImageFile"))).cloned().flatten().with_context(|| {
            let name = if skin.name_zh.is_empty() { &skin.name_en } else { &skin.name_zh };
            t!("backend.characterSkinSources.imageDetailsIncomplete", nameZh = name)
        })?;
        skin.details.insert("image".into(), image.clone().into());
        skin.details.insert("sourceImageUrl".into(), image.into());
    }
    let source = json!({
        "name": wiki.host,
        "url": format!("https://{}", wiki.host),
        "license": "CC BY-SA (wiki text); game images belong to their respective owners",
    });
    group(game_id, outfits, source)
}

fn parse_nte_skins(
    [appearances, characters, defaults]: [&Value; 3],
    revision: &str,
    base: &SkinCatalog,
    config: &CharacterConfig,
) -> Result<SkinCatalog> {
    let rows = |table: &'_ Value| table[0]["Rows"].is_object();
    ensure!(
        rows(appearances) && rows(characters) && rows(defaults),
        t!("backend.characterSkinSources.nevernessDataFormatChanged")
    );
    let default_ids: Vec<&str> =
        entries(&defaults[0]["Rows"]).into_iter().map(|(_, row)| text(row, "/DefaultFashionID")).collect();
    let mut outfits = Vec::new();
    for (fashion_id, row) in entries(&appearances[0]["Rows"]) {
        let is_default = !matches!(row["IsDefault"], Value::Null | Value::Bool(false));
        if text(row, "/AppearanceType") != "EAppearanceType::Fashion"
            || is_default
            || default_ids.contains(&fashion_id)
            || row["IsCharacterShow"] != Value::Bool(true)
            || text(row, "/AppearanceData/PlayerAppearanceAsset/AssetPathName").is_empty()
        {
            continue;
        }
        let character_id = match &row["CharacterID"] {
            Value::String(id) => id.clone(),
            id => id.to_string(),
        };
        let owner = &characters[0]["Rows"][&character_id]["ItemName"];
        let name = text(row, "/Name/SourceString");
        if !owner.is_object() || name.is_empty() || name.contains("<!>") || name.contains("测试") {
            continue;
        }
        // Both leads have one name in this table, so an outfit known before tells whose it is.
        let known = base
            .characters
            .iter()
            .find(|character| character.skins.iter().any(|skin| skin.text("sourceCharacterId") == character_id));
        let owner = match known {
            Some(known) => {
                Owner { name_zh: known.name_zh.clone(), name_en: known.name_en.clone(), aliases: known.aliases.clone() }
            }
            None => {
                let names = [text(owner, "/SourceString"), text(owner, "/LocalizedString")];
                let names: Vec<&str> = names.into_iter().filter(|name| !name.is_empty()).collect();
                resolve_owner(&names, base, config)
            }
        };
        let asset = match text(row, "/PortraitImg/AssetPathName") {
            "" => text(row, "/DisplayIcon/AssetPathName"),
            asset => asset,
        };
        let Some(asset) = asset.strip_prefix("/Game/UI/").filter(|asset| !asset.contains("..")) else { continue };
        let image = format!("{NTE_REPO}/{revision}/{}.png", asset.split('.').next().unwrap_or_default());
        let localized = text(row, "/Name/LocalizedString");
        // Data taken from the mainland client repeats the Chinese name as the localized one.
        let name_en = if contains_chinese(localized) { "" } else { localized };
        let id = format!("nte-{}", fashion_id.to_lowercase().replace('_', "-"));
        let details = json!({
            "sourceFashionId": fashion_id,
            "sourceCharacterId": character_id,
            "type": ["Character Fashion"],
            "image": image,
            "sourceImageUrl": image,
            "sourcePageUrl": format!("https://github.com/Waifus-Grace/NTE_Assets/blob/{revision}/{NTE_APPEARANCES}"),
        });
        let mut skin = CatalogSkin::new(id, name, name_en, details);
        skin.aliases = unique([name, localized]);
        outfits.push(Outfit { owner, skin });
    }
    let source = json!({
        "name": "NTE_Assets",
        "revision": revision,
        "url": "https://github.com/Waifus-Grace/NTE_Assets",
        "scope": "Visible non-default character fashion with a concrete appearance asset; availability is not independently verified",
    });
    group("neverness-to-everness", outfits, source)
}

/// The character list names the outfits too. The default one is the character's own look.
fn parse_silver_palace_skins(data: &Value, base: &SkinCatalog, config: &CharacterConfig) -> Result<SkinCatalog> {
    let mut outfits = Vec::new();
    for item in data["characters"].as_array().into_iter().flatten() {
        // Other display types are the copies used in trials and in the prologue.
        if number(&item["display_type"]) != Some(2.) {
            continue;
        }
        let owner = resolve_owner(&[text(item, "/names/zh"), text(item, "/names/en")], base, config);
        for skin in item["skins"].as_array().into_iter().flatten() {
            let is_default = !matches!(skin["is_default"], Value::Null | Value::Bool(false));
            let (name_zh, name_en) = (text(skin, "/names/zh"), text(skin, "/names/en"));
            if is_default || name_zh.is_empty() {
                continue;
            }
            let art = match text(skin, "/icons/unlock_illustration") {
                "" => text(skin, "/icons/card"),
                art => art,
            };
            let image = format!("{SILVER_PALACE_ART}{}", as_webp(art));
            let id = skin["id"].as_str().map_or_else(|| skin["id"].to_string(), str::to_owned);
            let details = json!({ "type": ["Outfit"], "image": image, "sourceImageUrl": image });
            let skin = CatalogSkin::new(format!("silver-palace-{id}"), name_zh, name_en, details);
            outfits.push(Outfit { owner: owner.clone(), skin });
        }
    }
    let source = json!({ "name": "SilverPalaceWiki", "url": "https://github.com/mc-ctrl/SilverPalaceWiki" });
    group("silver-palace", outfits, source)
}

/// Asks the sources of a game for its outfits. `base` is what is known so far.
pub(super) fn fetch_skin_catalog(game_id: &str, base: &SkinCatalog, config: &CharacterConfig) -> Result<SkinCatalog> {
    let fetch_all = |urls: &[String]| -> Result<Vec<Value>> {
        let jobs = urls.iter().map(|url| move || fetch_json(url, 8 * MB)).collect();
        task::parallel(jobs, 4).into_iter().collect()
    };
    if let Some(wiki) = wiki(game_id) {
        return fetch_wiki_skins(game_id, &wiki, base, config);
    }
    match game_id {
        "arknights" => {
            use crate::games::arknights::catalog::{SKIN_SOURCE, parse_skins};
            Ok(serde_json::from_value(parse_skins(&fetch_json(SKIN_SOURCE, 8 * MB)?, config))?)
        }
        "genshin-impact" => {
            let answers = fetch_all(&genshin::OUTFIT_SOURCES.map(str::to_owned))?;
            Ok(serde_json::from_value(serde_json::to_value(genshin::parse_outfits(&answers[0], &answers[1])?)?)?)
        }
        "silver-palace" => parse_silver_palace_skins(&fetch_json(SILVER_PALACE_SOURCE, 24 * MB)?, base, config),
        "neverness-to-everness" => {
            let revision = nte_revision(fetch_bytes)?;
            let tables = [NTE_APPEARANCES, NTE_CHARACTERS, NTE_DEFAULTS];
            let tables = fetch_all(&tables.map(|file| format!("{NTE_REPO}/{revision}/{file}")))?;
            parse_nte_skins([&tables[0], &tables[1], &tables[2]], &revision, base, config)
        }
        _ => bail!(t!("backend.characterSkinSources.gameSourceUnavailable")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::characters::{catalog::ManualMapping, skin_catalog_source::merge_skin_catalog};

    #[test]
    fn nte_uses_the_main_commit_from_the_page_when_the_api_fails() {
        let sha = "a".repeat(40);
        let revision = nte_revision(|url, _| {
            if url.contains("api.github.com") {
                bail!("limited");
            }
            Ok(json!({"refInfo": {"name":"main", "currentOid":sha}}).to_string().into_bytes())
        });
        assert_eq!(revision.unwrap(), sha);
        assert!(nte_revision(|_, _| Ok(json!({"refInfo":{"name":"other","currentOid":sha}}).to_string().into_bytes())).is_err());
    }

    fn page(text: &str) -> Value {
        json!({ "pageid": 42, "title": "New Outfit", "revisions": [{ "slots": { "main": { "content": text } } }] })
    }

    fn mapping(name: &str, display_name: &str, en: &str) -> CharacterConfig {
        let mapping = ManualMapping { display_name: display_name.into(), canonical_en_name: en.into() };
        CharacterConfig { manual_mappings: [(name.to_owned(), mapping)].into(), ..Default::default() }
    }

    #[test]
    fn wiki_outfits_of_a_lead_split_by_gender_and_comments_are_no_pictures() {
        let text = "{{Outfit Infobox\n|character = Rover\n|type = Signature\n|image = <!-- old.png --> Combined.png\n}}\n<gallery>\n\
                    Outfit Male Rover Splash Art.png|Male\nOutfit Female Rover Splash Art.png|Female\n</gallery>\n\
                    {{Other Languages\n|en = New Outfit\n|zhs = 新外观\n}}";
        let parse =
            |text: &str, config| parse_wiki_page("wuthering-waves", &page(text), &SkinCatalog::default(), &config);
        let found = parse(text, CharacterConfig::default()).unwrap();
        assert_eq!(found.iter().map(|outfit| outfit.owner.name_zh.as_str()).collect::<Vec<_>>(), ["男主", "女主"]);
        assert_eq!(found[0].skin.text("sourceImageFile"), "Outfit Male Rover Splash Art.png");
        assert_eq!(found[1].skin.text("sourceImageFile"), "Outfit Female Rover Splash Art.png");
        assert_eq!(
            (found[0].skin.id.as_str(), found[1].skin.id.as_str()),
            ("wuthering-waves-wiki-42-m", "wuthering-waves-wiki-42-f")
        );
        assert_eq!((found[0].skin.name_zh.as_str(), found[0].skin.name_en.as_str()), ("新外观", "New Outfit"));

        let single = parse(&text.replace("Rover\n", "Encore\n"), mapping("encore", "安可", "Encore")).unwrap();
        assert_eq!(single[0].skin.text("sourceImageFile"), "Combined.png");
        assert_eq!(single[0].owner.name_zh, "安可");
        assert!(parse(&format!("{{{{Upcoming}}}}{text}"), CharacterConfig::default()).unwrap().is_empty());
    }

    #[test]
    fn neverness_leaves_out_default_hidden_and_incomplete_rows() {
        let row = json!({ "AppearanceType": "EAppearanceType::Fashion", "CharacterID": "1051", "IsDefault": false, "IsCharacterShow": true,
            "Name": { "SourceString": "新外观", "LocalizedString": "New outfit" },
            "AppearanceData": { "PlayerAppearanceAsset": { "AssetPathName": "/Game/Characters/model" } },
            "PortraitImg": { "AssetPathName": "/Game/UI/UI/Appearance/skin.skin" } });
        let with = |field: &str, value: Value| {
            let mut row = row.clone();
            row[field] = value;
            row
        };
        let known = CatalogSkin::new(
            "nte-fashion-first".into(),
            "旧",
            "",
            json!({ "sourceFashionId": "Fashion_first", "sourceCharacterId": "1051" }),
        );
        let base = SkinCatalog {
            game_id: "neverness-to-everness".into(),
            characters: vec![CatalogCharacter { name_zh: "男主".into(), skins: vec![known], ..Default::default() }],
            ..Default::default()
        };
        let characters =
            json!([{ "Rows": { "1051": { "ItemName": { "SourceString": "零", "LocalizedString": "Zero" } } } }]);
        let defaults = json!([{ "Rows": { "1051": { "DefaultFashionID": "Fashion_default_table" } } }]);
        let parse = |rows: Value| {
            let table = json!([{ "Rows": rows }]);
            parse_nte_skins([&table, &characters, &defaults], &"a".repeat(40), &base, &CharacterConfig::default())
                .unwrap()
        };
        let found = parse(json!({
            "Fashion_first": row, "Fashion_second": with("Name", json!({ "SourceString": "另一套" })),
            "Fashion_default": with("IsDefault", true.into()), "Fashion_default_table": row,
            "Fashion_hidden": with("IsCharacterShow", false.into()), "Fashion_incomplete": with("AppearanceData", json!({}))
        }));
        assert_eq!((found.characters[0].name_zh.as_str(), found.characters[0].skins.len()), ("男主", 2));
        assert_eq!(found.characters[0].skins[0].name_en, "New outfit");
        assert!(found.characters[0].skins[0].image().ends_with("/UI/Appearance/skin.png"));
        let mainland = parse(
            json!({ "Fashion_third": with("Name", json!({ "SourceString": "新外观", "LocalizedString": "新外观" })) }),
        );
        assert_eq!(mainland.characters[0].skins[0].name_en, "");
        let merged = merge_skin_catalog(base.clone(), &found);
        assert_eq!(
            (merged.characters[0].skins.len(), merged.characters[0].skins[0].id.as_str()),
            (2, "nte-fashion-first")
        );
    }

    #[test]
    fn silver_palace_lists_outfits_beyond_the_default_one_and_skips_trial_copies() {
        let outfit = |id: u32, zh: &str, is_default: bool, icons: Value| json!({ "id": id, "is_default": is_default, "names": { "zh": zh, "en": format!("Outfit {id}") }, "icons": icons });
        let skins = json!([
            outfit(1, "灰姑娘", true, json!({})),
            outfit(2, "魔法一夜", false, json!({ "unlock_illustration": "/icons/a.png" })),
            outfit(3, "新任助手", false, json!({ "card": "/icons/b.png" }))
        ]);
        let item =
            |kind: &str| json!({ "display_type": kind, "names": { "zh": "厄什栗", "en": "Ashley" }, "skins": skins });
        let config = mapping("厄什栗", "厄什栗", "Cinderella");
        let found = parse_silver_palace_skins(
            &json!({ "characters": [item("2"), item("1")] }),
            &SkinCatalog::default(),
            &config,
        )
        .unwrap();
        assert_eq!((found.characters.len(), found.characters[0].name_en.as_str()), (1, "Cinderella"));
        assert_eq!(
            found.characters[0].skins.iter().map(|skin| skin.name_zh.as_str()).collect::<Vec<_>>(),
            ["魔法一夜", "新任助手"]
        );
        assert!(found.characters[0].skins[0].image().ends_with("public/icons/a.webp"));
        assert_eq!(merge_skin_catalog(found.clone(), &found).characters[0].skins.len(), 2);
    }
}
