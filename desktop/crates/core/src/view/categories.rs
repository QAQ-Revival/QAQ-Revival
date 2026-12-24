//! The tabs of a library, the kinds below one, and the folders in them.
//!
//! All of it lies that way on disk and comes with the character list
//! (`characters::shelves`). Here it only gets its names and its order on the page.

use crate::{
    characters::{directories::CharacterSummary, shelves::CHARACTERS},
    prelude::*,
};

pub use crate::characters::shelves::{LibraryShelves, LibraryTab, Place};

/// The tabs every library starts with have a name in each language. Others are called what their
/// folder is.
const TABS: [(&str, &str); 8] = [
    (CHARACTERS, "characters"),
    ("NPC", "npc"),
    ("武器", "weapons"),
    ("场景与载具", "world"),
    ("界面", "interface"),
    ("公用", "shared"),
    ("功能", "utilities"),
    ("其他", "other"),
];
const KINDS: [(&str, &str); 3] = [("大世界", "scenes"), ("滑翔翼", "gliders"), ("载具", "vehicles")];

fn named(name: &str, known: &[(&str, &str)], section: &str) -> String {
    match known.iter().find(|entry| entry.0 == name) {
        Some((_, key)) => t!(format!("characters.{section}.{key}")),
        None => name.to_owned(),
    }
}

/// The name of a tab.
pub fn tab_label(tab: &str) -> String {
    named(tab, &TABS, "categories")
}

/// The name of a place under its tab: that of its kind, or the tab's where it has none.
pub fn heading(place: &Place) -> String {
    match &place.kind {
        Some(kind) => named(kind, &KINDS, "kinds"),
        None => tab_label(&place.tab),
    }
}

/// A place on its own: `武器`, or `场景与载具 · 滑翔翼` where the tab has kinds.
pub fn label(place: &Place) -> String {
    match place.kind {
        Some(_) => format!("{} · {}", tab_label(&place.tab), heading(place)),
        None => tab_label(&place.tab),
    }
}

/// The name on a folder's card. A folder from before there were tabs held everything of one kind.
pub fn character_label(character: &CharacterSummary) -> String {
    if character.loose { t!("characters.categories.loose") } else { character.name.clone() }
}

/// How a library is laid out on its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryLayout {
    tabs: Vec<LibraryTab>,
    /// Where a folder can be put, in the order menus offer it. Empty until the library is sorted on
    /// disk: there is nowhere else to go before.
    pub places: Vec<Place>,
}

fn places_of(tab: &LibraryTab) -> Vec<Place> {
    match &tab.kinds {
        Some(kinds) => kinds.iter().map(|kind| Place::kind(tab.name.as_str(), kind.as_str())).collect(),
        None => vec![Place::tab(tab.name.as_str())],
    }
}

impl LibraryLayout {
    pub fn new(library: &LibraryShelves) -> Self {
        let places = if library.sorted { library.tabs.iter().flat_map(places_of).collect() } else { Vec::new() };
        Self { tabs: library.tabs.clone(), places }
    }

    /// The tabs beside the one for everything. They are there without folders too.
    pub fn tabs(&self) -> impl Iterator<Item = &str> {
        self.tabs.iter().map(|tab| tab.name.as_str())
    }

    /// Every place of the library in the order of its tabs, also while nothing can be put there.
    pub fn shown_places(&self) -> impl Iterator<Item = Place> {
        self.tabs.iter().flat_map(places_of)
    }

    /// A tab the library has, or everything.
    pub fn tab<'a>(&self, wanted: Option<&'a str>) -> Option<&'a str> {
        wanted.filter(|wanted| self.tabs().any(|tab| tab == *wanted))
    }

    /// The kinds a tab is divided into, none for a tab without.
    pub fn kinds(&self, tab: &str) -> Vec<Place> {
        let tab = self.tabs.iter().find(|known| known.name == tab && known.kinds.is_some());
        tab.map(places_of).unwrap_or_default()
    }

    /// Where a folder made on a tab goes.
    pub fn place_for_new(&self, tab: Option<&str>) -> Option<&Place> {
        self.places.iter().find(|place| tab.is_none_or(|tab| place.tab == tab))
    }

    /// The positions of the folders of each tab that has any, in the order of the tabs.
    pub fn sections<'a>(&self, rows: impl IntoIterator<Item = &'a CharacterSummary>) -> Vec<(&str, Vec<usize>)> {
        let mut sections: Vec<(&str, Vec<usize>)> = self.tabs().map(|tab| (tab, Vec::new())).collect();
        for (index, row) in rows.into_iter().enumerate() {
            let place = row.place.as_ref();
            if let Some(section) = sections.iter_mut().find(|section| place.is_some_and(|place| place.tab == section.0))
            {
                section.1.push(index);
            }
        }
        sections.retain(|section| !section.1.is_empty());
        sections
    }

    /// The positions of a tab's folders under each of its kinds, also those without any. A tab
    /// without kinds is a single group of no kind. Folders of other tabs are left out.
    pub fn groups<'a>(
        &self,
        tab: &str,
        rows: impl IntoIterator<Item = &'a CharacterSummary>,
    ) -> Vec<(Option<Place>, Vec<usize>)> {
        let kinds = self.kinds(tab);
        let divided = !kinds.is_empty();
        let mut groups: Vec<(Option<Place>, Vec<usize>)> = if divided {
            kinds.into_iter().map(|kind| (Some(kind), Vec::new())).collect()
        } else {
            vec![(None, Vec::new())]
        };
        for (index, row) in rows.into_iter().enumerate() {
            let Some(place) = row.place.as_ref().filter(|place| place.tab == tab) else { continue };
            let wanted = divided.then_some(place);
            if let Some(group) = groups.iter_mut().find(|group| group.0.as_ref() == wanted) {
                group.1.push(index);
            }
        }
        groups
    }
}

