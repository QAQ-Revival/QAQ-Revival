//! The game's stories with the Mods for what they show. One Mod can belong to several.

use std::{collections::HashMap, ops::Range, sync::Arc};

use indexmap::{IndexMap, IndexSet};

use super::{
    items::{Listed, Status},
    listed::{self, OperatorNames, pattern},
};
use crate::{
    characters::directories::CharacterSummary,
    games::arknights::{
        appearance::{LibraryMod, Subject, SubjectCategory},
        layout::ModName,
        resource_groups::logical_key,
        story_index::{self, Story, StoryCatalogue, StoryKind, StoryRef},
    },
    view::search,
};

/// The id of the group for resources no story is known to show.
pub const UNASSIGNED: &str = "unassigned";

/// What the game shows in a story.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Contents {
    pictures: usize,
    portraits: usize,
    /// The part whose picture stands for the story where no Mod gives one.
    cover: String,
    keys: Vec<String>,
}

/// The catalogue, with what each story holds counted once.
#[derive(Debug, Default)]
pub struct StoryBook {
    pub catalogue: Arc<StoryCatalogue>,
    contents: HashMap<String, Contents>,
}

impl StoryBook {
    pub fn new(catalogue: Arc<StoryCatalogue>) -> Self {
        fn rank(key: &str) -> u8 {
            if key.starts_with("avg/characters/") {
                1
            } else if key.contains("/avg_img_ep_") {
                2
            } else if key.starts_with("avg/bg/") || key.starts_with("avg/backgrounds/") || key.contains("::bg_") {
                3
            } else {
                4
            }
        }
        let mut contents = HashMap::<String, (u8, Contents)>::new();
        let mut add = |story: &str, key: &str| {
            let (best, entry) = contents.entry(story.to_owned()).or_default();
            entry.keys.push(key.to_owned());
            if key.starts_with("avg/characters/") {
                entry.portraits += 1
            } else {
                entry.pictures += 1
            }
            if rank(key) > *best {
                *best = rank(key);
                key.clone_into(&mut entry.cover);
            }
        };
        for (bundle, picture, stories) in album_pictures(&catalogue) {
            let key = picture_key(bundle, picture);
            stories.iter().for_each(|story| add(story, &key));
        }
        for (key, shown) in catalogue.refs.iter().filter(|(key, _)| !catalogue.albums.contains_key(*key)) {
            shown.story_ids.iter().for_each(|story| add(story, key));
        }
        Self { contents: contents.into_iter().map(|(id, (_, entry))| (id, entry)).collect(), catalogue }
    }

    pub fn story(&self, id: &str) -> Option<&Story> {
        self.catalogue.stories.get(id)
    }

    /// In catalogue order, with individual pictures in place of their album.
    pub(super) fn part_keys(&self, id: &str) -> &[String] {
        self.contents.get(id).map_or(&[], |entry| entry.keys.as_slice())
    }

    /// Where what a Mod holds of a subject is shown, and whose portrait it is.
    pub fn shown_in(&self, game_mod: &LibraryMod, subject: &Subject) -> StoryRef {
        let mut shown = match &subject.story_ids {
            Some(ids) => StoryRef {
                story_ids: ids.clone(),
                portrait_id: subject.portrait_id.clone(),
                operator_id: subject.operator_id.clone(),
            },
            // The library was read before the catalogue.
            None => {
                let own = game_mod.bundles.iter().filter(|part| part.bundle == subject.key);
                let targets: Vec<_> = own.flat_map(|part| part.targets.iter().cloned()).collect();
                story_index::story_ref(&self.catalogue, &subject.key, &targets)
            }
        };
        shown.story_ids.retain(|id| self.catalogue.stories.contains_key(id));
        if shown.operator_id.is_none() {
            shown.operator_id = self.catalogue.refs.get(&subject.key).and_then(|found| found.operator_id.clone());
        }
        shown
    }

    /// Stories in the order they are listed.
    pub fn sorted<'a>(&'a self, ids: impl IntoIterator<Item = &'a String>) -> Vec<&'a Story> {
        let mut stories: Vec<_> = ids.into_iter().filter_map(|id| self.story(id)).collect();
        stories.sort_by(|left, right| story_index::compare_stories(left, right));
        stories
    }
}

