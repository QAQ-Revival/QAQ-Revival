//! The Mods of a character in the order a page lists them, and what it remembers about it.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
};

use super::{loaders::LoaderFilter, or_default, overlap::ExclusiveMode};
use crate::{
    characters::{
        directories::ModCounts,
        skins::{AppearanceSection, BASE_APPEARANCE_SECTION_ID},
    },
    mods::library::Mod,
    prelude::*,
    support::collate,
};

/// The order of the Mods below the pinned ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModSort {
    #[default]
    Name,
    /// By name as well: every order lists the enabled Mods first.
    Enabled,
    /// The latest first.
    Time,
    /// As the user dragged them.
    Custom,
}

impl ModSort {
    const KEY: &str = "modview-sort";
    pub const ALL: [Self; 4] = [Self::Name, Self::Enabled, Self::Time, Self::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Enabled => "enabled",
            Self::Time => "time",
            Self::Custom => "custom",
        }
    }

    /// The choice, the same for every character.
    pub fn load() -> Self {
        let id = prefs::get(Self::KEY).unwrap_or_default();
        Self::ALL.into_iter().find(|sort| sort.id() == id).unwrap_or_default()
    }

    pub fn save(self) {
        prefs::set(Self::KEY, self.id());
    }
}

/// How the page of a character is set, `modview-prefs-…`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModPagePreferences {
    /// Versions of one Mod share a card.
    pub collections: bool,
    pub exclusive: ExclusiveMode,
}

/// The stored form. The in-game window reads `exclusive_mode` as the whole-character mode.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredPreferences {
    local_collections_enabled: bool,
    exclusive_mode: bool,
    part_exclusive: bool,
    selection_mode_version: u32,
}

impl ModPagePreferences {
    fn key(game_id: &str, character_name: &str) -> String {
        format!("modview-prefs-{}-{}", or_default(game_id), or_unknown(character_name))
    }

    pub fn load(game_id: &str, character_name: &str) -> Self {
        Self::from_stored(prefs::json(&Self::key(game_id, character_name)).unwrap_or_default())
    }

    fn from_stored(stored: StoredPreferences) -> Self {
        // Before version 2 the whole-character mode was on by default and says nothing.
        let exclusive = match () {
            () if stored.exclusive_mode && stored.selection_mode_version == 2 => ExclusiveMode::Character,
            () if stored.part_exclusive => ExclusiveMode::Part,
            () => ExclusiveMode::Off,
        };
        Self { collections: stored.local_collections_enabled, exclusive }
    }

    fn to_stored(self) -> StoredPreferences {
        StoredPreferences {
            local_collections_enabled: self.collections,
            exclusive_mode: self.exclusive == ExclusiveMode::Character,
            part_exclusive: self.exclusive == ExclusiveMode::Part,
            selection_mode_version: 2,
        }
    }

    pub fn save(self, game_id: &str, character_name: &str) {
        prefs::set_json(&Self::key(game_id, character_name), &self.to_stored());
    }
}

fn or_unknown(character_name: &str) -> &str {
    if character_name.is_empty() { "unknown" } else { character_name }
}

fn section_key(game_id: &str, character_name: &str) -> String {
    format!("modview-appearance-section-{}-{}", or_default(game_id), or_unknown(character_name))
}

/// The outfit that was open on a character's page.
pub fn load_section(game_id: &str, character_name: &str) -> String {
    let section = prefs::get(&section_key(game_id, character_name)).filter(|section| !section.is_empty());
    section.unwrap_or_else(|| BASE_APPEARANCE_SECTION_ID.into())
}

pub fn save_section(game_id: &str, character_name: &str, section: &str) {
    prefs::set(&section_key(game_id, character_name), section);
}

/// The outfit a Mod is listed under. One of an outfit that is gone shows under the original look.
pub fn section_of<'a>(item: &'a Mod, sections: &[AppearanceSection]) -> &'a str {
    let known = sections.iter().any(|section| section.section_id == item.appearance_section_id);
    if known { &item.appearance_section_id } else { BASE_APPEARANCE_SECTION_ID }
}

