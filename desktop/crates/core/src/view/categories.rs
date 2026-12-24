//! Kinds of folders in a library: characters, and folders that hold something else.
//!
//! Loaders and presets know a folder by its name, so a kind never changes the folder. Only whole
//! names are recognised: a character called `UI-chan` stays a character.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryCategory {
    #[default]
    Characters,
    Npc,
    Weapons,
    World,
    Interface,
    Shared,
    Utilities,
    Other,
}

impl LibraryCategory {
    pub const ALL: [Self; 8] = [
        Self::Characters,
        Self::Npc,
        Self::Weapons,
        Self::World,
        Self::Interface,
        Self::Shared,
        Self::Utilities,
        Self::Other,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Characters => "characters",
            Self::Npc => "npc",
            Self::Weapons => "weapons",
            Self::World => "world",
            Self::Interface => "interface",
            Self::Shared => "shared",
            Self::Utilities => "utilities",
            Self::Other => "other",
        }
    }

    pub fn label(self) -> String {
        t!(format!("characters.categories.{}", self.id()))
    }

    fn folder_names(self) -> &'static [&'static str] {
        match self {
            Self::Characters => &[],
            Self::Npc => &["npc", "npcs", "非玩家角色", "剧情人物"],
            Self::Weapons => &["武器", "武器皮肤", "weapon", "weapons"],
            Self::World => &[
                "大世界", "世界", "地图", "场景", "滑翔翼", "风之翼", "载具", "world", "glider", "vehicles", "environment",
            ],
            Self::Interface => &["ui", "hud", "界面", "用户界面", "interface"],
            Self::Shared => &[
                "通用", "公用", "公共", "共享", "通用资源", "公用资源", "公共资源", "共享资源", "模块依赖", "依赖", "common",
                "shared", "dependencies", "modularfollow", "modularmenufocus", "modularpalette",
            ],
            Self::Utilities => &["功能", "功能性", "工具", "功能模组", "utilities", "utility"],
            Self::Other => &["其他", "其它", "杂项", "未分类", "other", "others", "misc"],
        }
    }

    /// The kind a folder's name says.
    pub fn of_name(name: &str) -> Self {
        let name: String = half_width(name.trim()).to_lowercase();
        Self::ALL.into_iter().find(|kind| kind.folder_names().contains(&name.as_str())).unwrap_or_default()
    }
}

/// Full-width Latin letters as ordinary ones, the only compatibility forms in the names above.
fn half_width(text: &str) -> String {
    let letter = |letter: char| match letter {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(letter as u32 - 0xfee0).unwrap_or(letter),
        letter => letter,
    };
    text.chars().map(letter).collect()
}

/// The kinds of the folders of one game, with those the user set by hand.
#[derive(Clone, Debug, Default)]
pub struct LibraryCategories {
    game_id: String,
    chosen: Map<String, Value>,
}

impl LibraryCategories {
    /// Nothing for Arknights, whose library has categories of its own.
    pub fn load(game_id: &str) -> Option<Self> {
        if game_id.is_empty() || game_id == crate::games::definitions::ARKNIGHTS {
            return None;
        }
        Some(Self { game_id: game_id.into(), chosen: prefs::json(&Self::key(game_id)).unwrap_or_default() })
    }

    fn key(game_id: &str) -> String {
        format!("qaqr.library.categories.{game_id}")
    }

    fn save(&self) {
        prefs::set_json(&Self::key(&self.game_id), &self.chosen);
    }

    pub fn of(&self, name: &str) -> LibraryCategory {
        let chosen = self.chosen.get(name).and_then(|kind| LibraryCategory::deserialize(kind).ok());
        chosen.unwrap_or_else(|| LibraryCategory::of_name(name))
    }

    /// The positions of the folders of each kind that has any, in the order of the kinds.
    pub fn sections<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<(LibraryCategory, Vec<usize>)> {
        let mut sections = LibraryCategory::ALL.map(|kind| (kind, Vec::new()));
        for (index, name) in names.into_iter().enumerate() {
            sections[self.of(name) as usize].1.push(index);
        }
        sections.into_iter().filter(|section| !section.1.is_empty()).collect()
    }

    /// Files a folder under a kind. `None` goes back to what its name says.
    pub fn assign(&mut self, name: &str, kind: Option<LibraryCategory>) {
        match kind {
            Some(kind) => {
                self.chosen.insert(name.into(), kind.id().into());
            }
            None => {
                self.chosen.shift_remove(name);
            }
        }
        self.save();
    }

    /// Lets the kind follow a renamed folder. Without a new name the folder was deleted.
    pub fn rename(&mut self, name: &str, next: Option<&str>) {
        let kind = self.of(name);
        let was_chosen = self.chosen.contains_key(name);
        if !was_chosen && (next.is_none() || kind == LibraryCategory::Characters) {
            return;
        }
        if let Some(next) = next {
            self.chosen.insert(next.into(), kind.id().into());
        }
        if next != Some(name) {
            self.chosen.shift_remove(name);
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_names_say_a_kind_and_a_choice_wins() {
        let mut library = LibraryCategories::default();
        let names = ["UI", "小刻", "通用资源", "模块依赖", "米米诺", "大世界", "功能", "其他", "ＮＰＣ", "UI-chan"];
        let sections = library.sections(names);
        let kinds: Vec<_> = sections.iter().map(|section| section.0.id()).collect();
        assert_eq!(kinds, ["characters", "npc", "world", "interface", "shared", "utilities", "other"]);
        assert_eq!(sections[0].1, [1, 4, 9]);
        assert_eq!(sections[4].1, [2, 3]);
        assert_eq!(library.of("ModularFollow"), LibraryCategory::Shared);
        library.chosen = json!({ "UI": "characters", "界面": "unknown" }).as_object().unwrap().clone();
        assert_eq!([library.of("UI"), library.of("界面")], [LibraryCategory::Characters, LibraryCategory::Interface]);
    }
}
