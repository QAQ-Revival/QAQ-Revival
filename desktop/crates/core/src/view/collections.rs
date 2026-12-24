//! Versions of one Mod on one card.
//!
//! Mods whose names share a title are a collection. Which version its card shows is remembered by
//! the collection's identity, which is made from names, see [`super::names`].

use std::collections::HashMap;

use super::{names, or_default};
use crate::{mods::library::Mod, prelude::*, support::collate};

/// The version chosen in each collection of a character, by the collection's identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectionChoices(HashMap<String, String>);

impl CollectionChoices {
    fn key(game_id: &str, character_name: &str) -> String {
        format!("qaqm.collection-selection.v1:{}", json!([or_default(game_id), character_name]))
    }

    fn stored(game_id: &str, character_name: &str) -> Map<String, Value> {
        let mut choices: Map<_, _> = prefs::json(&Self::key(game_id, character_name)).unwrap_or_default();
        choices.retain(|_, name| name.as_str().is_some_and(|name| !name.is_empty()));
        choices
    }

    pub fn load(game_id: &str, character_name: &str) -> Self {
        let choices = Self::stored(game_id, character_name).into_iter();
        Self(choices.filter_map(|(identity, name)| Some((identity, name.as_str()?.to_owned()))).collect())
    }

    /// Shows a version for this visit, as selecting a Mod does.
    pub fn show(&mut self, identity: &str, mod_name: &str) {
        self.0.insert(identity.into(), mod_name.into());
    }

    /// Chooses a version and remembers it.
    pub fn choose(&mut self, game_id: &str, character_name: &str, identity: &str, mod_name: &str) {
        self.show(identity, mod_name);
        let mut stored = Self::stored(game_id, character_name);
        stored.insert(identity.into(), mod_name.into());
        prefs::set_json(&Self::key(game_id, character_name), &stored);
    }
}

/// One Mod of a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The position of the Mod.
    pub index: usize,
    pub version: String,
    pub name: String,
}

