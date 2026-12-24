//! The tabs of a library, and the folders below them.
//!
//! A folder is `Mods/<name>`. Which tab it is under comes from its name or from what the user
//! chose, never from where it lies, and filing it elsewhere never changes the folder. Only whole
//! names are recognised: a character called `UI-chan` stays a character.

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::{games::definitions, prelude::*};

/// A tab, and a section while all tabs are on view.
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

    /// The kinds a tab can be divided into.
    fn kinds(self) -> &'static [LibraryKind] {
        if self == Self::World { &LibraryKind::ALL } else { &[] }
    }
}

/// What the folders of [`LibraryCategory::World`] hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LibraryKind {
    Scenes,
    Gliders,
    Vehicles,
}

impl LibraryKind {
    const ALL: [Self; 3] = [Self::Scenes, Self::Gliders, Self::Vehicles];

    fn id(self) -> &'static str {
        match self {
            Self::Scenes => "scenes",
            Self::Gliders => "gliders",
            Self::Vehicles => "vehicles",
        }
    }

    pub fn label(self) -> String {
        t!(format!("characters.kinds.{}", self.id()))
    }
}

/// Where a folder is filed: a tab, and its kind where the tab has kinds. Without a kind it stands
/// for the whole tab, the way a library offers a tab it does not divide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LibraryPlace {
    pub category: LibraryCategory,
    pub kind: Option<LibraryKind>,
}

impl From<LibraryCategory> for LibraryPlace {
    fn from(category: LibraryCategory) -> Self {
        Self { category, kind: None }
    }
}

impl From<LibraryKind> for LibraryPlace {
    fn from(kind: LibraryKind) -> Self {
        Self { category: LibraryCategory::World, kind: Some(kind) }
    }
}

impl LibraryPlace {
    /// `weapons` or `world.gliders`, the form preferences keep.
    pub fn id(self) -> String {
        let kind = self.kind.map(|kind| format!(".{}", kind.id())).unwrap_or_default();
        format!("{}{kind}", self.category.id())
    }

    fn from_id(id: &str) -> Option<Self> {
        let (category, kind) = id.split_once('.').map_or((id, None), |(category, kind)| (category, Some(kind)));
        let category = LibraryCategory::ALL.into_iter().find(|known| known.id() == category)?;
        let Some(kind) = kind else { return Some(category.into()) };
        let kind = category.kinds().iter().copied().find(|known| known.id() == kind)?;
        Some(kind.into())
    }

    /// The place on its own: `武器`, or `场景与载具 · 滑翔翼` where the tab has kinds.
    pub fn label(self) -> String {
        match self.kind {
            Some(kind) => format!("{} · {}", self.category.label(), kind.label()),
            None => self.category.label(),
        }
    }

    /// Where a folder's name puts it, nothing for a character.
    fn of_name(name: &str) -> Option<Self> {
        let name = ComposingNormalizerBorrowed::new_nfkc().normalize(name.trim()).to_lowercase();
        let place = match name.as_str() {
            "npc" | "npcs" | "非玩家角色" | "剧情人物" => LibraryCategory::Npc.into(),
            "武器" | "武器皮肤" | "光锥" | "weapon" | "weapons" | "light cones" => {
                LibraryCategory::Weapons.into()
            }
            "大世界" | "世界" | "地图" | "场景" | "world" | "environment" => LibraryKind::Scenes.into(),
            "滑翔翼" | "风之翼" | "glider" | "gliders" => LibraryKind::Gliders.into(),
            "载具" | "vehicle" | "vehicles" => LibraryKind::Vehicles.into(),
            "ui" | "hud" | "界面" | "用户界面" | "interface" => LibraryCategory::Interface.into(),
            "通用" | "公用" | "公共" | "共享" | "通用资源" | "公用资源" | "公共资源" | "共享资源" | "模块依赖"
            | "依赖" | "common" | "shared" | "dependencies" | "modularfollow" | "modularmenufocus"
            | "modularpalette" => LibraryCategory::Shared.into(),
            "功能" | "功能性" | "工具" | "功能模组" | "utilities" | "utility" => {
                LibraryCategory::Utilities.into()
            }
            "其他" | "其它" | "杂项" | "未分类" | "other" | "others" | "misc" => LibraryCategory::Other.into(),
            _ => return None,
        };
        Some(place)
    }
}

/// The folders from before there were tabs. Everything that is no character went into one of them,
/// so they stand for their tab now: what lies in them is in no folder of its own yet.
const LOOSE: [&str; 9] = ["NPC", "武器", "光锥", "大世界", "滑翔翼", "载具", "UI", "功能", "其他"];

