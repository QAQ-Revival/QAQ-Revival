//! Name cards, themes, backgrounds, music, sounds and all other things of the game that are
//! listed one by one, each a bundle of its own.

use std::{collections::HashMap, sync::Arc};

use indexmap::IndexMap;

use super::listed::{self, Section, Tab};
use crate::{
    games::arknights::{
        appearance::LibraryMod,
        story_index::{GameNames, StoryRef},
    },
    prelude::*,
    support::collate,
    view::search,
};

/// A row of the library: a thing of the game with the Mods for it.
pub trait Listed {
    fn id(&self) -> &str;
    fn title(&self) -> &str;
    fn mod_count(&self) -> usize;
    fn enabled_count(&self) -> usize;
}

impl<T: Listed> Listed for Arc<T> {
    fn id(&self) -> &str {
        (**self).id()
    }
    fn title(&self) -> &str {
        (**self).title()
    }
    fn mod_count(&self) -> usize {
        (**self).mod_count()
    }
    fn enabled_count(&self) -> usize {
        (**self).enabled_count()
    }
}

/// Which things are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    /// Everything the game has.
    #[default]
    Everything,
    WithMods,
    Enabled,
    Disabled,
}

impl Status {
    pub const ALL: [Self; 4] = [Self::Everything, Self::WithMods, Self::Enabled, Self::Disabled];

    pub fn allows(self, row: &impl Listed) -> bool {
        match self {
            Self::Everything => true,
            Self::WithMods => row.mod_count() > 0,
            Self::Enabled => row.enabled_count() > 0,
            Self::Disabled => row.mod_count() > 0 && row.enabled_count() == 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    /// What was opened last.
    #[default]
    Recent,
    ModCount,
    Name,
}

impl Sort {
    pub const ALL: [Self; 3] = [Self::Recent, Self::ModCount, Self::Name];
}

/// A thing that is one bundle of the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// `item:` and the key. Pages and the recent list know it by this.
    pub id: String,
    /// The logical path of its bundle, or `?` and a name for a resource of no known bundle.
    pub key: String,
    pub tab: Tab,
    pub section: Section,
    pub title: String,
    pub mods: Vec<Arc<LibraryMod>>,
    pub enabled: usize,
    /// What is inside a bundle that holds more than one thing.
    pub members: Vec<String>,
    search: String,
}

impl Listed for Item {
    fn id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn mod_count(&self) -> usize {
        self.mods.len()
    }
    fn enabled_count(&self) -> usize {
        self.enabled
    }
}

pub fn item_id(key: &str) -> String {
    format!("item:{}", key.to_lowercase())
}

/// The key in an [`item_id`].
pub fn item_key(id: &str) -> Option<&str> {
    id.strip_prefix("item:")
}

/// The key a Mod's subject is listed by. A Mod nothing is known of is a thing of its own.
pub fn subject_key(game_mod: &LibraryMod, key: &str) -> String {
    if key.is_empty() { format!("?{}/{}", game_mod.character_name, game_mod.mod_name) } else { key.to_owned() }
}

/// Whether a Mod gives this bundle now.
fn gives(game_mod: &LibraryMod, key: &str) -> bool {
    let mut parts = game_mod.bundles.iter().filter(|part| part.bundle.eq_ignore_ascii_case(key)).peekable();
    game_mod.enabled && (parts.peek().is_none() || parts.any(|part| part.enabled))
}

impl Item {
    pub fn new(key: &str, tab: Tab, names: &GameNames, title: Option<&str>) -> Option<Self> {
        let key = key.to_lowercase();
        let section = listed::item_section(&key, tab)?;
        let name = listed::listed_name(names, &key);
        let stem = listed::stem(&key);
        let title = if name.is_empty() { title.unwrap_or(stem).to_owned() } else { name };
        let members = names.members.get(&key).cloned().unwrap_or_default();
        let search = [title.as_str(), stem, &key, &members.join(" ")].map(search::normalize).join("\n");
        Some(Self { id: item_id(&key), key, tab, section, title, mods: Vec::new(), enabled: 0, members, search })
    }