impl Variant {
    pub fn label(&self) -> String {
        match (self.version.is_empty(), self.name.is_empty()) {
            (false, false) => format!("{} · {}", self.version, self.name),
            (true, true) => "V1.0".into(),
            (true, false) => self.name.clone(),
            (false, true) => self.version.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub identity: String,
    pub name: String,
    /// The newest first.
    pub variants: Vec<Variant>,
}

/// A card of the list: a Mod, and the collection it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub index: usize,
    pub collection: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectionView {
    pub cards: Vec<Card>,
    /// Those with several Mods.
    pub collections: Vec<Collection>,
}

impl CollectionView {
    /// The collection a Mod belongs to, also while its card shows another version.
    pub fn of(&self, index: usize) -> Option<&Collection> {
        self.collections.iter().find(|collection| collection.variants.iter().any(|variant| variant.index == index))
    }
}

/// Puts the listed Mods into collections. A collection stands where its first Mod does. `order` is
/// what [`arrange`](super::mod_list::ModOrder::arrange) gave.
pub fn collect(
    mods: &[Mod],
    order: &[usize],
    character_name: &str,
    aliases: &[String],
    choices: &CollectionChoices,
) -> CollectionView {
    let characters = names::character_keys(character_name, aliases.iter().map(String::as_str));
    let character = characters.first().map(String::as_str).unwrap_or_default();
    let mut groups: Vec<Collection> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut group_of = Vec::with_capacity(order.len());
    for index in order {
        let parsed = names::parse(&mods[*index].name, &characters);
        group_of.push(parsed.map(|parsed| {
            let group = *by_key.entry(parsed.key).or_insert_with_key(|key| {
                let identity = format!("{character}:{key}");
                groups.push(Collection { identity, name: parsed.name, variants: Vec::new() });
                groups.len() - 1
            });
            groups[group].variants.push(Variant { index: *index, version: parsed.version, name: parsed.variant });
            group
        }));
    }

    // Collections of one Mod are only Mods; the others get their final number.
    let mut numbers = vec![None; groups.len()];
    let mut view = CollectionView::default();
    for (group, mut collection) in groups.into_iter().enumerate() {
        if collection.variants.len() < 2 {
            continue;
        }
        // Without a version it is the first release, or came before the one that says so.
        let has_first = collection.variants.iter().any(|variant| variant.version == "V1.0");
        for variant in collection.variants.iter_mut().filter(|variant| variant.version.is_empty()) {
            variant.version = if has_first { "V0.5" } else { "V1.0" }.into();
        }
        collection.variants.sort_by(|left, right| {
            names::compare_versions(&left.version, &right.version).then_with(|| collate::compare(&left.name, &right.name))
        });
        numbers[group] = Some(view.collections.len());
        view.collections.push(collection);
    }

    let mut listed = vec![false; view.collections.len()];
    for (index, group) in order.iter().zip(group_of) {
        let Some(number) = group.and_then(|group| numbers[group]) else {
            view.cards.push(Card { index: *index, collection: None });
            continue;
        };
        if std::mem::replace(&mut listed[number], true) {
            continue;
        }
        let collection = &view.collections[number];
        let chosen = choices.0.get(&collection.identity);
        // Older choices hold the folder instead of the name.
        let is_chosen = |item: &Mod| chosen.is_some_and(|chosen| item.name == *chosen || item.path == Path::new(chosen));
        let variants = || collection.variants.iter().map(|variant| variant.index);
        let shown = variants().find(|index| is_chosen(&mods[*index]));
        let shown = shown.or_else(|| variants().find(|index| mods[*index].enabled));
        view.cards.push(Card { index: shown.unwrap_or(collection.variants[0].index), collection: Some(number) });
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::mod_list::tests::item;

    fn view(mods: &[Mod], choices: &CollectionChoices) -> CollectionView {
        let order: Vec<_> = (0..mods.len()).collect();
        collect(mods, &order, "安可", &["Encore".to_owned()], choices)
    }

    #[test]
    fn versions_and_named_variants_share_a_card_but_longer_names_do_not() {
        let names = ["Encore-夏日 V1.0", "安可-夏日 V2.0", "安可-夏日长裙 V1.0", "夜莺皮肤动态-穿衣", "夜莺皮肤动态-清凉"];
        let mut mods = names.map(|name| item(name, false));
        let mut choices = CollectionChoices::default();
        let grouped = view(&mods, &choices);
        assert_eq!(grouped.cards.iter().map(|card| card.index).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(grouped.cards[1].collection, None);
        assert_eq!(grouped.collections[0].identity, "安可:夏日");
        assert_eq!(grouped.collections[0].variants.iter().map(Variant::label).collect::<Vec<_>>(), ["V2.0", "V1.0"]);
        assert_eq!(grouped.collections[1].variants[0].label(), "V1.0 · 穿衣");
        assert_eq!(grouped.of(0).unwrap().name, "夏日");
        assert_eq!(grouped.of(2), None);

        mods[0].enabled = true;
        assert_eq!(view(&mods, &choices).cards[0].index, 0);
        choices.show("安可:夏日", "安可-夏日 V2.0");
        assert_eq!(view(&mods, &choices).cards[0].index, 1);
    }

    #[test]
    fn a_mod_without_a_version_is_the_first_release_or_older() {
        let versions = |names: [&str; 2]| {
            let grouped = view(&names.map(|name| item(name, false)), &CollectionChoices::default());
            grouped.collections[0].variants.iter().map(|variant| variant.version.clone()).collect::<Vec<_>>()
        };
        assert_eq!(versions(["夏日", "夏日 V2.0"]), ["V2.0", "V1.0"]);
        assert_eq!(versions(["夏日", "夏日 V1.0"]), ["V1.0", "V0.5"]);
    }

    #[test]
    fn choices_are_kept_under_the_key_both_windows_use() {
        assert_eq!(CollectionChoices::key("", "陈千语"), r#"qaqm.collection-selection.v1:["default","陈千语"]"#);
    }

    #[test]
    fn a_choice_is_remembered_beside_the_others() {
        let _exclusive = crate::support::testing::exclusive();
        let mut choices = CollectionChoices::load("choices-x", "安可");
        choices.choose("choices-x", "安可", "安可:夏日", "a");
        choices.show("安可:冬日", "seen only");
        CollectionChoices::load("choices-x", "安可").choose("choices-x", "安可", "安可:秋日", "b");
        let loaded = CollectionChoices::load("choices-x", "安可");
        assert_eq!((loaded.0.len(), loaded.0["安可:夏日"].as_str(), loaded.0["安可:秋日"].as_str()), (2, "a", "b"));
        assert_eq!(CollectionChoices::load("choices-x", "other"), CollectionChoices::default());
    }
}
