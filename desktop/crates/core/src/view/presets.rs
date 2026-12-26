//! What a preset holds and what using it would change.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    games::definitions::{ENDFIELD, game_loader},
    presets::service::{NO_MOD_PRESET_ID, Preset, PresetResults},
    support::collate,
};

pub fn name(preset: &Preset) -> String {
    if preset.is_built_in { t!("settings.presets.noModName") } else { preset.name.clone() }
}

/// What becomes of a Mod when the preset is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Change {
    /// It is in use already and stays.
    #[default]
    Keep,
    On,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub mod_name: String,
    /// The label of a loader beside the primary one.
    pub loader: Option<String>,
    pub change: Change,
}

/// A character of a preset. Their Mods and they themselves are in the order of names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub characters: Vec<Character>,
    pub keep: usize,
    pub on: usize,
    pub off: usize,
}

/// A Mod by its loader beside the primary one, character and name.
type Key<'a> = (Option<&'a str>, &'a str, &'a str);

fn mods(preset: &Preset) -> impl Iterator<Item = (Key<'_>, Option<&str>)> {
    let own = preset.mods.iter().filter(|item| item.enabled);
    let own = own.map(|item| ((None, item.character_name.as_str(), item.mod_name.as_str()), None));
    let others = preset.loaders.iter().flatten().flat_map(|(id, loader)| {
        // Endfield companion presets store the name shown when they were saved.
        let label = game_loader(ENDFIELD, id)
            .filter(|definition| !definition.primary)
            .map(|definition| definition.label)
            .unwrap_or_else(|| if loader.label.is_empty() { id } else { &loader.label });
        loader.mods.iter().map(move |item| {
            ((Some(id.as_str()), item.character_name.as_str(), item.mod_name.as_str()), Some(label))
        })
    });
    own.chain(others)
}

/// How many Mods and characters a preset has.
pub fn counts(preset: &Preset) -> (usize, usize) {
    let (keys, characters): (BTreeSet<_>, BTreeSet<_>) = mods(preset).map(|(key, _)| (key, key.1)).unzip();
    (keys.len(), characters.len())
}

/// The characters of a preset with the most Mods first, for a row of pictures.
pub fn main_characters(preset: &Preset, limit: usize) -> Vec<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for ((_, character, _), _) in mods(preset) {
        match counts.iter_mut().find(|item| item.0 == character) {
            Some(item) => item.1 += 1,
            None => counts.push((character, 1)),
        }
    }
    counts.sort_by_key(|item| std::cmp::Reverse(item.1));
    counts.into_iter().take(limit).map(|item| item.0.to_owned()).collect()
}

/// The Mods of a preset, with what using it would change when the present state is given.
///
/// A loader beside the primary one that the preset does not record stays as it is, so its Mods are
/// not part of the comparison; the built-in preset switches off those of all of them.
pub fn contents(preset: &Preset, current: Option<&Preset>) -> Contents {
    let mut found: HashMap<Key, (Option<&str>, Change)> = HashMap::new();
    for (key, label) in mods(preset) {
        found.insert(key, (label, if current.is_some() { Change::On } else { Change::Keep }));
    }
    let everything = preset.id == NO_MOD_PRESET_ID;
    for (key, label) in current.into_iter().flat_map(mods) {
        let recorded = |id: &str| preset.loaders.as_ref().is_some_and(|loaders| loaders.contains_key(id));
        match found.get_mut(&key) {
            Some(entry) => entry.1 = Change::Keep,
            None if everything || key.0.is_none_or(recorded) => {
                found.insert(key, (label, Change::Off));
            }
            None => {}
        }
    }
    let mut characters: BTreeMap<&str, Vec<Entry>> = BTreeMap::new();
    let mut result = Contents::default();
    for ((_, character, mod_name), (loader, change)) in found {
        match change {
            Change::Keep => result.keep += 1,
            Change::On => result.on += 1,
            Change::Off => result.off += 1,
        }
        let entry = Entry { mod_name: mod_name.into(), loader: loader.map(str::to_owned), change };
        characters.entry(character).or_default().push(entry);
    }
    result.characters = characters
        .into_iter()
        .map(|(name, mut entries)| {
            entries
                .sort_by(|a, b| collate::compare_natural(&a.mod_name, &b.mod_name).then_with(|| a.loader.cmp(&b.loader)));
            Character { name: name.into(), entries }
        })
        .collect();
    result.characters.sort_by(|a, b| collate::compare(&a.name, &b.name));
    result
}

