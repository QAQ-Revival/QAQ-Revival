//! What one resource has to do with stories and operators elsewhere.

use std::sync::Arc;

use indexmap::IndexSet;

use super::{
    listed::{OperatorNames, pattern},
    stories::{StoryBook, bundle_path},
};
use crate::games::arknights::{
    appearance::{LibraryMod, Subject},
    layout::ModName,
    resource_groups::BundlePart,
    story_index::{self, Story},
};

/// The stories and operators a part is shown with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Relations {
    pub stories: Vec<Story>,
    /// By id.
    pub operators: Vec<(String, String)>,
}

impl Relations {
    pub fn is_empty(&self) -> bool {
        self.stories.is_empty() && self.operators.is_empty()
    }
}

/// Where a part is shown: a picture of an album in its own stories, a whole bundle in all of its.
fn stories_of<'a>(book: &'a StoryBook, key: &str) -> IndexSet<&'a String> {
    let bundle = bundle_path(key);
    let known = |ids: &'a [String]| {
        ids.iter().filter(|id| book.story(id).is_some_and(|story| !story.title.is_empty())).collect()
    };
    if let Some(picture) = key.split("::picture::").nth(1)
        && let Some(album) = book.catalogue.albums.get(&bundle)
    {
        return known(story_index::album_stories(album, picture));
    }
    book.catalogue.refs.get(&bundle).map_or_else(IndexSet::new, |shown| known(&shown.story_ids))
}

/// `without` is the story whose page asks.
pub fn relations(book: &StoryBook, operators: &OperatorNames, key: &str, without: Option<&str>) -> Relations {
    let stories = book.sorted(stories_of(book, key).into_iter().filter(|id| Some(id.as_str()) != without));
    let operator = book.catalogue.refs.get(&bundle_path(key)).and_then(|shown| shown.operator_id.clone());
    let operators = operator.and_then(|id| Some((id.clone(), operators.get(&id)?.clone())));
    Relations { stories: stories.into_iter().cloned().collect(), operators: operators.into_iter().collect() }
}

/// A switch that is about to be made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub owner: ModName,
    pub enable: bool,
    /// What the Mod holds; read from the library when missing.
    pub parts: Option<Vec<BundlePart>>,
    /// Only these parts of it.
    pub keys: Option<Vec<String>>,
}

/// The stories that share a resource some switches change. Empty when each resource is of one
/// story alone, however many are switched together.
pub fn affected_stories(book: &StoryBook, mods: &[Arc<LibraryMod>], changes: &[Change]) -> Vec<Story> {
    let mut affected = IndexSet::<String>::new();
    for change in changes {
        let known = mods.iter().find(|entry| {
            entry.character_name == change.owner.character_name && entry.mod_name == change.owner.mod_name
        });
        if change.keys.is_none() && known.is_some_and(|entry| entry.enabled == change.enable) {
            continue;
        }
        let Some(parts) = change.parts.as_ref().or(known.map(|entry| &entry.bundles)) else { continue };
        for part in parts {
            let wanted =
                change.keys.as_ref().is_none_or(|keys| keys.iter().any(|key| *key == part.key || *key == part.bundle));
            if !wanted || part.enabled == change.enable {
                continue;
            }
            // What a Mod holds of an album can be of other stories than the album as a whole.
            let subject = known.filter(|_| part.picture.is_none()).and_then(|entry| {
                let subject = entry.subjects.iter().find(|subject| subject.key == part.bundle)?;
                Some(book.shown_in(entry, subject).story_ids.into_iter().collect())
            });
            let stories: IndexSet<String> =
                subject.unwrap_or_else(|| stories_of(book, &part.key).into_iter().cloned().collect());
            if stories.len() > 1 {
                affected.extend(stories);
            }
        }
    }
    book.sorted(&affected).into_iter().cloned().collect()
}