/// Before the tabs were folders, the interface kept what the user had filed by hand, as
/// `{ "云海": "world.gliders" }`. Each folder with the place it was shown at.
pub(crate) fn former_places(saved: &Map<String, Value>) -> Vec<(String, Place)> {
    let name_of =
        |known: &[(&'static str, &str)], key: &str| known.iter().find(|entry| entry.1 == key).map(|entry| entry.0);
    let place = |choice: &str| {
        let (tab, kind) = choice.split_once('.').unwrap_or((choice, ""));
        let kind = name_of(&KINDS, kind).map(str::to_owned);
        Some(Place { tab: name_of(&TABS, tab)?.to_owned(), kind })
    };
    saved.iter().filter_map(|(name, choice)| Some((name.clone(), place(choice.as_str()?)?))).collect()
}

/// The preference [`former_places`] are kept in.
pub(crate) fn former_places_key(game_id: &str) -> String {
    format!("qaqr.library.categories.{game_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, place: Place) -> CharacterSummary {
        CharacterSummary { name: name.into(), place: Some(place), ..Default::default() }
    }

    #[test]
    fn the_page_shows_the_tabs_of_the_list() {
        let tab = |name: &str, kinds: Option<Vec<String>>| LibraryTab { name: name.into(), kinds };
        let kinds = Some(vec!["大世界".to_owned(), "滑翔翼".to_owned()]);
        let mut library = LibraryShelves {
            tabs: vec![tab("角色", None), tab("武器", None), tab("场景与载具", kinds), tab("宠物", None)],
            sorted: true,
        };
        let gliders = Place::kind("场景与载具", "滑翔翼");
        let rows = [row("今汐", Place::tab("角色")), row("云海", gliders.clone()), row("橘猫", Place::tab("宠物"))];
        let view = LibraryLayout::new(&library);
        assert_eq!(view.tabs().collect::<Vec<_>>(), ["角色", "武器", "场景与载具", "宠物"]);
        assert_eq!(view.sections(&rows), [("角色", vec![0]), ("场景与载具", vec![1]), ("宠物", vec![2])]);
        assert_eq!(view.kinds("场景与载具"), [Place::kind("场景与载具", "大世界"), gliders.clone()]);
        assert!(view.kinds("武器").is_empty());
        assert_eq!(view.places.len(), 5);
        assert_eq!((view.tab(Some("宠物")), view.tab(Some("没有")), view.tab(None)), (Some("宠物"), None, None));
        assert_eq!(view.place_for_new(Some("场景与载具")), Some(&Place::kind("场景与载具", "大世界")));
        assert_eq!(view.place_for_new(None), Some(&Place::tab("角色")));
        let groups = view.groups("场景与载具", &rows);
        assert_eq!(groups.into_iter().map(|group| group.1).collect::<Vec<_>>(), [vec![], vec![1]]);
        assert_eq!(view.groups("宠物", &rows), [(None, vec![2])]);
        assert_eq!([tab_label("武器"), heading(&gliders), tab_label("宠物")], ["武器", "滑翔翼", "宠物"]);
        assert_eq!(label(&gliders), format!("{} · 滑翔翼", tab_label("场景与载具")));

        library.sorted = false;
        let view = LibraryLayout::new(&library);
        assert!(view.places.is_empty() && view.place_for_new(Some("角色")).is_none());
        assert_eq!(view.kinds("场景与载具").len(), 2);
    }

    #[test]
    fn what_was_filed_by_hand_before_leads_to_folders() {
        let Value::Object(saved) = json!({
            "云海": "world.gliders", "剑": "weapons", "旧": "world", "无效": "constructor", "自动": "auto"
        }) else {
            panic!()
        };
        let expected = [
            ("云海", Place::kind("场景与载具", "滑翔翼")),
            ("剑", Place::tab("武器")),
            ("旧", Place::tab("场景与载具")),
        ];
        assert_eq!(former_places(&saved), expected.map(|(name, place)| (name.to_owned(), place)));
    }
}