impl Contents {
    /// The Mods with one of these changes, each after its character.
    pub fn entries<'a>(&'a self, wanted: &'a [Change]) -> impl Iterator<Item = (&'a str, &'a Entry)> {
        let entries = self.characters.iter().flat_map(|character| {
            character.entries.iter().map(|entry| (character.name.as_str(), entry))
        });
        entries.filter(|(_, entry)| wanted.contains(&entry.change))
    }
}

/// What using a preset came to, in one sentence.
pub fn result_sentence(preset: &Preset, results: &PresetResults) -> String {
    let separator = t!("common.listSeparator");
    let mut text = t!("mods.presets.applied", name = name(preset));
    if results.enabled > 0 || results.disabled > 0 {
        text += &t!("mods.presets.toggledCount", enabled = results.enabled, disabled = results.disabled);
    }
    if results.missing > 0 {
        text += &t!("mods.presets.missingCount", missing = results.missing);
    }
    if !results.disabled_by_loader.is_empty() {
        let loaders = results.disabled_by_loader.iter();
        let list: Vec<_> =
            loaders.map(|(loader, count)| t!("mods.presets.loaderCount", loader = loader, count = count)).collect();
        text += &t!("mods.presets.disabledByLoader", list = list.join(&separator));
    }
    if results.states_skipped > 0 {
        text += &t!("mods.presets.statesSkipped", loader = results.states_skipped_loaders.join(&separator));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mods::loaders::{PresetLoader, PresetLoaderMod},
        presets::service::PresetMod,
    };

    fn preset(id: &str, mods: &[(&str, &str)], loaders: Option<&[(&str, &str)]>) -> Preset {
        let mods = mods.iter().map(|(character, name)| PresetMod {
            character_name: (*character).into(),
            mod_name: (*name).into(),
            enabled: true,
            ..Default::default()
        });
        let loaders = loaders.map(|mods| {
            let mods = mods.iter().map(|(character, name)| PresetLoaderMod {
                character_name: (*character).into(),
                mod_name: (*name).into(),
                ..Default::default()
            });
            BTreeMap::from([("eff".to_owned(), PresetLoader { label: "EFF".into(), mods: mods.collect() })])
        });
        Preset { id: id.into(), mods: mods.collect(), loaders, ..Default::default() }
    }

    fn read(contents: &Contents) -> Vec<String> {
        let entries = contents.characters.iter().flat_map(|character| {
            character.entries.iter().map(|entry| {
                let loader = entry.loader.as_deref().unwrap_or("-");
                format!("{}/{}/{loader}/{:?}", character.name, entry.mod_name, entry.change)
            })
        });
        entries.collect()
    }

    #[test]
    fn saved_companions_keep_their_id_and_show_the_current_label() {
        let mut saved = preset("a", &[], Some(&[("佩丽卡", "夏装")]));
        let loaders = saved.loaders.as_mut().unwrap();
        let mut model = loaders.remove("eff").unwrap();
        model.label = "BE".into();
        loaders.insert("be".into(), model);
        assert_eq!(read(&contents(&saved, None)), ["佩丽卡/夏装/BEM/Keep"]);
    }

    #[test]
    fn a_comparison_names_what_switches() {
        let current = preset("", &[("佩丽卡", "日常"), ("别礼", "礼服")], Some(&[("别礼", "泳装")]));
        let saved = preset("a", &[("佩丽卡", "日常"), ("佩丽卡", "夜航")], None);
        let compared = contents(&saved, Some(&current));
        assert_eq!(read(&compared), ["别礼/礼服/-/Off", "佩丽卡/日常/-/Keep", "佩丽卡/夜航/-/On"]);
        assert_eq!((compared.keep, compared.on, compared.off), (1, 1, 1));
        assert_eq!(compared.entries(&[Change::On, Change::Off]).count(), 2);
        // A recorded loader is put back as recorded, one that was not recorded stays.
        let recorded = preset("b", &[], Some(&[("别礼", "日常")]));
        assert_eq!(
            read(&contents(&recorded, Some(&current))),
            ["别礼/礼服/-/Off", "别礼/日常/EFF/On", "别礼/泳装/EFF/Off", "佩丽卡/日常/-/Off"]
        );
        let empty = preset(NO_MOD_PRESET_ID, &[], None);
        assert_eq!(contents(&empty, Some(&current)).off, 3);
        assert_eq!(contents(&saved, None).keep, 2);
        assert_eq!(counts(&current), (3, 2));
        assert_eq!(main_characters(&current, 1), ["别礼"]);
    }
}
