//! The character list: what it remembers per game, and its order.

use std::cmp::Reverse;

use super::{categories::LibraryLayout, loaders::LoaderFilter, or_default, search::Searchable};
use crate::{
    characters::directories::{CharacterSummary, ModCounts},
    prelude::*,
    support::collate,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CharacterSort {
    /// Often used characters first, or the order the user dragged them into.
    #[default]
    Common,
    Name,
    ModCount,
}

impl CharacterSort {
    pub fn id(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Name => "name",
            Self::ModCount => "modCount",
        }
    }

    pub fn from_id(id: &str) -> Self {
        [Self::Name, Self::ModCount].into_iter().find(|sort| sort.id() == id).unwrap_or_default()
    }
}

/// How the user arranged the characters of a game.
#[derive(Clone, Debug, Default)]
pub struct CharacterPreferences {
    game_id: String,
    pub sort: CharacterSort,
    /// Characters without Mods are listed too.
    pub show_all: bool,
    /// The characters were dragged into an order, which the service saves.
    pub custom_order: bool,
    pinned: Vec<String>,
    /// How often each character was used.
    usage: Map<String, Value>,
}

impl CharacterPreferences {
    pub fn load(game_id: &str) -> Self {
        let game_id = or_default(game_id).to_owned();
        let key = |name: &str| format!("charview-{name}-{game_id}");
        Self {
            sort: CharacterSort::from_id(&prefs::get(&key("sort")).unwrap_or_default()),
            show_all: prefs::flag(&key("show-all-characters"), true),
            custom_order: prefs::flag(&key("custom-order"), false),
            pinned: prefs::json(&key("pinned")).unwrap_or_default(),
            usage: prefs::json(&key("usage")).unwrap_or_default(),
            game_id,
        }
    }

    fn key(&self, name: &str) -> String {
        format!("charview-{name}-{}", self.game_id)
    }

    pub fn set_sort(&mut self, sort: CharacterSort) {
        self.sort = sort;
        prefs::set(&self.key("sort"), sort.id());
    }

    pub fn set_show_all(&mut self, show_all: bool) {
        self.show_all = show_all;
        prefs::set_flag(&self.key("show-all-characters"), show_all);
    }

    /// Call it after the dragged order was saved.
    pub fn set_custom_order(&mut self) {
        self.custom_order = true;
        prefs::set_flag(&self.key("custom-order"), true);
    }

    pub fn is_pinned(&self, name: &str) -> bool {
        self.pinned.iter().any(|pinned| pinned == name)
    }

    /// Pins or releases a character and returns whether it is pinned now.
    pub fn toggle_pinned(&mut self, name: &str) -> bool {
        let pinned = !self.is_pinned(name);
        self.pinned.retain(|other| other != name);
        if pinned {
            self.pinned.push(name.into());
        }
        prefs::set_json(&self.key("pinned"), &self.pinned);
        pinned
    }

    fn usage(&self, name: &str) -> i64 {
        self.usage.get(name).and_then(Value::as_f64).unwrap_or(0.) as i64
    }

    /// Counts a use of a character. The list takes it into account when it is next opened.
    pub fn record_usage(game_id: &str, name: &str, times: usize) {
        if times == 0 {
            return;
        }
        let mut preferences = Self::load(game_id);
        let count = preferences.usage(name) + times as i64;
        preferences.usage.insert(name.into(), count.into());
        prefs::set_json(&preferences.key("usage"), &preferences.usage);
    }
}

/// The characters prepared for searching, in the order of the list.
#[derive(Clone, Debug, Default)]
pub struct CharacterIndex(Vec<Searchable>);

impl CharacterIndex {
    pub fn new(characters: &[CharacterSummary]) -> Self {
        let searchable =
            |item: &CharacterSummary| Searchable::new(&item.name, item.search_terms.iter().map(String::as_str));
        Self(characters.iter().map(searchable).collect())
    }

