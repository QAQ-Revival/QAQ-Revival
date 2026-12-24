//! The tabs of a library, and the folders below them.
//!
//! A folder is `Mods\<name>`. Which tab it is under comes from its name or from what the user chose,
//! never from where it lies, so loaders and presets keep finding it. Only whole names are recognised:
//! a character called `UI-chan` stays a character.

use crate::{
    games::definitions::{ARKNIGHTS, ENDFIELD, GENSHIN_IMPACT, NEVERNESS, WUTHERING_WAVES},
    prelude::*,
};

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

    /// The tab a folder's name says.
    pub fn of_name(name: &str) -> Self {
        LibraryPlace::of_name(name).map(|place| place.category).unwrap_or_default()
    }
}

/// What [`LibraryCategory::World`] is divided into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WorldKind {
    Scenes,
    Gliders,
    Vehicles,
}

impl WorldKind {
    pub const ALL: [Self; 3] = [Self::Scenes, Self::Gliders, Self::Vehicles];

    pub fn id(self) -> &'static str {
        match self {
            Self::Scenes => "scenes",
            Self::Gliders => "gliders",
            Self::Vehicles => "vehicles",
        }
    }

    pub fn label(self) -> String {
        t!(format!("characters.kinds.{}", self.id()))
    }

    /// The kinds a game has of its own.
    fn of_game(game_id: &str) -> &'static [Self] {
        match game_id {
            WUTHERING_WAVES => &[Self::Scenes, Self::Gliders, Self::Vehicles],
            GENSHIN_IMPACT => &[Self::Scenes, Self::Gliders],
            NEVERNESS => &[Self::Scenes, Self::Vehicles],
            _ => &[],
        }
    }
}

/// Where a folder is: a tab, and the kind below it where the tab has kinds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LibraryPlace {
    pub category: LibraryCategory,
    pub kind: Option<WorldKind>,
}

impl From<LibraryCategory> for LibraryPlace {
    fn from(category: LibraryCategory) -> Self {
        Self { category, kind: None }
    }
}

impl From<WorldKind> for LibraryPlace {
    fn from(kind: WorldKind) -> Self {
        Self { category: LibraryCategory::World, kind: Some(kind) }
    }
}

/// The folder names that say a place, in lower case.
const NAMES: [(LibraryCategory, Option<WorldKind>, &[&str]); 9] = [
    (LibraryCategory::Npc, None, &["npc", "npcs", "非玩家角色", "剧情人物"]),
    (LibraryCategory::Weapons, None, &["武器", "武器皮肤", "光锥", "weapon", "weapons", "light cones"]),
    (LibraryCategory::World, Some(WorldKind::Scenes), &["大世界", "世界", "地图", "场景", "world", "environment"]),
    (LibraryCategory::World, Some(WorldKind::Gliders), &["滑翔翼", "风之翼", "glider", "gliders"]),
    (LibraryCategory::World, Some(WorldKind::Vehicles), &["载具", "vehicle", "vehicles"]),
    (LibraryCategory::Interface, None, &["ui", "hud", "界面", "用户界面", "interface"]),
    (
        LibraryCategory::Shared,
        None,
        &[
            "通用", "公用", "公共", "共享", "通用资源", "公用资源", "公共资源", "共享资源", "模块依赖", "依赖", "common",
            "shared", "dependencies", "modularfollow", "modularmenufocus", "modularpalette",
        ],
    ),
    (LibraryCategory::Utilities, None, &["功能", "功能性", "工具", "功能模组", "utilities", "utility"]),
    (LibraryCategory::Other, None, &["其他", "其它", "杂项", "未分类", "other", "others", "misc"]),
];

/// From before there were tabs, when everything that is no character went into one folder for each
/// sort. They stand for the tab itself now: what lies in them is in no folder of its own yet.
const LOOSE: [&str; 9] = ["NPC", "武器", "光锥", "大世界", "滑翔翼", "载具", "UI", "功能", "其他"];

