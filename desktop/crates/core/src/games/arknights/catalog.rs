//! The game's outfit table as a skin catalogue, for `characters::skin_sources`.

use std::collections::HashMap;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::{characters::catalog::CharacterConfig, prelude::*};

pub const SKIN_SOURCE: &str =
    "https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/skin_table.json";
const PORTRAITS: &str =
    "https://raw.githubusercontent.com/ArknightsAssets/ArknightsAssets2/cn/assets/dyn/arts/charportraits/skins";

/// What `encodeURIComponent` escapes.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~')
    .remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// The catalogue in the form `catalog.json` has on disk.
pub fn parse_skins(table: &Value, config: &CharacterConfig) -> Value {
    let owners: HashMap<_, _> = config.character_name_map.pairs.iter().map(|pair| (pair.en.as_str(), pair)).collect();
    let mut characters: Map<String, Value> = Map::new();
    for skin in table["charSkins"].as_object().into_iter().flat_map(Map::values) {
        let text = |name: &str| skin[name].as_str().filter(|text| !text.is_empty());
        let name = skin["displaySkin"]["skinName"].as_str().filter(|name| !name.is_empty());
        let owner = text("charId").and_then(|id| Some((id, owners.get(id)?)));
        let (Some((character, owner)), Some(name), Some(avatar), Some(skin_id)) =
            (owner, name, text("avatarId"), text("skinId"))
        else {
            continue;
        };
        let mut aliases: Vec<String> = Vec::new();
        let fields =
            ["skinId", "illustId", "spIllustId", "dynIllustId", "spDynIllustId", "buildingId", "avatarId", "portraitId"];
        for value in fields.iter().filter_map(|field| skin[*field].as_str()) {
            for alias in [value.to_owned(), value.replace(['#', '@'], "_")] {
                if !aliases.contains(&alias) {
                    aliases.push(alias);
                }
            }
        }
        let id = skin_id.replace(['@', '#'], ".");
        let portrait = utf8_percent_encode(text("portraitId").unwrap_or(avatar), COMPONENT);
        let image = format!("{PORTRAITS}/{portrait}.png");
        let entry = characters.entry(character).or_insert_with(|| {
            json!({ "characterId": character, "nameZh": owner.zh, "nameEn": owner.en, "aliases": owner.aliases, "skins": [] })
        });
        if let Some(skins) = entry["skins"].as_array_mut() {
            skins.push(json!({
                "id": id, "sectionId": format!("skin:{id}"), "nameZh": name, "aliases": aliases,
                "image": image, "sourceImageUrl": image,
                "type": [if text("dynIllustId").is_some() { "dynamic" } else { "static" }],
            }));
        }
    }
    let characters: Vec<Value> = characters.into_iter().map(|(_, character)| character).collect();
    json!({ "schemaVersion": 1, "gameId": super::GAME, "source": { "url": SKIN_SOURCE }, "characters": characters })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_outfits_of_known_operators_become_a_catalogue() {
        let config: CharacterConfig = serde_json::from_value(json!({
            "characterNameMap": { "pairs": [{ "zh": "缪尔赛思", "en": "char_249_mlyss", "aliases": ["Muelsyse"] }] },
        }))
        .unwrap();
        let skin = json!({
            "charId": "char_249_mlyss", "skinId": "char_249_mlyss@boc#8", "avatarId": "char_249_mlyss_boc#8",
            "portraitId": "char_249_mlyss_boc#8", "dynIllustId": null, "displaySkin": { "skinName": "漫步于黄金之梦" },
        });
        let mut unnamed = skin.clone();
        unnamed["displaySkin"]["skinName"] = Value::Null;
        let mut stranger = skin.clone();
        stranger["charId"] = "char_1_x".into();
        let table = json!({ "charSkins": { "a": skin, "b": unnamed, "c": stranger } });
        let found = parse_skins(&table, &config);
        assert_eq!(found["characters"].as_array().unwrap().len(), 1);
        let character = &found["characters"][0];
        assert_eq!((&character["nameZh"], character["skins"].as_array().unwrap().len()), (&json!("缪尔赛思"), 1));
        let skin = &character["skins"][0];
        assert_eq!(skin["sectionId"], "skin:char_249_mlyss.boc.8");
        assert_eq!(skin["type"], json!(["static"]));
        assert!(skin["image"].as_str().unwrap().ends_with("/char_249_mlyss_boc%238.png"));
        let aliases = ["char_249_mlyss@boc#8", "char_249_mlyss_boc_8", "char_249_mlyss_boc#8"];
        assert_eq!(skin["aliases"], json!(aliases));
    }
}