    /// The positions a search finds, all for an empty text.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = super::search::normalize(query);
        (0..self.0.len()).filter(|index| self.matches(*index, &query)).collect()
    }

    fn matches(&self, index: usize, query: &str) -> bool {
        query.is_empty() || self.0.get(index).is_some_and(|item| item.matches(query))
    }
}

/// A row of the list: the position of the character and its counts under the loader filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharacterRow {
    pub index: usize,
    pub counts: ModCounts,
}

/// What the character list shows.
#[derive(Clone, Copy)]
pub struct CharacterListOptions<'a> {
    pub preferences: &'a CharacterPreferences,
    pub sort: CharacterSort,
    /// Characters without Mods too. A loader's own filter never shows them.
    pub show_empty: bool,
    pub loaders: &'a LoaderFilter,
    pub query: &'a str,
    /// Characters with Mods before those without, also before pinned ones. Arknights lists all operators.
    pub filled_first: bool,
}

/// The rows of the list. `belongs` picks the characters of the open category.
pub fn arrange(
    characters: &[CharacterSummary],
    index: &CharacterIndex,
    options: &CharacterListOptions,
    belongs: impl Fn(&CharacterSummary) -> bool,
) -> Vec<CharacterRow> {
    let query = super::search::normalize(options.query);
    let show_empty = options.show_empty && options.loaders.filter.is_empty();
    let mut rows: Vec<_> = characters
        .iter()
        .enumerate()
        .filter(|(_, item)| belongs(item))
        .map(|(position, item)| CharacterRow { index: position, counts: options.loaders.counts(item.counts, &item.loaders) })
        .filter(|row| (show_empty || row.counts.mod_count > 0) && index.matches(row.index, &query))
        .collect();
    let name = |row: &CharacterRow| characters[row.index].name.as_str();
    let front = |row: &CharacterRow| {
        (options.filled_first && row.counts.mod_count == 0, !options.preferences.is_pinned(name(row)))
    };
    match options.sort {
        CharacterSort::Common if options.preferences.custom_order => rows.sort_by_key(front),
        CharacterSort::Common => rows.sort_by_key(|row| (front(row), Reverse(options.preferences.usage(name(row))))),
        CharacterSort::Name => {
            rows.sort_by(|left, right| front(left).cmp(&front(right)).then_with(|| collate::compare(name(left), name(right))));
        }
        CharacterSort::ModCount => rows.sort_by(|left, right| {
            (front(left), Reverse(left.counts.mod_count))
                .cmp(&(front(right), Reverse(right.counts.mod_count)))
                .then_with(|| collate::compare(name(left), name(right)))
        }),
    }
    rows
}

/// The rows of the rail beside a character's Mods: everything a search finds, else the characters
/// with Mods and the open one, pinned ones first. The order does not follow the counts, so a row
/// never jumps away from the pointer while Mods are switched.
pub fn rail(
    characters: &[CharacterSummary],
    index: &CharacterIndex,
    preferences: &CharacterPreferences,
    loaders: &LoaderFilter,
    query: &str,
    selected: &str,
    belongs: impl Fn(&CharacterSummary) -> bool,
) -> Vec<CharacterRow> {
    let query = super::search::normalize(query);
    let mut rows: Vec<_> = characters
        .iter()
        .enumerate()
        .filter(|(_, item)| belongs(item))
        .map(|(position, item)| CharacterRow { index: position, counts: loaders.counts(item.counts, &item.loaders) })
        .filter(|row| {
            if query.is_empty() {
                row.counts.mod_count > 0 || characters[row.index].name == selected
            } else {
                index.matches(row.index, &query)
            }
        })
        .collect();
    if query.is_empty() {
        rows.sort_by_key(|row| !preferences.is_pinned(&characters[row.index].name));
    }
    rows
}

