//! The games the manager knows, the loaders of each and what its Mods look like on disk.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::support::config::{Fields, GameConfig};

pub const ARKNIGHTS: &str = "arknights";
pub const GENSHIN_IMPACT: &str = "genshin-impact";
pub const ENDFIELD: &str = "endfield";
pub const ZENLESS_ZONE_ZERO: &str = "zzz";
pub const WUTHERING_WAVES: &str = "wuthering-waves";
pub const NEVERNESS: &str = "neverness-to-everness";
pub const STAR_RAIL: &str = "honkai-star-rail";
pub const SILVER_PALACE: &str = "silver-palace";
pub const AZUR_PROMILIA: &str = "azur-promilia";

/// How a game is started, under the names the configuration uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LaunchMode {
    #[serde(rename = "ARKNIGHTS")]
    Arknights,
    #[serde(rename = "GIMI")]
    Gimi,
    #[serde(rename = "EFMI")]
    Efmi,
    #[serde(rename = "ZZMI")]
    Zzmi,
    #[serde(rename = "WWMI")]
    Wwmi,
    #[serde(rename = "SRMI")]
    Srmi,
    #[serde(rename = "PAK")]
    Pak,
    #[serde(rename = "APMI")]
    Apmi,
    /// Follows from the primary loader; the configuration of a game never holds it.
    #[serde(rename = "EFMR")]
    Efmr,
    /// Follows from `wuwaDx12Enabled`; the configuration of a game never holds it.
    #[serde(rename = "WWMI-DX12")]
    WwmiDx12,
    /// The game by itself, for a game that is not built in.
    #[default]
    #[serde(rename = "VANILLA")]
    Vanilla,
}

impl LaunchMode {
    const ALL: [(Self, &str); 11] = [
        (Self::Arknights, "ARKNIGHTS"),
        (Self::Gimi, "GIMI"),
        (Self::Efmi, "EFMI"),
        (Self::Zzmi, "ZZMI"),
        (Self::Wwmi, "WWMI"),
        (Self::Srmi, "SRMI"),
        (Self::Pak, "PAK"),
        (Self::Apmi, "APMI"),
        (Self::Efmr, "EFMR"),
        (Self::WwmiDx12, "WWMI-DX12"),
        (Self::Vanilla, "VANILLA"),
    ];

    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|item| item.0 == self).map_or("VANILLA", |item| item.1)
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|item| item.1 == name).map(|item| item.0)
    }
}

impl fmt::Display for LaunchMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

pub const DISABLED_PREFIX: &str = "DISABLED_";

/// How a Mod of a loader is told apart and switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModState {
    /// The Mod's folder gets the prefix.
    FolderPrefix { prefix: &'static str },
    /// The file that makes a folder a Mod gets a suffix. The first one is the one written.
    MarkerFile { file: &'static str, disabled_suffixes: &'static [&'static str] },
}

impl ModState {
    /// The prefix of a disabled Mod's folder, empty for a loader without one.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::FolderPrefix { prefix } => prefix,
            Self::MarkerFile { .. } => "",
        }
    }
}

/// A Mod loader of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoaderDefinition {
    pub id: &'static str,
    pub label: &'static str,
    /// It owns the game's Mod folder and is started by the game's own launch. A game may declare several; the
    /// configuration's `primaryLoader` names the current one and the others are parked, see `mods/loaders`.
    pub primary: bool,
    /// The loader keeps its Mods in `data/<data_root>/Mods/<character>/<Mod>`. A primary loader without one uses the
    /// game's `modFolderPath`. A loader that is not primary has a service in `mods/loaders`.
    pub data_root: Option<&'static str>,
    pub mod_state: ModState,
}