/// Every picture of every album: its bundle, its texture and the stories that show it.
pub(super) fn album_pictures(catalogue: &StoryCatalogue) -> impl Iterator<Item = (&str, &str, &[String])> {
    catalogue.albums.iter().flat_map(|(bundle, images)| {
        images.iter().map(move |(picture, stories)| (bundle.as_str(), picture.as_str(), stories.as_slice()))
    })
}

/// The part a story's picture is.
pub(super) fn picture_key(bundle: &str, picture: &str) -> String {
    if bundle.starts_with("avg/imgs/") || bundle.starts_with("avg/bg/") {
        format!("{bundle}::picture::{picture}")
    } else {
        bundle.to_owned()
    }
}

/// Which picture stands for a thing in a list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cover {
    #[default]
    None,
    /// What a Mod shows of a bundle.
    Mod { owner: ModName, key: String },
    /// A part of the game itself.
    Game(String),
}

/// A Mod with the bundles of it that a story shows.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryMod {
    pub game_mod: Arc<LibraryMod>,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryGroup {
    pub id: String,
    pub title: String,
    pub kind: StoryKind,
    pub mods: Vec<StoryMod>,
    /// Mods with something of the story switched on.
    pub enabled: usize,
    pub pictures: usize,
    pub portraits: usize,
    pub cover: Cover,
    search: String,
}