/// The kinds a game divides its tabs into even while they are empty.
fn kinds_of_game(game_id: &str) -> &'static [LibraryKind] {
    match game_id {
        "wuthering-waves" => &[LibraryKind::Scenes, LibraryKind::Gliders, LibraryKind::Vehicles],
        "genshin-impact" => &[LibraryKind::Scenes, LibraryKind::Gliders],
        "neverness-to-everness" => &[LibraryKind::Scenes, LibraryKind::Vehicles],
        _ => &[],
    }
}

/// The places of the folders of one game, with those the user chose by hand.
#[derive(Clone, Debug, Default)]
pub struct LibraryCategories {
    game_id: String,
    chosen: Map<String, Value>,
}

/// What a library shows. Rows are positions in the list it was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryLayout {
    /// The folders on view. One that only stands for its tab is there while it holds Mods.
    pub rows: Vec<usize>,
    /// The tabs beside the one for everything. They are there without folders too.
    pub tabs: Vec<LibraryCategory>,
    /// Where a folder can be put, in the order menus offer it.
    pub places: Vec<LibraryPlace>,
}

impl LibraryLayout {
    /// The kinds a tab is divided into, none for a tab with a single one.
    pub fn kinds(&self, tab: LibraryCategory) -> Vec<LibraryPlace> {
        self.places.iter().copied().filter(|place| place.category == tab && place.kind.is_some()).collect()
    }

    /// A tab the library has, or everything.
    pub fn tab(&self, wanted: Option<LibraryCategory>) -> Option<LibraryCategory> {
        wanted.filter(|tab| self.tabs.contains(tab))
    }

    /// Where a folder made on a tab goes. Nothing leaves it to the folder's name.
    pub fn place_for_new(&self, tab: Option<LibraryCategory>) -> Option<LibraryPlace> {
        self.places.iter().copied().find(|place| Some(place.category) == tab)
    }

    /// A place as the menus offer it: without its kind where the tab is not divided.
    pub fn offered(&self, place: LibraryPlace) -> LibraryPlace {
        if self.places.contains(&place) { place } else { place.category.into() }
    }
}

impl LibraryCategories {
    /// Nothing for Arknights, whose library has categories of its own.
    pub fn load(game_id: &str) -> Option<Self> {
        if game_id.is_empty() || game_id == definitions::ARKNIGHTS {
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

    /// Endfield's library was arranged by hand: its tabs still follow the folders there are, each
    /// under its own name.
    fn follows_folders(&self) -> bool {
        self.game_id == definitions::ENDFIELD
    }

    fn choice(&self, name: &str) -> Option<&str> {
        self.chosen.get(name).and_then(Value::as_str).filter(|id| !id.is_empty())
    }

    /// The user filed this folder by hand.
    pub fn is_chosen(&self, name: &str) -> bool {
        self.choice(name).is_some()
    }

    pub fn place_of(&self, name: &str) -> LibraryPlace {
        let named = LibraryPlace::of_name(name);
        let Some(chosen) = self.choice(name).and_then(LibraryPlace::from_id) else { return named.unwrap_or_default() };
        match chosen.category.kinds() {
            // Chosen before the tab had kinds.
            [first, ..] if chosen.kind.is_none() => {
                named.filter(|named| named.category == chosen.category).unwrap_or((*first).into())
            }
            _ => chosen,
        }
    }

    pub fn of(&self, name: &str) -> LibraryCategory {
        self.place_of(name).category
    }

    /// The place the menu of a folder marks. Nothing while its name decides.
    pub fn chosen_place(&self, layout: &LibraryLayout, name: &str) -> Option<LibraryPlace> {
        self.is_chosen(name).then(|| layout.offered(self.place_of(name)))
    }

    /// The folder holds Mods of its tab that are in no folder of their own.
    pub fn is_loose(&self, name: &str) -> bool {
        !self.follows_folders() && LOOSE.contains(&name) && !self.is_chosen(name)
    }

    /// The name on a folder's card.
    pub fn label_of(&self, name: &str) -> String {
        if self.is_loose(name) { t!("characters.categories.loose") } else { name.to_owned() }
    }

    /// What the library shows of its folders, each given by its name and the number of its Mods.
    pub fn layout<'a>(&self, folders: impl IntoIterator<Item = (&'a str, usize)>) -> LibraryLayout {
        let shown = folders.into_iter().enumerate().filter(|(_, (name, mods))| *mods > 0 || !self.is_loose(name));
        let (rows, used): (Vec<usize>, Vec<LibraryPlace>) =
            shown.map(|(row, (name, _))| (row, self.place_of(name))).unzip();
        let is_used = |tab: LibraryCategory| used.iter().any(|place| place.category == tab);
        let tabs = LibraryCategory::ALL.into_iter().filter(|tab| match tab {
            LibraryCategory::Characters => true,
            LibraryCategory::Shared => is_used(*tab),
            _ => !self.follows_folders() || is_used(*tab),
        });
        let own = kinds_of_game(&self.game_id);
        let is_shown =
            |kind: LibraryKind| own.contains(&kind) || !self.follows_folders() && used.contains(&kind.into());
        let places = LibraryCategory::ALL.into_iter().flat_map(|tab| {
            let kinds = tab.kinds().iter().copied().filter(|kind| is_shown(*kind));
            let kinds: Vec<LibraryPlace> = kinds.map(Into::into).collect();
            if kinds.len() > 1 { kinds } else { vec![tab.into()] }
        });
        LibraryLayout { tabs: tabs.collect(), places: places.collect(), rows }
    }

