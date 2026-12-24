//! Operators as the game's own table describes them. The table of the installed game wins; a
//! short list that is part of the program covers a missing game.

use std::{collections::HashMap, sync::LazyLock};

use super::stories::operator_ids;
use crate::{characters::directories::CharacterSummary, games::arknights::story_index::GameNames, prelude::*};

/// What an operator does in battle, in the order the game lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Vanguard,
    Guard,
    Defender,
    Sniper,
    Caster,
    Medic,
    Supporter,
    Specialist,
}

impl Class {
    pub const ALL: [Self; 8] = [
        Self::Vanguard,
        Self::Guard,
        Self::Defender,
        Self::Sniper,
        Self::Caster,
        Self::Medic,
        Self::Supporter,
        Self::Specialist,
    ];

    /// The name in the game's tables.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Vanguard => "PIONEER",
            Self::Guard => "WARRIOR",
            Self::Defender => "TANK",
            Self::Sniper => "SNIPER",
            Self::Caster => "CASTER",
            Self::Medic => "MEDIC",
            Self::Supporter => "SUPPORT",
            Self::Specialist => "SPECIAL",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.as_str() == text)
    }

    pub fn name(self) -> String {
        t!(&format!("overlay.library.{}", self.as_str()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Operator {
    /// The name in the language of the installed game.
    pub title: String,
    pub english: String,
    pub class: Option<Class>,
    /// Stars, zero when unknown.
    pub rarity: u8,
}

type Known = HashMap<String, (String, u8, String)>;

static KNOWN: LazyLock<Known> =
    LazyLock::new(|| serde_json::from_str(include_str!("operators.json")).unwrap_or_default());

pub fn describe(character: &CharacterSummary, names: &GameNames) -> Operator {
    let ids: Vec<_> = operator_ids(character).collect();
    let live = ids.iter().find_map(|id| names.operators.get(id));
    let known = ids.iter().find_map(|id| KNOWN.get(id));
    let text = |live: Option<&String>, known: Option<&String>| {
        live.filter(|text| !text.is_empty()).or(known).cloned().unwrap_or_default()
    };
    Operator {
        title: text(live.map(|found| &found.name), Some(&character.name)),
        english: text(live.map(|found| &found.en), known.map(|found| &found.2)),
        class: Class::parse(&text(live.map(|found| &found.profession), known.map(|found| &found.0))),
        rarity: live
            .map(|found| found.rarity)
            .filter(|stars| *stars > 0)
            .or(known.map(|found| found.1))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::story_index::OperatorName;

    #[test]
    fn the_installed_game_wins_over_the_list_that_comes_along() {
        let summary: CharacterSummary =
            serde_json::from_value(json!({ "name": "凯尔希", "modCount": 0, "enabledCount": 0, "loaders": [], "skinCount": 0, "searchTerms": ["char_003_kalts"] })).unwrap();
        let known = describe(&summary, &GameNames::default());
        assert_eq!(
            (known.title.as_str(), known.english.as_str(), known.class, known.rarity),
            ("凯尔希", "Kal'tsit", Some(Class::Medic), 6)
        );
        let mut names = GameNames::default();
        let live =
            OperatorName {
                name: "凯尔希·思衡托".into(), en: String::new(), rarity: 5, profession: "SNIPER".into()
            };
        names.operators.insert("char_003_kalts".into(), live);
        let live = describe(&summary, &names);
        assert_eq!(
            (live.title.as_str(), live.english.as_str(), live.class, live.rarity),
            ("凯尔希·思衡托", "Kal'tsit", Some(Class::Sniper), 5)
        );
    }
}
