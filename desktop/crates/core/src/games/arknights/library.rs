//! The folders of an Arknights library, `shared/arknights-library.mjs`.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Joins the levels below a character's folder into the name of a Mod. No folder may contain it.
pub const SEPARATOR: char = '›';

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Operators,
    Npcs,
    Albums,
    Pictures,
    Namecards,
    Interface,
    Audio,
    Other,
}

impl Category {
    pub const ALL: [Self; 8] = [
        Self::Operators,
        Self::Npcs,
        Self::Albums,
        Self::Pictures,
        Self::Namecards,
        Self::Interface,
        Self::Audio,
        Self::Other,
    ];

    pub const fn folder(self) -> &'static str {
        match self {
            Self::Operators => "干员",
            Self::Npcs => "NPC",
            Self::Albums => "剧情图集",
            Self::Pictures => "剧情图片",
            Self::Namecards => "名片",
            Self::Interface => "界面",
            Self::Audio => "音频",
            Self::Other => "其他",
        }
    }

    /// The levels under the category, for operators under the operator, down to the version.
    /// Things the game shows as one piece have no level for a part.
    pub const fn depth(self) -> usize {
        match self {
            Self::Npcs | Self::Albums => 3,
            _ => 2,
        }
    }

    pub fn of_folder(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|category| category.folder() == name)
    }
}

/// A character that is a category's folder and no operator.
pub fn is_category_folder(name: &str) -> bool {
    Category::of_folder(name).is_some_and(|category| category != Category::Operators)
}

/// Whether two versions of a part supply the same resource. Targets use the loader's spelling.
/// A colour override can also supply its split mask; that pair is one edit.
pub fn targets_overlap(left: &[String], right: &[String]) -> bool {
    fn key(target: &str) -> String {
        match target.strip_suffix("[alpha].png") {
            Some(stem) => format!("{stem}.png"),
            None => target.to_owned(),
        }
    }
    if left.is_empty() || right.is_empty() {
        return true;
    }
    let occupied: HashSet<String> = left.iter().map(|target| key(target)).collect();
    right.iter().any(|target| occupied.contains(&key(target)))
}
