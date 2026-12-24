//! Character lists from the games' public data, kept a day in `character-catalogs`.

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

/// The address when it is one of the sites pictures may come from.
pub fn image_url(value: &str) -> Option<String> {
    let _ = value;
    todo!()
}

/// Downloads the list of a game. Without `force` only when the saved one is a day old.
pub fn refresh(game_id: &str, force: bool) -> Result<CatalogRefresh> {
    let _ = (game_id, force);
    todo!()
}