/// The rows of the in-game window: the characters on screen now, then the pinned ones, then the
/// others by the tab they are under and in the order of the service. The open one is listed even
/// without Mods.
pub fn in_game(
    characters: &[CharacterSummary],
    preferences: &CharacterPreferences,
    loaders: &LoaderFilter,
    show_empty: bool,
    selected: &str,
    on_screen: impl Fn(&str) -> bool,
    layout: &LibraryLayout,
) -> Vec<CharacterRow> {
    let mut rows: Vec<_> = characters
        .iter()
        .enumerate()
        .map(|(position, item)| CharacterRow { index: position, counts: loaders.counts(item.counts, &item.loaders) })
        .filter(|row| show_empty || row.counts.mod_count > 0 || characters[row.index].name == selected)
        .collect();
    rows.sort_by_cached_key(|row| {
        let CharacterSummary { name, place, .. } = &characters[row.index];
        let tab = place.as_ref().and_then(|place| layout.tabs().position(|tab| tab == place.tab));
        (!on_screen(name), !preferences.is_pinned(name), tab)
    });
    rows
}

/// The characters offered for a Mod being imported or moved: pinned ones, then often used ones.
pub fn picker(
    characters: &[CharacterSummary],
    index: &CharacterIndex,
    preferences: &CharacterPreferences,
    query: &str,
) -> Vec<usize> {
    let query = super::search::normalize(query);
    let mut found: Vec<_> = (0..characters.len()).filter(|position| index.matches(*position, &query)).collect();
    found.sort_by_key(|position| {
        let name = &characters[*position].name;
        (!preferences.is_pinned(name), Reverse(preferences.usage(name)))
    });
    found
}

/// The names after one was dropped on another, which moves aside. Nothing when nothing changes.
pub fn move_name(names: &[String], dragged: &str, target: &str) -> Option<Vec<String>> {
    let position = |name: &str| names.iter().position(|other| other == name);
    let (from, to) = (position(dragged)?, position(target)?);
    if from == to {
        return None;
    }
    let mut names = names.to_vec();
    let name = names.remove(from);
    names.insert(to, name);
    Some(names)
}

/// Where a name is put: right before another one or right after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    Before(&'a str),
    After(&'a str),
}

/// The names with one of them beside another. Nothing when nothing changes. Names between the two
/// that are not on the screen keep their place.
pub fn place_name(names: &[String], moved: &str, place: Place) -> Option<Vec<String>> {
    let mut placed: Vec<_> = names.iter().filter(|name| *name != moved).cloned().collect();
    let position = |other: &str| placed.iter().position(|name| name == other);
    let at = match place {
        Place::Before(other) => position(other)?,
        Place::After(other) => position(other)? + 1,
    };
    if placed.len() == names.len() {
        return None;
    }
    placed.insert(at, moved.to_owned());
    (placed != names).then_some(placed)
}