/// Which Mods a page shows.
#[derive(Clone, Copy)]
pub struct ModFilter<'a> {
    pub sections: &'a [AppearanceSection],
    /// The open outfit.
    pub section: &'a str,
    pub loaders: &'a LoaderFilter,
    pub query: &'a str,
    /// Tags in lower case. A Mod needs all of them.
    pub tags: &'a BTreeSet<String>,
}

impl ModFilter<'_> {
    /// Something besides the outfit hides Mods.
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty() || !self.tags.is_empty() || !self.loaders.filter.is_empty()
    }

    fn in_section(&self, item: &Mod) -> bool {
        section_of(item, self.sections) == self.section
    }

    /// `query` is the search text in lower case.
    fn matches(&self, item: &Mod, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        self.loaders.matches(item.loader.as_deref().unwrap_or_default())
            && (query.is_empty()
                || has(&item.name)
                || has(&item.display_name)
                || item.tags.iter().any(|tag| has(tag))
                || has(&item.notes))
            && self.tags.iter().all(|tag| item.tags.iter().any(|own| own.to_lowercase() == *tag))
    }
}

/// Whether a Mod shows as on: a Mod of a loader that is off does not among all Mods.
pub fn shows_enabled(item: &Mod, loaders: &LoaderFilter) -> bool {
    item.enabled && !loaders.is_dormant(item.loader.as_deref().unwrap_or_default())
}

/// The order of a visit to a character's page.
///
/// Enabled Mods come first as they were when the page opened. Switching one does not move it, and
/// neither does a refresh: names outlive the folder rename behind a switch.
#[derive(Clone, Debug, Default)]
pub struct ModOrder {
    enabled: HashMap<String, bool>,
    custom: HashMap<String, usize>,
    /// Outfits whose Mods were dragged. They no longer list the enabled ones first.
    dragged: HashSet<String>,
}

impl ModOrder {
    /// Takes note of Mods that are new on the page. Call it with every list that is read.
    pub fn observe(&mut self, mods: &[Mod], loaders: &LoaderFilter) {
        for item in mods {
            if !self.enabled.contains_key(&item.name) {
                self.enabled.insert(item.name.clone(), shows_enabled(item, loaders));
            }
            if !self.custom.contains_key(&item.name) {
                self.custom.insert(item.name.clone(), self.custom.len());
            }
        }
    }

    /// Moves the Mods of the open outfit that are enabled now to the front.
    pub fn prioritize_enabled(&mut self, mods: &[Mod], filter: &ModFilter) {
        for item in mods.iter().filter(|item| filter.in_section(item)) {
            self.enabled.insert(item.name.clone(), shows_enabled(item, filter.loaders));
        }
        self.dragged.remove(filter.section);
    }

    /// The positions of the Mods to list, in order.
    pub fn arrange(&self, mods: &[Mod], filter: &ModFilter, sort: ModSort) -> Vec<usize> {
        let query = filter.query.to_lowercase();
        let mut order: Vec<_> = (0..mods.len())
            .filter(|index| filter.in_section(&mods[*index]) && filter.matches(&mods[*index], &query))
            .collect();
        let enabled_first = sort != ModSort::Custom || !self.dragged.contains(filter.section);
        let front = |index: usize| {
            let item = &mods[index];
            if item.pinned {
                (false, item.pinned_index.unwrap_or(usize::MAX), false)
            } else {
                (true, 0, enabled_first && !self.enabled.get(&item.name).copied().unwrap_or(false))
            }
        };
        order.sort_by(|left, right| {
            let (first, second) = (&mods[*left], &mods[*right]);
            let by_name = || collate::compare(&first.name, &second.name);
            front(*left).cmp(&front(*right)).then_with(|| match sort {
                _ if first.pinned => by_name(),
                ModSort::Name | ModSort::Enabled => by_name(),
                ModSort::Time => Reverse(first.added_at).cmp(&Reverse(second.added_at)).then_with(by_name),
                ModSort::Custom => self.custom.get(&first.name).cmp(&self.custom.get(&second.name)),
            })
        });
        order
    }