const fn folder_loader(id: &'static str, label: &'static str) -> LoaderDefinition {
    LoaderDefinition {
        id,
        label,
        primary: true,
        data_root: None,
        mod_state: ModState::FolderPrefix { prefix: DISABLED_PREFIX },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub short_name: &'static str,
    description: &'static str,
    /// The value the configuration keeps under `icon`.
    pub image_file: &'static str,
    pub icon_url: &'static str,
    pub icon_fallbacks: &'static [&'static str],
    pub default_launch_mode: LaunchMode,
    /// In the order the interface lists them. Filters, counts and launch modes come from here. A game with several
    /// switches each of them on and off; a launch loads those that are on.
    pub loaders: &'static [LoaderDefinition],
    mod_loader_label: &'static str,
    pub executable_hint: &'static str,
    pub market_game_id: &'static str,
    /// The name of its 3DMigoto importer, for the games of `data/XXMI`.
    pub importer: Option<&'static str>,
}

impl GameDefinition {
    pub fn description(&self) -> String {
        crate::t!(self.description)
    }

    pub fn mod_loader_label(&self) -> String {
        if self.id == ARKNIGHTS { self.mod_loader_label.to_owned() } else { crate::t!(self.mod_loader_label) }
    }
}

pub static BUILTIN_GAMES: [GameDefinition; 9] = [
    GameDefinition {
        id: ARKNIGHTS,
        name: "明日方舟",
        short_name: "明日方舟",
        description: "arknights.description",
        image_file: "arknights.png",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/61/7f/6d/617f6d74-5328-fd8c-6df4-0b709977abb9/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Arknights,
        loaders: &[folder_loader("arknights", "Mira Arknights Loader")],
        mod_loader_label: "Mira Arknights Loader",
        executable_hint: "Arknights.exe",
        market_game_id: "arknights",
        importer: None,
    },
    GameDefinition {
        id: GENSHIN_IMPACT,
        name: "原神",
        short_name: "原神",
        description: "backend.games.definitions.genshinDescription",
        image_file: "原神.png",
        icon_url: "https://launcher-webstatic.mihoyo.com/launcher-public/2025/10/14/9ebf1bc5af2d83ca5fca21adb49cf341_1713549758249501746.png",
        icon_fallbacks: &[
            "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/bf/ab/ae/bfabaee8-79c9-c80e-8cea-0aeb5a8f898d/AppIcon-0-0-1x_U007epad-0-1-85-220.png/128x128bb.jpg",
        ],
        default_launch_mode: LaunchMode::Gimi,
        loaders: &[folder_loader("gimi", "GIMI")],
        mod_loader_label: "backend.games.definitions.gimiLoader",
        executable_hint: "YuanShen.exe / GenshinImpact.exe",
        market_game_id: "genshin-impact",
        importer: Some("GIMI"),
    },
    GameDefinition {
        id: ENDFIELD,
        name: "明日方舟终末地",
        short_name: "终末地",
        description: "backend.games.definitions.endfieldDescription",
        image_file: "明日方舟终末地.png",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/27/37/a1/2737a1b0-5428-64a6-0c4e-6fb34fc02e05/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Efmi,
        loaders: &[
            LoaderDefinition { data_root: Some("EFMR"), ..folder_loader("efmr", "EFMR") },
            folder_loader("efmi", "EFMI"),
            LoaderDefinition {
                id: "eff",
                label: "EFF",
                primary: false,
                data_root: Some("EFF"),
                mod_state: ModState::MarkerFile {
                    file: "mod.ini",
                    disabled_suffixes: &[".effmm-disabled", ".disable"],
                },
            },
            LoaderDefinition {
                primary: false,
                data_root: Some("BetterEndfield"),
                ..folder_loader("be", "BEM")
            },
        ],
        mod_loader_label: "backend.games.definitions.efmiLoader",
        executable_hint: "Endfield.exe",
        market_game_id: "endfield",
        importer: Some("EFMI"),
    },
    GameDefinition {
        id: ZENLESS_ZONE_ZERO,
        name: "绝区零",
        short_name: "绝区零",
        description: "backend.games.definitions.zzzDescription",
        image_file: "绝区零.png",
        icon_url: "https://launcher-webstatic.mihoyo.com/launcher-public/2026/09/02/894b89b5aaea805f6420156c7c07a1a3_1073444568422177775.png",
        icon_fallbacks: &[
            "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/96/68/b9/9668b943-f1f8-8a86-57b0-978e1527b35f/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        ],
        default_launch_mode: LaunchMode::Zzmi,
        loaders: &[folder_loader("zzmi", "ZZMI")],
        mod_loader_label: "backend.games.definitions.zzmiLoader",
        executable_hint: "ZenlessZoneZero.exe",
        market_game_id: "zzz",
        importer: Some("ZZMI"),
    },
    GameDefinition {
        id: WUTHERING_WAVES,
        name: "鸣潮",
        short_name: "鸣潮",
        description: "backend.games.definitions.wuwaDescription",
        image_file: "鸣潮.png",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/21/b5/e7/21b5e794-b277-cbaa-406e-f93535bec0de/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Wwmi,
        loaders: &[folder_loader("wwmi", "WWMI")],
        mod_loader_label: "backend.games.definitions.wwmiLoader",
        executable_hint: "Wuthering Waves.exe",
        market_game_id: "wuthering-waves",
        importer: Some("WWMI"),
    },
    GameDefinition {
        id: NEVERNESS,
        name: "异环",
        short_name: "异环",
        description: "backend.games.definitions.nevernessDescription",
        image_file: "异环.webp",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/39/62/a3/3962a3e8-cfd6-ba1a-0c56-970e7efd8f20/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Pak,
        loaders: &[folder_loader("pak", "Pak")],
        mod_loader_label: "backend.games.definitions.pakLoader",
        executable_hint: "NTELauncher.exe",
        market_game_id: "neverness-to-everness",
        importer: None,
    },
    GameDefinition {
        id: STAR_RAIL,
        name: "崩坏：星穹铁道",
        short_name: "星穹铁道",
        description: "backend.games.definitions.starRailDescription",
        image_file: "崩坏星穹铁道.png",
        icon_url: "https://launcher-webstatic.mihoyo.com/launcher-public/2026/05/14/d824123e77e762a0f350df1b560dcad0_8859327557457118203.png",
        icon_fallbacks: &[
            "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/79/96/83/7996837b-22e5-4eec-f395-150b8cfc3ca1/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        ],
        default_launch_mode: LaunchMode::Srmi,
        loaders: &[folder_loader("srmi", "SRMI")],
        mod_loader_label: "backend.games.definitions.srmiLoader",
        executable_hint: "StarRail.exe",
        market_game_id: "honkai-star-rail",
        importer: Some("SRMI"),
    },
    GameDefinition {
        id: SILVER_PALACE,
        name: "白银之城",
        short_name: "白银之城",
        description: "backend.games.definitions.silverPalaceDescription",
        image_file: "白银之城.png",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/82/50/2d/82502dad-2243-65cb-c7de-3e82806f658c/AppIcon-0-0-1x_U007emarketing-0-4-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Pak,
        loaders: &[folder_loader("pak", "Pak")],
        mod_loader_label: "backend.games.definitions.pakLoader",
        executable_hint: "SilverPalaceClient.exe",
        market_game_id: "silver-palace",
        importer: None,
    },
    GameDefinition {
        id: AZUR_PROMILIA,
        name: "蓝色星原：旅谣",
        short_name: "蓝色星原",
        description: "backend.games.definitions.azurPromiliaDescription",
        image_file: "蓝色星原.png",
        icon_url: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/26/2e/54/262e54ed-c626-7c19-268a-4022c8df28b7/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
        icon_fallbacks: &[],
        default_launch_mode: LaunchMode::Apmi,
        loaders: &[folder_loader("apmi", "APMI")],
        mod_loader_label: "backend.games.definitions.apmiLoader",
        executable_hint: "AzurPromilia.exe",
        market_game_id: "azur-promilia",
        importer: None,
    },
];

pub fn builtin_game(game_id: &str) -> Option<&'static GameDefinition> {
    BUILTIN_GAMES.iter().find(|game| game.id == game_id)
}

pub fn game_loaders(game_id: &str) -> &'static [LoaderDefinition] {
    builtin_game(game_id).map_or(&[], |game| game.loaders)
}