impl LibraryPlace {
    /// `weapons` or `world.gliders`, as preferences keep it.
    pub fn id(self) -> String {
        match self.kind {
            Some(kind) => format!("{}.{}", self.category.id(), kind.id()),
            None => self.category.id().into(),
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        let (category, kind) = id.split_once('.').map_or((id, None), |(category, kind)| (category, Some(kind)));
        let category = LibraryCategory::ALL.into_iter().find(|item| item.id() == category)?;
        let kind = match kind {
            None => None,
            Some(_) if category != LibraryCategory::World => return None,
            Some(id) => Some(WorldKind::ALL.into_iter().find(|kind| kind.id() == id)?),
        };
        Some(Self { category, kind })
    }

    /// Its name on its own, `武器` or `场景与载具 · 滑翔翼`.
    pub fn label(self) -> String {
        match self.kind {
            Some(kind) => format!("{} · {}", self.category.label(), kind.label()),
            None => self.category.label(),
        }
    }

    /// The place a folder's name says, nothing for a character.
    fn of_name(name: &str) -> Option<Self> {
        let name = half_width(name.trim()).to_lowercase();
        let known = NAMES.iter().find(|item| item.2.contains(&name.as_str()))?;
        Some(Self { category: known.0, kind: known.1 })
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

/// The places of the folders of one game, with those the user chose.
#[derive(Clone, Debug, Default)]
pub struct LibraryCategories {
    game_id: String,
    chosen: Map<String, Value>,
}

impl LibraryCategories {
    /// Nothing for Arknights, whose library has categories of its own.
    pub fn load(game_id: &str) -> Option<Self> {
        if game_id.is_empty() || game_id == ARKNIGHTS {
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

    /// The tab of a folder.
    pub fn of(&self, name: &str) -> LibraryCategory {
        self.place_of(name).category
    }

    /// The tab the user chose for a folder.
    pub fn chosen(&self, name: &str) -> Option<LibraryCategory> {
        self.chosen_place(name).map(|place| place.category)
    }

    fn chosen_place(&self, name: &str) -> Option<LibraryPlace> {
        LibraryPlace::from_id(self.chosen.get(name)?.as_str()?)
    }

    pub fn place_of(&self, name: &str) -> LibraryPlace {
        let named = LibraryPlace::of_name(name);
        match self.chosen_place(name) {
            // Chosen before the tab had kinds: the name may say which one.
            Some(LibraryPlace { category: LibraryCategory::World, kind: None }) => {
                named.filter(|place| place.category == LibraryCategory::World).unwrap_or(WorldKind::Scenes.into())
            }
            Some(place) => place,
            None => named.unwrap_or_default(),
        }
    }

    /// Endfield's library was arranged by hand: its tabs follow the folders there are, each under
    /// its own name.
    fn follows_folders(&self) -> bool {
        self.game_id == ENDFIELD
    }

    /// The folder only stands for its tab. It is listed while it holds Mods.
    pub fn is_loose(&self, name: &str) -> bool {
        !self.follows_folders() && LOOSE.contains(&name) && !self.chosen.contains_key(name)
    }

    /// The name on a folder's card.
    pub fn label_of(&self, name: &str) -> String {
        if self.is_loose(name) { t!("characters.categories.loose") } else { name.into() }
    }

    /// The positions of the folders of each tab that has any, in the order of the tabs.
    pub fn sections<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<(LibraryCategory, Vec<usize>)> {
        let mut sections = LibraryCategory::ALL.map(|category| (category, Vec::new()));
        for (index, name) in names.into_iter().enumerate() {
            sections[self.of(name) as usize].1.push(index);
        }
        sections.into_iter().filter(|section| !section.1.is_empty()).collect()
    }

    /// What the library shows of its folders, given by name and number of Mods.
    pub fn layout<'a>(&self, folders: impl IntoIterator<Item = (&'a str, usize)>) -> LibraryLayout {
        let mut layout = LibraryLayout::default();
        let mut used = Vec::new();
        for (index, (name, mods)) in folders.into_iter().enumerate() {
            if mods > 0 || !self.is_loose(name) {
                layout.folders.push(index);
                used.push(self.place_of(name));
            }
        }
        let has = |category| used.iter().any(|place| place.category == category);
        let always = |category| match self.follows_folders() {
            true => category == LibraryCategory::Characters,
            false => category != LibraryCategory::Shared,
        };
        layout.tabs = LibraryCategory::ALL.into_iter().filter(|category| always(*category) || has(*category)).collect();
        let own = WorldKind::of_game(&self.game_id);
        let in_use = |kind: WorldKind| !self.follows_folders() && used.contains(&kind.into());
        layout.world = WorldKind::ALL.into_iter().filter(|kind| own.contains(kind) || in_use(*kind)).collect();
        // One kind only is no division.
        if layout.world.len() < 2 {
            layout.world.clear();
        }
        layout
    }

    /// Files a folder under a tab or a kind of one. `None` goes back to what its name says.
    pub fn assign(&mut self, name: &str, place: Option<impl Into<LibraryPlace>>) {
        match place {
            Some(place) => {
                self.chosen.insert(name.into(), place.into().id().into());
            }
            None => {
                self.chosen.shift_remove(name);
            }
        }
        self.save();
    }

    /// Lets the place follow a renamed folder. Without a new name the folder was deleted.
    pub fn rename(&mut self, name: &str, next: Option<&str>) {
        let place = self.place_of(name);
        let was_chosen = self.chosen.contains_key(name);
        if !was_chosen && (next.is_none() || place == LibraryPlace::default()) {
            return;
        }
        if let Some(next) = next {
            self.chosen.insert(next.into(), place.id().into());
        }
        if next != Some(name) {
            self.chosen.shift_remove(name);
        }
        self.save();
    }
}

/// The tabs of a library and what is below them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryLayout {
    /// The positions of the folders to list.
    pub folders: Vec<usize>,
    /// Beside the one for everything.
    pub tabs: Vec<LibraryCategory>,
    world: Vec<WorldKind>,
}

impl LibraryLayout {
    /// What a tab is divided into, nothing for most. Each kind has its place in the tab, also
    /// while nothing is in it.
    pub fn kinds(&self, category: LibraryCategory) -> &[WorldKind] {
        if category == LibraryCategory::World { &self.world } else { &[] }
    }

    /// Where a folder can be put.
    pub fn places(&self) -> Vec<LibraryPlace> {
        let places = LibraryCategory::ALL.into_iter().flat_map(|category| match self.kinds(category) {
            [] => vec![category.into()],
            kinds => kinds.iter().map(|kind| (*kind).into()).collect(),
        });
        places.collect()
    }

    /// A folder's place as the entry of [`places`](Self::places) it is found under.
    pub fn setting(&self, place: LibraryPlace) -> LibraryPlace {
        if self.kinds(place.category).is_empty() { place.category.into() } else { place }
    }

    /// The place of a folder added on this tab. Nothing leaves it to the name.
    pub fn new_folder_place(&self, tab: Option<LibraryCategory>) -> Option<LibraryPlace> {
        let tab = tab?;
        Some(self.kinds(tab).first().map_or(tab.into(), |kind| (*kind).into()))
    }

    /// The heading a folder stands under in a list: its kind, or its tab while `all` are listed.
    pub fn heading(&self, place: LibraryPlace, all: bool) -> Option<String> {
        match self.setting(place).kind {
            Some(kind) => Some(kind.label()),
            None => all.then(|| place.category.label()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(game_id: &str, chosen: Value) -> LibraryCategories {
        LibraryCategories { game_id: game_id.into(), chosen: chosen.as_object().unwrap().clone() }
    }

    #[test]
    fn only_whole_names_say_a_tab_and_a_choice_wins() {
        let names = ["UI", "小刻", "通用资源", "模块依赖", "米米诺", "大世界", "功能", "其他", "ＮＰＣ", "UI-chan"];
        let sections = LibraryCategories::default().sections(names);
        let tabs: Vec<_> = sections.iter().map(|section| section.0.id()).collect();
        assert_eq!(tabs, ["characters", "npc", "world", "interface", "shared", "utilities", "other"]);
        assert_eq!(sections[0].1, [1, 4, 9]);
        assert_eq!(sections[4].1, [2, 3]);
        assert_eq!([LibraryCategory::of_name("光锥"), LibraryCategory::of_name("ModularFollow")], [LibraryCategory::Weapons, LibraryCategory::Shared]);
        let library = library("zzz", json!({ "UI": "characters", "界面": "unknown", "共享贴图": "shared" }));
        assert_eq!([library.of("UI"), library.of("界面")], [LibraryCategory::Characters, LibraryCategory::Interface]);
        assert_eq!((library.chosen("UI"), library.chosen("界面")), (Some(LibraryCategory::Characters), None));
        assert_eq!(library.of("共享贴图"), LibraryCategory::Shared);
    }

    #[test]
    fn tabs_are_there_without_folders_and_old_catch_all_folders_show_while_they_hold_mods() {
        let ids = |layout: &LibraryLayout| layout.tabs.iter().map(|tab| tab.id()).collect::<Vec<_>>();
        let tabs = ["characters", "npc", "weapons", "world", "interface", "utilities", "other"];
        assert_eq!(ids(&library("zzz", json!({})).layout([])), tabs);

        let waves = library(WUTHERING_WAVES, json!({ "千古洑流": "weapons", "云海之翼": "world.gliders", "旧选择": "world" }));
        let folders = [("今汐", 0), ("武器", 0), ("滑翔翼", 2), ("载具", 0), ("千古洑流", 0), ("云海之翼", 0), ("旧选择", 0)];
        let layout = waves.layout(folders);
        assert_eq!((ids(&layout), layout.folders.as_slice()), (tabs.to_vec(), &[0, 2, 4, 5, 6][..]));
        assert_eq!([waves.is_loose("滑翔翼"), waves.is_loose("云海之翼")], [true, false]);
        assert_eq!(waves.label_of("滑翔翼"), t!("characters.categories.loose"));
        assert_eq!(layout.kinds(LibraryCategory::World), WorldKind::ALL);
        assert!(layout.kinds(LibraryCategory::Weapons).is_empty());
        let places: Vec<_> = layout.places().into_iter().map(LibraryPlace::id).collect();
        assert!(places.contains(&"world.vehicles".to_owned()) && !places.contains(&"world".to_owned()));
        assert_eq!(["云海之翼", "旧选择", "载具"].map(|name| waves.place_of(name).id()), ["world.gliders", "world.scenes", "world.vehicles"]);
        assert_eq!(layout.new_folder_place(Some(LibraryCategory::World)), Some(WorldKind::Scenes.into()));

        // One kind only: no division. A folder the user filed elsewhere is one like any other.
        let zones = library("zzz", json!({ "武器": "characters" }));
        let layout = zones.layout([("大世界", 1), ("武器", 0)]);
        assert!(layout.kinds(LibraryCategory::World).is_empty());
        assert_eq!(layout.folders, [0, 1]);
        assert_eq!(layout.setting(zones.place_of("大世界")), LibraryCategory::World.into());
        assert_eq!(layout.heading(zones.place_of("大世界"), false), None);

        // Endfield keeps the tabs of the folders it has, under their own names.
        let endfield = library(ENDFIELD, json!({}));
        let layout = endfield.layout([("佩丽卡", 0), ("UI", 0)]);
        assert_eq!((ids(&layout), layout.folders.as_slice()), (vec!["characters", "interface"], &[0, 1][..]));
        assert_eq!(endfield.label_of("UI"), "UI");
    }

    #[test]
    fn a_choice_follows_a_renamed_folder() {
        let _exclusive = crate::support::testing::exclusive();
        let mut library = LibraryCategories::load("categories-x").unwrap();
        library.assign("翼", Some(WorldKind::Gliders));
        library.assign("剑", Some(LibraryCategory::Weapons));
        library.rename("翼", Some("新翼"));
        library.rename("剑", None);
        library.rename("武器", Some("长剑"));
        library.rename("某人", Some("别人"));
        let chosen = LibraryCategories::load("categories-x").unwrap().chosen;
        assert_eq!(Value::from(chosen), json!({ "新翼": "world.gliders", "长剑": "weapons" }));
    }
}