    /// Whether the title is a name and not only that of the file.
    pub fn is_named(&self) -> bool {
        self.title != listed::stem(&self.key)
    }
}

/// The things the game lists, without Mods. The list only changes with the game.
pub fn from_game(bundles: &[String], names: &GameNames, refs: &IndexMap<String, StoryRef>) -> Vec<Arc<Item>> {
    let listed = bundles.iter().filter_map(|key| {
        let tab = listed::file_tab(key, None, Some(refs));
        tab.has_items().then(|| Item::new(key, tab, names, None)).flatten()
    });
    let mut items: Vec<_> = listed.map(Arc::new).collect();
    items.sort_by(|left, right| {
        place(left).cmp(&place(right)).then_with(|| collate::compare_natural(&left.title, &right.title))
    });
    items
}

fn place(item: &Item) -> (Tab, Section) {
    (item.tab, item.section)
}

/// Everything listed one by one: what the game has with the Mods for it, and what only Mods hold.
pub fn with_mods(
    game: &[Arc<Item>],
    mods: &[Arc<LibraryMod>],
    names: &GameNames,
    refs: &IndexMap<String, StoryRef>,
) -> Vec<Arc<Item>> {
    let positions: HashMap<&str, usize> = game.iter().enumerate().map(|(at, item)| (item.key.as_str(), at)).collect();
    let mut changed = IndexMap::<String, Item>::new();
    for game_mod in mods {
        for subject in &game_mod.subjects {
            let key = subject_key(game_mod, &subject.key);
            let tab = listed::file_tab(&key, Some(subject.category), Some(refs));
            if !tab.has_items() {
                continue;
            }
            let id = key.to_lowercase();
            if !changed.contains_key(&id) {
                let known = positions.get(id.as_str()).map(|at| (*game[*at]).clone());
                let title = subject.key.is_empty().then_some(game_mod.display_name.as_str());
                let Some(item) = known.or_else(|| Item::new(&key, tab, names, title)) else { continue };
                changed.insert(id.clone(), item);
            }
            let item = &mut changed[&id];
            if !item.mods.iter().any(|other| Arc::ptr_eq(other, game_mod)) {
                item.mods.push(game_mod.clone());
                item.enabled += usize::from(gives(game_mod, &item.key));
                for term in [Some(&game_mod.mod_name), Some(&game_mod.display_name), game_mod.package_name.as_ref()] {
                    item.search.push('\n');
                    item.search.push_str(&search::normalize(term.map_or("", String::as_str)));
                }
            }
        }
    }
    let rest = game.iter().filter(|item| !changed.contains_key(&item.key)).cloned().collect::<Vec<_>>();
    let mut items: Vec<_> = changed.into_values().map(Arc::new).chain(rest).collect();
    // Both halves are sorted or few, which a stable sort takes advantage of.
    items.sort_by(|left, right| {
        (place(left), left.mods.is_empty())
            .cmp(&(place(right), right.mods.is_empty()))
            .then_with(|| collate::compare_natural(&left.title, &right.title))
    });
    items
}

/// The items a page shows, as positions in `items`, and how many there are of each kind.
pub fn listing(
    items: &[Arc<Item>],
    tab: Tab,
    query: &str,
    section: Option<Section>,
    status: Status,
) -> (Vec<usize>, Vec<(Section, usize)>) {
    let query = search::normalize(query);
    let mut counts = IndexMap::<Section, usize>::new();
    let mut shown = Vec::new();
    for (at, item) in items.iter().enumerate() {
        if (tab != Tab::All && item.tab != tab) || !status.allows(item) || !item.search.contains(&query) {
            continue;
        }
        *counts.entry(item.section).or_default() += 1;
        if section.is_none_or(|section| section == item.section) {
            shown.push(at);
        }
    }
    counts.sort_keys();
    (shown, counts.into_iter().collect())
}

const RECENT_KEY: &str = "qaqr.arknights.recentSubjects";

/// What was opened last, first.
pub fn recent() -> Vec<String> {
    prefs::json(RECENT_KEY).unwrap_or_default()
}

pub fn remember(id: &str) {
    let mut ids = recent();
    ids.retain(|other| other != id);
    ids.insert(0, id.to_owned());
    ids.truncate(200);
    prefs::set_json(RECENT_KEY, &ids);
}

/// Puts rows into the chosen order. Things with Mods always come before those without.
pub fn sort<T: Listed>(rows: &mut [usize], items: &[T], sort: Sort, recent: &[String]) {
    let places: HashMap<&str, usize> = recent.iter().enumerate().map(|(at, id)| (id.as_str(), at)).collect();
    let bare = |at: usize| items[at].mod_count() == 0;
    match sort {
        Sort::Recent => rows.sort_by_key(|at| (bare(*at), places.get(items[*at].id()).copied().unwrap_or(usize::MAX))),
        Sort::ModCount => rows.sort_by_key(|at| std::cmp::Reverse(items[*at].mod_count())),
        Sort::Name => rows.sort_by(|left, right| {
            bare(*left)
                .cmp(&bare(*right))
                .then_with(|| collate::compare_natural(items[*left].title(), items[*right].title()))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::{
        appearance::{Subject, SubjectCategory},
        resource_groups::BundlePart,
    };

    #[test]
    fn everything_the_game_has_is_listed_with_the_things_that_have_mods_first() {
        let card = |name: &str| format!("arts/ui/namecardskin/[uc]nc_{name}.ab");
        let bundles = [
            card("a"),
            card("b"),
            "audio/sound_beta_2/music/m_x.ab".into(),
            "chararts/char_1_a.ab".into(),
            "scenes/main.ab".into(),
        ];
        let names: GameNames = serde_json::from_value(json!({ "namecards": { "nc_b": "决意" } })).unwrap();
        let refs = IndexMap::new();
        let game = from_game(&bundles, &names, &refs);
        assert_eq!(game.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["决意", "nc_a", "m_x", "main"]);
        let entry = |name: &str, key: &str, enabled: bool| {
            Arc::new(LibraryMod {
                character_name: "名片".into(),
                mod_name: name.into(),
                display_name: name.into(),
                enabled,
                subjects: vec![Subject { key: key.into(), category: SubjectCategory::Namecards, ..Default::default() }],
                bundles: vec![BundlePart { key: key.into(), bundle: key.into(), enabled, ..Default::default() }],
                ..Default::default()
            })
        };
        let mods = [entry("One", &card("a"), true), entry("Two", &card("a"), false), entry("Loose", "", false)];
        let items = with_mods(&game, &mods, &names, &refs);
        let shown: Vec<_> = items.iter().map(|item| (item.title.as_str(), item.mods.len(), item.enabled)).collect();
        assert_eq!(shown, [("Loose", 1, 0), ("nc_a", 2, 1), ("决意", 0, 0), ("m_x", 0, 0), ("main", 0, 0)]);
        assert_eq!(items[0].key, "?名片/loose");
        let (rows, sections) = listing(&items, Tab::Namecards, "", None, Status::Everything);
        assert_eq!((rows, sections), (vec![0, 1, 2], vec![(Section::Namecards, 3)]));
        assert_eq!(listing(&items, Tab::All, "two", None, Status::Enabled).0, [1]);
        let mut rows = vec![0, 1, 2, 3];
        sort(&mut rows, &items, Sort::Recent, &[items[3].id.clone(), items[1].id.clone()]);
        assert_eq!(rows, [1, 0, 3, 2]);
    }
}