impl Listed for StoryGroup {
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

fn is_story(subject: &Subject) -> bool {
    matches!(subject.category, SubjectCategory::Story | SubjectCategory::Cg)
}

/// Every story of the game in its order, with the Mods for it. What no story shows comes last.
pub fn group(book: &StoryBook, mods: &[Arc<LibraryMod>], operators: &OperatorNames) -> Vec<StoryGroup> {
    struct Found {
        group: StoryGroup,
        rank: f64,
        terms: IndexSet<String>,
    }
    let mut groups = IndexMap::<String, Found>::new();
    for game_mod in mods {
        // The bundles of the Mod by the stories that show them.
        let mut by_story = IndexMap::<String, Vec<(&Subject, StoryRef)>>::new();
        for subject in game_mod.subjects.iter().filter(|subject| is_story(subject)) {
            let shown = book.shown_in(game_mod, subject);
            let stories =
                if shown.story_ids.is_empty() { vec![UNASSIGNED.to_owned()] } else { shown.story_ids.clone() };
            for story in stories {
                by_story.entry(story).or_default().push((subject, shown.clone()));
            }
        }
        for (id, subjects) in by_story {
            let owner = ModName::new(&game_mod.character_name, &game_mod.mod_name);
            let found = groups.entry(id.clone()).or_insert_with(|| Found {
                group: describe(book, &id),
                rank: f64::NEG_INFINITY,
                terms: IndexSet::new(),
            });
            let is_on = |key: &str| {
                let mut parts = game_mod.bundles.iter().filter(|part| part.bundle == key).peekable();
                if parts.peek().is_some() { parts.any(|part| part.enabled) } else { game_mod.enabled }
            };
            let any = subjects.iter().any(|(subject, _)| is_on(&subject.key));
            for (subject, shown) in &subjects {
                let picture = subject.category == SubjectCategory::Cg;
                // The titles of episodes share one bundle. A scene of this story is better, then a
                // portrait.
                let scene = picture && !subject.key.contains("/avg_img_ep_");
                let rank = if scene {
                    4.
                } else if picture {
                    0.
                } else {
                    2.
                } + 1. / shown.story_ids.len().max(1) as f64
                    + if any { 0.001 } else { 0. };
                if rank > found.rank {
                    found.rank = rank;
                    found.group.cover = Cover::Mod { owner: owner.clone(), key: subject.key.clone() };
                }
                let title = if picture {
                    listed::picture_bundle_title(&subject.key)
                } else {
                    listed::portrait_title(&subject.key, operators, shown.operator_id.as_deref())
                };
                let operator = shown.operator_id.as_ref().and_then(|id| operators.get(id)).cloned();
                found.terms.extend([title, subject.key.clone()]);
                found
                    .terms
                    .extend([shown.portrait_id.clone(), shown.operator_id.clone(), operator].into_iter().flatten());
            }
            found.terms.extend([owner.id(), game_mod.display_name.clone()]);
            found.terms.extend(game_mod.package_name.clone());
            found.group.enabled += usize::from(any);
            let keys = subjects.iter().map(|(subject, _)| subject.key.clone()).collect();
            found.group.mods.push(StoryMod { game_mod: game_mod.clone(), keys });
        }
    }
    let mut result = Vec::new();
    for story in book.sorted(book.catalogue.stories.keys()) {
        result.push(match groups.shift_remove(&story.id) {
            Some(found) => Found::finish(found),
            None => describe(book, &story.id),
        });
    }
    result.extend(groups.into_values().map(Found::finish));
    return result;

    impl Found {
        fn finish(self) -> StoryGroup {
            let mut group = self.group;
            for term in self.terms {
                group.search.push('\n');
                group.search.push_str(&search::normalize(&term));
            }
            if group.id == UNASSIGNED {
                let keys = group.mods.iter().flat_map(|entry| &entry.keys).collect::<IndexSet<_>>();
                group.portraits = keys.iter().filter(|key| key.starts_with("avg/characters/")).count();
                group.pictures = keys.len() - group.portraits;
            }
            group
        }
    }
}

/// A story as the game has it, without its Mods.
fn describe(book: &StoryBook, id: &str) -> StoryGroup {
    let empty = Contents::default();
    let contents = book.contents.get(id).unwrap_or(&empty);
    let (title, kind) = match book.story(id) {
        Some(story) => (story.title.clone(), story.kind),
        None => (t!("arknights.stories.unassigned"), StoryKind::Other),
    };
    StoryGroup {
        search: [title.as_str(), id].map(search::normalize).join("\n"),
        id: id.to_owned(),
        title,
        kind,
        pictures: contents.pictures,
        portraits: contents.portraits,
        cover: if contents.cover.is_empty() { Cover::None } else { Cover::Game(contents.cover.clone()) },
        ..Default::default()
    }
}

pub fn kind_name(kind: StoryKind) -> String {
    t!(&format!("arknights.stories.{}", kind.as_str()))
}

/// The stories a page shows, as positions in `groups`, and how many there are of each kind.
pub fn listing(
    groups: &[StoryGroup],
    query: &str,
    kind: Option<StoryKind>,
    status: Status,
) -> (Vec<usize>, Vec<(StoryKind, usize)>) {
    let query = search::normalize(query);
    let is_exact = |group: &StoryGroup| [&group.title, &group.id].iter().any(|term| search::normalize(term) == query);
    // A package named for one event can also replace a portrait that unrelated chapters show. The
    // event's own name opens just that event.
    let exact = !query.is_empty() && groups.iter().any(is_exact);
    let found: Vec<_> = (0..groups.len())
        .filter(|at| status.allows(&groups[*at]))
        .filter(|at| if exact { is_exact(&groups[*at]) } else { groups[*at].search.contains(&query) })
        .collect();
    let counts = StoryKind::ALL.into_iter().filter_map(|kind| {
        let count = found.iter().filter(|at| groups[**at].kind == kind).count();
        (count > 0).then_some((kind, count))
    });
    let counts = counts.collect();
    (found.into_iter().filter(|at| kind.is_none_or(|kind| groups[*at].kind == kind)).collect(), counts)
}

/// Whether a character of the list is an operator and no category's folder.
pub fn is_operator(character: &CharacterSummary) -> bool {
    !pattern!(r"(?i)^char_[0-9]+_").is_match(&character.name) && operator_ids(character).next().is_some()
}

/// The `char_…` ids of an operator.
pub fn operator_ids(character: &CharacterSummary) -> impl Iterator<Item = String> {
    let ids = character.search_terms.iter().filter(|term| pattern!(r"(?i)^char_[0-9]+_[a-z0-9]+$").is_match(term));
    ids.map(|term| term.to_lowercase())
}

/// The names of the operators of a library, by their ids.
pub fn operator_names(characters: &[CharacterSummary]) -> OperatorNames {
    let operators = characters.iter().filter(|character| is_operator(character));
    operators.flat_map(|character| operator_ids(character).map(|id| (id, character.name.clone()))).collect()
}

/// The bundle of a subject or a part in the spelling the catalogue uses.
pub(super) fn bundle_path(key: &str) -> String {
    let bundle = &key[..key.find("::").unwrap_or(key.len())];
    logical_key(bundle).unwrap_or_else(|| bundle.to_owned())
}

/// Runs of one value in a sorted list, for headings.
pub fn runs<K: PartialEq>(length: usize, key: impl Fn(usize) -> K) -> Vec<Range<usize>> {
    let mut runs = Vec::<Range<usize>>::new();
    for at in 0..length {
        match runs.last_mut() {
            Some(run) if key(run.start) == key(at) => run.end = at + 1,
            _ => runs.push(at..at + 1),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{games::arknights::resource_groups::BundlePart, prelude::*};

    const SCENE: &str = "avg/images/75_i02.ab";
    const TITLES: &str = "avg/imgs/avg_img_ep_0.ab";
    const PORTRAIT: &str = "avg/characters/avg_002_amiya_1.ab";

    fn book() -> StoryBook {
        let catalogue = json!({
            "stories": {
                "main_1": { "id": "main_1", "kind": "main", "order": 1, "title": "黑暗时代" },
                "act1": { "id": "act1", "kind": "activity", "title": "骑兵与猎人" },
                "main_0": { "id": "main_0", "kind": "main", "order": 0, "title": "序章" }
            },
            "refs": { PORTRAIT: { "storyIds": ["main_1", "act1"], "operatorId": "char_002_amiya" }, SCENE: { "storyIds": ["act1"] } },
            "albums": { TITLES: { "ep_1": ["main_1"], "ep_2": ["act1"] } }
        });
        StoryBook::new(Arc::new(serde_json::from_value(catalogue).unwrap()))
    }

    fn entry(name: &str, subjects: &[(&str, SubjectCategory)], enabled: bool) -> Arc<LibraryMod> {
        let part = |key: &str| BundlePart { key: key.into(), bundle: key.into(), enabled, ..Default::default() };
        Arc::new(LibraryMod {
            character_name: "NPC".into(),
            mod_name: name.into(),
            display_name: name.into(),
            enabled,
            subjects: subjects
                .iter()
                .map(|(key, category)| Subject { key: key.to_string(), category: *category, ..Default::default() })
                .collect(),
            bundles: subjects.iter().map(|(key, _)| part(key)).collect(),
            ..Default::default()
        })
    }

    #[test]
    fn every_story_is_listed_in_order_with_the_mods_for_it() {
        let mods = [
            entry("Red", &[(PORTRAIT, SubjectCategory::Story), (SCENE, SubjectCategory::Cg)], true),
            entry("Lost", &[("avg/characters/avg_npc_9.ab", SubjectCategory::Story)], false),
        ];
        let operators = OperatorNames::from([("char_002_amiya".to_owned(), "阿米娅".to_owned())]);
        let groups = group(&book(), &mods, &operators);
        let shown: Vec<_> = groups
            .iter()
            .map(|group| (group.id.as_str(), group.mods.len(), group.enabled, group.pictures, group.portraits))
            .collect();
        assert_eq!(
            shown,
            [("main_0", 0, 0, 0, 0), ("main_1", 1, 1, 1, 1), ("act1", 1, 1, 2, 1), (UNASSIGNED, 1, 0, 0, 1)]
        );
        let red = ModName::new("NPC", "Red");
        assert_eq!(groups[1].cover, Cover::Mod { owner: red.clone(), key: PORTRAIT.into() });
        assert_eq!(groups[2].cover, Cover::Mod { owner: red, key: SCENE.into() });
        assert_eq!(listing(&groups, "阿米娅", None, Status::Everything).0, [1, 2]);
        assert_eq!(listing(&groups, "黑暗时代", None, Status::Everything).0, [1]);
        let (rows, kinds) = listing(&groups, "", Some(StoryKind::Main), Status::WithMods);
        assert_eq!(
            (rows, kinds),
            (vec![1], vec![(StoryKind::Main, 1), (StoryKind::Activity, 1), (StoryKind::Other, 1)])
        );
        let book = book();
        assert_eq!(book.part_keys("main_1"), [format!("{TITLES}::picture::ep_1"), PORTRAIT.to_owned()]);
        assert!(book.part_keys("main_0").is_empty());
        let bare = group(&book, &[], &operators);
        assert_eq!(bare[2].cover, Cover::Game(SCENE.into()));
        assert_eq!(bare[1].cover, Cover::Game(format!("{TITLES}::picture::ep_1")));
    }
}