pub fn game_loader(game_id: &str, loader_id: &str) -> Option<&'static LoaderDefinition> {
    game_loaders(game_id).iter().find(|loader| loader.id == loader_id)
}

/// Games whose Mods are Unreal packages.
pub fn is_pak_game(game_id: &str) -> bool {
    game_loader(game_id, "pak").is_some()
}

/// The 3DMigoto importer of a game, `EFMI` for `endfield`.
pub fn importer(game_id: &str) -> Option<&'static str> {
    builtin_game(game_id)?.importer
}

/// The game of an importer, `endfield` for `EFMI`.
pub fn importer_game(importer: &str) -> Option<&'static str> {
    BUILTIN_GAMES.iter().find(|game| game.importer == Some(importer)).map(|game| game.id)
}

pub fn primary_loaders(game_id: &str) -> impl Iterator<Item = &'static LoaderDefinition> + use<> {
    game_loaders(game_id).iter().filter(|loader| loader.primary)
}

/// The primary loader a game runs. A configuration from before `primaryLoader` existed keeps the loader of its own
/// Mod folder, the primary one without a `data_root`.
pub fn current_primary_loader(game: &GameConfig) -> Option<&'static LoaderDefinition> {
    primary_loader_named(&game.id(), &game.text("primaryLoader"))
}