    /// The positions of the folders of each tab that has any, in the order of the tabs.
    pub fn sections<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<(LibraryCategory, Vec<usize>)> {
        let mut sections = LibraryCategory::ALL.map(|kind| (kind, Vec::new()));
        for (index, name) in names.into_iter().enumerate() {
            sections[self.of(name) as usize].1.push(index);
        }
        sections.into_iter().filter(|section| !section.1.is_empty()).collect()
    }

    /// The positions of a tab's folders under each of its kinds, also those without any. A tab
    /// that is not divided is a single group. Folders of other tabs are left out.
    pub fn groups<'a>(
        &self,
        layout: &LibraryLayout,
        tab: LibraryCategory,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Vec<(LibraryPlace, Vec<usize>)> {
        let places = layout.places.iter().filter(|place| place.category == tab);
        let mut groups: Vec<_> = places.map(|place| (*place, Vec::new())).collect();
        for (index, name) in names.into_iter().enumerate() {
            let place = layout.offered(self.place_of(name));
            if let Some(group) = groups.iter_mut().find(|group| group.0 == place) {
                group.1.push(index);
            }
        }
        groups
    }

    /// Files a folder. `None` goes back to what its name says.
    pub fn assign(&mut self, name: &str, place: Option<LibraryPlace>) {
        match place {
            Some(place) => {
                self.chosen.insert(name.into(), place.id().into());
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
        if !was_chosen && (next.is_none() || place.category == LibraryCategory::Characters) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use LibraryCategory::*;

    fn library(game_id: &str, chosen: Value) -> LibraryCategories {
        let Value::Object(chosen) = chosen else { panic!() };
        LibraryCategories { game_id: game_id.into(), chosen }
    }

    #[test]
    fn only_whole_names_say_a_tab_and_a_choice_wins() {
        let mut library = library("zzz", json!({}));
        let names = ["UI", "小刻", "通用资源", "模块依赖", "米米诺", "大世界", "功能", "其他", "ＮＰＣ", "UI-chan"];
        let sections = library.sections(names);
        let tabs: Vec<_> = sections.iter().map(|section| section.0).collect();
        assert_eq!(tabs, [Characters, Npc, World, Interface, Shared, Utilities, Other]);
        assert_eq!(sections[0].1, [1, 4, 9]);
        assert_eq!(sections[4].1, [2, 3]);
        assert_eq!([library.of("光锥"), library.of("ModularFollow")], [Weapons, Shared]);
        library.chosen = json!({ "UI": "characters", "界面": "unknown" }).as_object().unwrap().clone();
        assert_eq!([library.of("UI"), library.of("界面")], [Characters, Interface]);
    }

    #[test]
    fn tabs_are_there_without_folders_and_old_folders_only_while_they_hold_mods() {
        let every = [Characters, Npc, Weapons, World, Interface, Utilities, Other];
        let empty = library("zzz", json!({})).layout([]);
        assert_eq!(empty.tabs, every);
        assert_eq!((empty.tab(Some(Shared)), empty.tab(Some(World))), (None, Some(World)));

        let chosen = json!({ "千古洑流": "weapons", "云海之翼": "world.gliders", "旧选择": "world" });
        let waves = library("wuthering-waves", chosen);
        let names = ["今汐", "武器", "滑翔翼", "载具", "千古洑流", "云海之翼", "旧选择"];
        let layout = waves.layout(names.map(|name| (name, if name == "滑翔翼" { 2 } else { 0 })));
        assert_eq!((layout.tabs.as_slice(), layout.rows.as_slice()), (every.as_slice(), [0, 2, 4, 5, 6].as_slice()));
        assert!(waves.is_loose("滑翔翼") && !waves.is_loose("云海之翼"));
        let kinds: Vec<_> = layout.kinds(World).iter().map(|place| place.id()).collect();
        assert_eq!(kinds, ["world.scenes", "world.gliders", "world.vehicles"]);
        assert!(layout.kinds(Weapons).is_empty() && !layout.places.contains(&World.into()));
        let places = ["云海之翼", "旧选择", "载具"].map(|name| waves.place_of(name).id());
        assert_eq!(places, ["world.gliders", "world.scenes", "world.vehicles"]);
        assert_eq!(layout.place_for_new(Some(World)), Some(LibraryKind::Scenes.into()));
        assert_eq!((layout.place_for_new(Some(Npc)), layout.place_for_new(None)), (Some(Npc.into()), None));
        assert_eq!(waves.chosen_place(&layout, "旧选择"), Some(LibraryKind::Scenes.into()));
        assert_eq!(waves.chosen_place(&layout, "载具"), None);
        let groups = waves.groups(&layout, World, names);
        assert_eq!(groups.into_iter().map(|group| group.1).collect::<Vec<_>>(), [vec![6], vec![2, 5], vec![3]]);
    }

    #[test]
    fn a_single_kind_does_not_divide_a_tab() {
        let zenless = library("zzz", json!({ "武器": "characters", "某地": "world.scenes" }));
        let layout = zenless.layout([("大世界", 1), ("武器", 0), ("某地", 0)]);
        assert_eq!((layout.rows.as_slice(), layout.kinds(World).len()), ([0, 1, 2].as_slice(), 0));
        assert_eq!(zenless.chosen_place(&layout, "某地"), Some(World.into()));
        assert_eq!(zenless.groups(&layout, World, ["大世界", "武器", "某地"]), [(World.into(), vec![0, 2])]);
    }

    #[test]
    fn endfield_keeps_the_tabs_of_its_folders_under_their_own_names() {
        let endfield = library("endfield", json!({}));
        let layout = endfield.layout([("佩丽卡", 0), ("UI", 0)]);
        assert_eq!(layout.tabs, [Characters, Interface]);
        assert_eq!((layout.rows, endfield.label_of("UI")), (vec![0, 1], "UI".to_owned()));
    }

    #[test]
    fn a_choice_follows_a_renamed_folder() {
        let _exclusive = crate::support::testing::exclusive();
        let mut library = LibraryCategories::load("categories-x").unwrap();
        library.assign("翼", Some(LibraryKind::Gliders.into()));
        library.assign("剑", Some(Weapons.into()));
        library.rename("翼", Some("新翼"));
        library.rename("剑", None);
        library.rename("武器", Some("长剑"));
        library.rename("某人", Some("别人"));
        let chosen = LibraryCategories::load("categories-x").unwrap().chosen;
        assert_eq!(Value::from(chosen), json!({ "新翼": "world.gliders", "长剑": "weapons" }));
    }

    #[test]
    fn a_library_opens_with_the_games_groups_and_they_lead_to_the_tabs() {
        use crate::characters::{catalog::CharacterConfig, catalog_source::missing_groups};
        let games = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runtime-resources/games");
        let library = library("zzz", json!({}));
        let folders = [
            "genshin-impact",
            "wuwa",
            "zzz",
            "honkai-star-rail",
            "endfield",
            "neverness-to-everness",
            "silver-palace",
            "azur-promilia",
        ];
        for game in folders {
            let config: CharacterConfig =
                crate::json_store::read(&games.join(game).join("character-config.json")).unwrap();
            let roster = config.default_characters;
            for tab in [Characters, Npc, Weapons, World, Interface, Utilities] {
                assert!(roster.iter().any(|name| library.of(name) == tab), "{game}: {tab:?}");
            }
            assert_eq!(missing_groups(&[], &roster), roster);
            let groups: Vec<_> = roster.iter().filter(|name| library.of(name) != Characters).cloned().collect();
            assert_eq!(missing_groups(&roster[..1], &roster), groups, "{game}");
            assert!(missing_groups(&[roster[0].clone(), "NPC".into()], &roster).is_empty());
        }
    }
}