/// The story portraits of an operator that are filed somewhere else, under NPC or among other
/// things: the Mods that hold one, each narrowed to those portraits, so that the operator's page
/// lists them beside the operator's own. Nothing is moved.
pub fn portraits_elsewhere(
    book: &StoryBook,
    mods: &[Arc<LibraryMod>],
    operators: &OperatorNames,
    character_name: &str,
) -> Vec<LibraryMod> {
    let owner = |subject: &Subject| -> Option<&String> {
        if !subject.key.starts_with("avg/characters/") {
            return None;
        }
        // The game's scripts say whose portrait it is. Without them its file does, where it is
        // named after the operator.
        let told = subject.operator_id.clone().or_else(|| book.catalogue.refs.get(&subject.key)?.operator_id.clone());
        let id = told.or_else(|| {
            let named = pattern!(r"/(?:avg(?:new)?|char)_([0-9]+_[a-z0-9]+)_[0-9]+\.ab$").captures(&subject.key)?;
            Some(format!("char_{}", &named[1]))
        });
        operators.get(&id?)
    };
    let found = mods
        .iter()
        .filter(|entry| entry.character_name != character_name && !character_name.is_empty())
        .filter_map(|entry| {
            let is_own = |key: &str| {
                entry
                    .subjects
                    .iter()
                    .any(|subject| subject.key == key && owner(subject).is_some_and(|name| name == character_name))
            };
            let bundles: Vec<_> = entry.bundles.iter().filter(|part| is_own(&part.bundle)).cloned().collect();
            (!bundles.is_empty()).then(|| LibraryMod { bundles, ..(**entry).clone() })
        });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    const PORTRAIT: &str = "avg/characters/avg_1013_spchen_1.ab";
    const ROGUE: &str = "avg/images/pic_rogue_6_3.ab";
    const ALBUM: &str = "avg/imgs/avg_img_47_0.ab";

    fn book() -> StoryBook {
        let story =
            |id: &str, kind: &str, title: &str| (id.to_owned(), json!({ "id": id, "kind": kind, "title": title }));
        let catalogue = serde_json::from_value(json!({
            "stories": Map::from_iter([
                story("rogue_6", "rogue", "岁的界园志异"),
                story("act47side", "activity", "追迹日落以西"),
                story("act12side", "activity", "多索雷斯假日"),
                story("story_chen2_set_1", "record", "假日威龙陈 · 归属"),
            ]),
            "refs": {
                PORTRAIT: { "operatorId": "char_1013_chen2", "storyIds": ["story_chen2_set_1", "act12side", "act12side", "unknown"] },
                ROGUE: { "storyIds": ["rogue_6"] }
            },
            "albums": { ALBUM: { "47_i01": ["act47side"], "47_i02": ["act47side", "rogue_6"] } }
        }));
        StoryBook::new(Arc::new(catalogue.unwrap()))
    }

    fn part(key: &str, enabled: bool) -> BundlePart {
        let picture = key.split("::picture::").nth(1).map(str::to_owned);
        BundlePart { key: key.into(), bundle: bundle_path(key), enabled, picture, ..Default::default() }
    }
    fn entry(character: &str, name: &str, keys: &[&str], enabled: bool) -> LibraryMod {
        LibraryMod {
            character_name: character.into(),
            mod_name: name.into(),
            enabled,
            subjects: keys.iter().map(|key| Subject { key: bundle_path(key), ..Default::default() }).collect(),
            bundles: keys.iter().map(|key| part(key, enabled)).collect(),
            ..Default::default()
        }
    }
    fn ids(stories: &[Story]) -> Vec<&str> {
        stories.iter().map(|story| story.id.as_str()).collect()
    }

    #[test]
    fn a_part_links_to_its_stories_and_operator() {
        let book = book();
        let operators = OperatorNames::from([("char_1013_chen2".into(), "假日威龙陈".into())]);
        let links = relations(&book, &operators, PORTRAIT, None);
        assert_eq!(ids(&links.stories), ["act12side", "story_chen2_set_1"]);
        assert_eq!(links.operators, [("char_1013_chen2".to_owned(), "假日威龙陈".to_owned())]);
        let picture = format!("{ALBUM}::picture::47_i02");
        assert_eq!(ids(&relations(&book, &operators, &picture, Some("rogue_6")).stories), ["act47side"]);
    }

    #[test]
    fn only_a_resource_several_stories_share_needs_a_question() {
        let book = book();
        let single = format!("{ALBUM}::picture::47_i01");
        let mods =
            [entry("其他", "Pack", &[PORTRAIT, ROGUE], false), entry("其他", "Album", &[&single], false)].map(Arc::new);
        let change = |name: &str, keys: Option<&[&str]>, enable| Change {
            owner: ModName::new("其他", name),
            enable,
            parts: None,
            keys: keys.map(|keys| keys.iter().map(|key| key.to_string()).collect()),
        };
        let affected = |changes: &[Change]| {
            affected_stories(&book, &mods, changes).into_iter().map(|story| story.id).collect::<Vec<_>>()
        };
        assert!(affected(&[change("Pack", Some(&[ROGUE]), true), change("Album", None, true)]).is_empty());
        assert_eq!(affected(&[change("Pack", Some(&[PORTRAIT]), true)]), ["act12side", "story_chen2_set_1"]);
        assert_eq!(affected(&[change("Pack", None, true)]), ["act12side", "story_chen2_set_1"]);
        assert!(affected(&[change("Pack", None, false)]).is_empty());
        let given = Change { parts: Some(vec![part(PORTRAIT, false)]), ..change("Unknown", None, true) };
        assert_eq!(affected(&[given]), ["act12side", "story_chen2_set_1"]);
    }

    #[test]
    fn portraits_filed_elsewhere_are_found_by_their_operator() {
        let own = "avg/characters/char_1035_wisdel_1.ab";
        let operators = [("char_1035_wisdel", "维什戴尔"), ("char_1013_chen2", "假日威龙陈")];
        let operators = operators.map(|(id, name)| (id.to_owned(), name.to_owned())).into_iter().collect();
        let mut told = entry("NPC", "Told", &["avg/characters/avg_x.ab"], false);
        told.subjects[0].operator_id = Some("char_1035_wisdel".into());
        let mods = [
            entry("NPC", "Pack", &[own, PORTRAIT, "avg/characters/avg_npc_005_1.ab"], true),
            entry("维什戴尔", "Hers", &[own], false),
            told,
        ]
        .map(Arc::new);
        let find = |name: &str| -> Vec<(String, Vec<String>)> {
            let found = portraits_elsewhere(&book(), &mods, &operators, name).into_iter();
            found.map(|entry| (entry.mod_name, entry.bundles.into_iter().map(|part| part.key).collect())).collect()
        };
        assert_eq!(
            find("维什戴尔"),
            [("Pack".into(), vec![own.into()]), ("Told".into(), vec!["avg/characters/avg_x.ab".into()])]
        );
        assert_eq!(find("假日威龙陈"), [("Pack".into(), vec![PORTRAIT.into()])]);
        assert!(find("NPC").is_empty() && find("").is_empty());
    }
}