/// Stands in for a missing cover. Compound Latin names stay distinguishable.
pub fn cover_initials(name: &str) -> String {
    let mut initials = String::new();
    let mut letters = name.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter.is_ascii_uppercase() && letters.peek().is_some_and(char::is_ascii_lowercase) && initials.len() < 3 {
            initials.push(letter);
        }
    }
    if initials.len() > 1 { initials } else { name.chars().take(1).flat_map(char::to_uppercase).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        characters::shelves::{LibraryShelves, LibraryTab, Place as Shelf},
        view::loaders::tests::loader,
    };

    fn character(name: &str, mods: usize, enabled: usize) -> CharacterSummary {
        let counts = |mod_count, enabled_count| ModCounts { mod_count, enabled_count };
        let half = crate::characters::directories::LoaderCounts { loader: "eff".into(), counts: counts(mods / 2, enabled) };
        CharacterSummary {
            name: name.into(),
            counts: counts(mods, enabled),
            loaders: vec![half],
            search_terms: vec![format!("alias of {name}")],
            ..Default::default()
        }
    }

    #[test]
    fn the_list_puts_pinned_characters_first_and_then_follows_the_chosen_order() {
        let characters =
            [character("陈千语", 1, 0), character("Amy", 0, 0), character("余烬", 4, 2), character("安可", 4, 0), character("别礼", 2, 0)];
        let index = CharacterIndex::new(&characters);
        let mut preferences = CharacterPreferences {
            pinned: vec!["别礼".into()],
            usage: json!({ "余烬": 5, "陈千语": 1 }).as_object().unwrap().clone(),
            ..Default::default()
        };
        let mut loaders = LoaderFilter::default();
        let names = |preferences: &CharacterPreferences, loaders: &LoaderFilter, sort, query| {
            let options =
                CharacterListOptions { preferences, sort, show_empty: true, loaders, query, filled_first: false };
            let rows = arrange(&characters, &index, &options, |_| true);
            rows.iter().map(|row| characters[row.index].name.as_str()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(&preferences, &loaders, CharacterSort::Common, ""), "别礼 余烬 陈千语 Amy 安可");
        assert_eq!(names(&preferences, &loaders, CharacterSort::Name, ""), "别礼 安可 陈千语 余烬 Amy");
        assert_eq!(names(&preferences, &loaders, CharacterSort::ModCount, ""), "别礼 安可 余烬 陈千语 Amy");
        assert_eq!(names(&preferences, &loaders, CharacterSort::Name, " YU jin"), "余烬");
        preferences.custom_order = true;
        assert_eq!(names(&preferences, &loaders, CharacterSort::Common, ""), "别礼 陈千语 Amy 余烬 安可");
        loaders = LoaderFilter { loaders: vec![loader("efmr", true, true), loader("eff", false, false)], filter: "eff".into() };
        assert_eq!(names(&preferences, &loaders, CharacterSort::Common, ""), "别礼 余烬 安可");

        let rail = |query, selected| {
            let rows = rail(&characters, &index, &preferences, &LoaderFilter::default(), query, selected, |_| true);
            rows.iter().map(|row| row.index).collect::<Vec<_>>()
        };
        assert_eq!(rail("", "Amy"), [4, 0, 1, 2, 3]);
        assert_eq!(rail("aliasofamy", ""), [1]);
        assert_eq!(picker(&characters, &index, &preferences, ""), [4, 2, 0, 1, 3]);
        let in_game = |show_empty, selected| {
            let loaders = LoaderFilter::default();
            let place = |name: &str| Some(Shelf::tab(if name == "陈千语" { "NPC" } else { "角色" }));
            let filed: Vec<_> =
                characters.iter().map(|row| CharacterSummary { place: place(&row.name), ..row.clone() }).collect();
            let tab = |name: &str| LibraryTab { name: name.into(), kinds: None };
            let layout = LibraryLayout::new(&LibraryShelves { tabs: vec![tab("角色"), tab("NPC")], sorted: true });
            let rows = in_game(&filed, &preferences, &loaders, show_empty, selected, |name| name == "安可", &layout);
            rows.iter().map(|row| row.index).collect::<Vec<_>>()
        };
        assert_eq!(in_game(false, ""), [3, 4, 2, 0]);
        assert_eq!(in_game(false, "Amy"), [3, 4, 1, 2, 0]);
        assert_eq!(in_game(true, ""), [3, 4, 1, 2, 0]);
    }

    #[test]
    fn dropping_a_name_moves_the_target_aside() {
        let names = ["a", "b", "c"].map(str::to_owned);
        assert_eq!(move_name(&names, "a", "c").unwrap(), ["b", "c", "a"]);
        assert_eq!(move_name(&names, "c", "a").unwrap(), ["c", "a", "b"]);
        assert_eq!(move_name(&names, "a", "x"), None);
        assert_eq!(place_name(&names, "c", Place::Before("a")).unwrap(), ["c", "a", "b"]);
        assert_eq!(place_name(&names, "a", Place::After("b")).unwrap(), ["b", "a", "c"]);
        assert_eq!(place_name(&names, "a", Place::Before("b")), None);
        assert_eq!(place_name(&names, "x", Place::Before("b")), None);
        assert_eq!(["ModularFollowMe", "NPC", "amy", "陈千语", ""].map(cover_initials), ["MFM", "N", "A", "陈", ""]);
    }
}