    /// Drops a listed Mod on another one. `visible` is what [`arrange`](Self::arrange) gave. Returns
    /// the new order of all Mods to save, those that are not listed keeping their places; list them
    /// by [`ModSort::Custom`] from now on.
    pub fn drop_on(
        &mut self,
        mods: &[Mod],
        visible: &[usize],
        section: &str,
        dragged: &str,
        target: &str,
    ) -> Option<Vec<String>> {
        let position = |name: &str| visible.iter().position(|index| mods[*index].name == name);
        let (from, to) = (position(dragged)?, position(target)?);
        if from == to {
            return None;
        }
        let mut reordered = visible.to_vec();
        let moved = reordered.remove(from);
        reordered.insert(to, moved);
        let listed: HashSet<_> = visible.iter().copied().collect();
        let mut queue = reordered.into_iter();
        let order: Vec<_> = (0..mods.len())
            .map(|index| if listed.contains(&index) { queue.next().unwrap_or(index) } else { index })
            .map(|index| mods[index].name.clone())
            .collect();
        self.custom.extend(order.iter().enumerate().map(|(index, name)| (name.clone(), index)));
        self.dragged.insert(section.into());
        Some(order)
    }
}

/// What an outfit holds under the loader filter, and in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SectionCounts {
    pub shown: ModCounts,
    pub total: usize,
}

/// The counts of every section, in their order.
pub fn section_counts(mods: &[Mod], sections: &[AppearanceSection], loaders: &LoaderFilter) -> Vec<SectionCounts> {
    let mut counts = vec![SectionCounts::default(); sections.len()];
    for item in mods {
        let id = section_of(item, sections);
        let Some(index) = sections.iter().position(|section| section.section_id == id) else { continue };
        counts[index].total += 1;
        if loaders.matches(item.loader.as_deref().unwrap_or_default()) {
            counts[index].shown.mod_count += 1;
            counts[index].shown.enabled_count += usize::from(shows_enabled(item, loaders));
        }
    }
    counts
}