/// [`current_primary_loader`] for a game that may have no configuration; `picked` is empty then.
pub fn primary_loader_named(game_id: &str, picked: &str) -> Option<&'static LoaderDefinition> {
    primary_loaders(game_id)
        .find(|loader| loader.id == picked)
        .or_else(|| primary_loaders(game_id).find(|loader| loader.data_root.is_none()))
        .or_else(|| primary_loaders(game_id).next())
}

/// The mode a game starts in with its Mods.
pub fn direct_launch_mode(game: &GameConfig) -> Option<LaunchMode> {
    let id = game.id();
    match id.as_str() {
        WUTHERING_WAVES if game.flag("wuwaDx12Enabled", false) => Some(LaunchMode::WwmiDx12),
        ENDFIELD if current_primary_loader(game).is_some_and(|loader| loader.id == "efmr") => Some(LaunchMode::Efmr),
        _ => builtin_game(&id).map(|game| game.default_launch_mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn game(value: Value) -> GameConfig {
        let Value::Object(fields) = value else { unreachable!() };
        GameConfig(fields)
    }

    #[test]
    fn an_older_configuration_keeps_the_loader_of_its_own_folder() {
        let current = |value| current_primary_loader(&game(value)).map(|loader| loader.id);
        assert_eq!(current(json!({ "id": "endfield" })), Some("efmi"));
        assert_eq!(current(json!({ "id": "endfield", "primaryLoader": "efmr" })), Some("efmr"));
        assert_eq!(current(json!({ "id": "endfield", "primaryLoader": "eff" })), Some("efmi"));
        assert_eq!(current(json!({ "id": "custom" })), None);
    }

    #[test]
    fn the_direct_mode_follows_the_loader_in_use() {
        let mode = |value| direct_launch_mode(&game(value));
        assert_eq!(mode(json!({ "id": "endfield", "primaryLoader": "efmr" })), Some(LaunchMode::Efmr));
        assert_eq!(mode(json!({ "id": "endfield" })), Some(LaunchMode::Efmi));
        assert_eq!(mode(json!({ "id": "wuthering-waves", "wuwaDx12Enabled": true })), Some(LaunchMode::WwmiDx12));
        assert_eq!(mode(json!({ "id": "silver-palace" })), Some(LaunchMode::Pak));
        assert_eq!(mode(json!({ "id": "custom" })), None);
    }

    #[test]
    fn modes_keep_the_names_of_the_configuration() {
        for (mode, name) in LaunchMode::ALL {
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(name));
            assert_eq!(LaunchMode::parse(name), Some(mode));
        }
    }
}