/// The tags of a list for its filter: the lower-case form and the one to show.
pub fn tags(mods: &[Mod]) -> Vec<(String, String)> {
    let mut found = HashMap::new();
    for tag in mods.iter().flat_map(|item| &item.tags).map(|tag| tag.trim()).filter(|tag| !tag.is_empty()) {
        found.insert(tag.to_lowercase(), tag.to_owned());
    }
    let mut tags: Vec<_> = found.into_iter().collect();
    tags.sort_by(|left, right| collate::compare(&left.1, &right.1).then_with(|| left.0.cmp(&right.0)));
    tags
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::view::loaders::tests::loader;

    pub fn item(name: &str, enabled: bool) -> Mod {
        Mod { name: name.into(), enabled, appearance_section_id: "base".into(), ..Default::default() }
    }

    fn sections() -> Vec<AppearanceSection> {
        ["base", "skin:x"].map(|id| AppearanceSection { section_id: id.into(), ..Default::default() }).to_vec()
    }

    #[test]
    fn a_switch_does_not_move_a_mod_until_the_page_opens_again() {
        let mut mods = [item("c", true), item("a", false), item("b", false), item("p", false), item("q", false)];
        mods[3].pinned = true;
        mods[3].pinned_index = Some(1);
        (mods[4].pinned, mods[4].pinned_index) = (true, Some(0));
        (mods[1].added_at, mods[2].added_at) = (1, 2);
        let (sections, loaders, tags) = (sections(), LoaderFilter::default(), BTreeSet::new());
        let filter = ModFilter { sections: &sections, section: "base", loaders: &loaders, query: "", tags: &tags };
        let names = |order: Vec<usize>, mods: &[Mod]| order.iter().map(|index| mods[*index].name.as_str()).collect::<String>();
        let mut order = ModOrder::default();
        order.observe(&mods, &loaders);
        assert_eq!(names(order.arrange(&mods, &filter, ModSort::Name), &mods), "qpcab");
        assert_eq!(names(order.arrange(&mods, &filter, ModSort::Time), &mods), "qpcba");
        (mods[0].enabled, mods[2].enabled) = (false, true);
        order.observe(&mods, &loaders);
        assert_eq!(names(order.arrange(&mods, &filter, ModSort::Name), &mods), "qpcab");
        order.prioritize_enabled(&mods, &filter);
        assert_eq!(names(order.arrange(&mods, &filter, ModSort::Name), &mods), "qpbac");
    }

    #[test]
    fn dragging_keeps_hidden_mods_in_their_places() {
        let mut mods = ["a", "b", "c", "d", "e"].map(|name| item(name, name == "e"));
        mods[1].appearance_section_id = "skin:x".into();
        mods[3].appearance_section_id = "skin:gone".into();
        let (sections, loaders, tags) = (sections(), LoaderFilter::default(), BTreeSet::new());
        let filter = ModFilter { sections: &sections, section: "base", loaders: &loaders, query: "", tags: &tags };
        let mut order = ModOrder::default();
        order.observe(&mods, &loaders);
        let visible = order.arrange(&mods, &filter, ModSort::Custom);
        assert_eq!(visible, [4, 0, 2, 3]);
        assert_eq!(order.drop_on(&mods, &visible, "base", "a", "a"), None);
        assert_eq!(order.drop_on(&mods, &visible, "base", "e", "c").unwrap(), ["a", "b", "c", "e", "d"]);
        assert_eq!(order.arrange(&mods, &filter, ModSort::Custom), [0, 2, 4, 3]);
        assert_eq!(section_counts(&mods, &sections, &loaders).iter().map(|counts| counts.total).collect::<Vec<_>>(), [4, 1]);
    }

    #[test]
    fn search_and_tags_narrow_the_list() {
        let mut mods = [item("Dress", false), item("b", false), item("c", false)];
        mods[1].tags = vec!["Red ".into(), "黑色".into()];
        mods[2].tags = vec!["red".into()];
        mods[2].notes = "a DRESS for later".into();
        mods[2].loader = Some("eff".into());
        let (sections, mut loaders) = (sections(), LoaderFilter::default());
        assert_eq!(tags(&mods), [("黑色".to_owned(), "黑色".to_owned()), ("red".into(), "red".into())]);
        mods[1].tags[0] = "Red".into();
        let chosen = |tags: &[&str]| tags.iter().map(|tag| (*tag).to_owned()).collect::<BTreeSet<_>>();
        let mut order = ModOrder::default();
        order.observe(&mods, &loaders);
        let found = |loaders: &LoaderFilter, query: &str, tags: &[&str]| {
            let tags = chosen(tags);
            let filter = ModFilter { sections: &sections, section: "base", loaders, query, tags: &tags };
            order.arrange(&mods, &filter, ModSort::Name)
        };
        assert_eq!(found(&loaders, "dress", &[]), [2, 0]);
        assert_eq!(found(&loaders, "", &["red"]), [1, 2]);
        assert_eq!(found(&loaders, "", &["red", "黑色"]), [1]);
        loaders = LoaderFilter { loaders: vec![loader("eff", false, true)], filter: "eff".into() };
        assert_eq!(found(&loaders, "", &[]), [2]);
    }

    #[test]
    fn page_preferences_keep_the_form_the_in_game_window_reads() {
        let preferences = |text: &str| ModPagePreferences::from_stored(serde_json::from_str(text).unwrap()).exclusive;
        assert_eq!(preferences(r#"{"exclusiveMode":true}"#), ExclusiveMode::Off);
        assert_eq!(preferences(r#"{"exclusiveMode":true,"partExclusive":true,"selectionModeVersion":2}"#), ExclusiveMode::Character);
        let part = ModPagePreferences { collections: true, exclusive: ExclusiveMode::Part };
        assert_eq!(
            serde_json::to_string(&part.to_stored()).unwrap(),
            r#"{"localCollectionsEnabled":true,"exclusiveMode":false,"partExclusive":true,"selectionModeVersion":2}"#
        );
    }
}
