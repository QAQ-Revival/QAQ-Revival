//! The remembered values of a game, sorted by character and Mod.

use crate::{persist::manager::SavedState, prelude::*, support::collate};

/// Remembered values of a character or a Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The character or Mod; `None` for values no installed Mod uses.
    pub name: Option<String>,
    /// Positions in the list.
    pub entries: Vec<usize>,
    /// The Mods of a character.
    pub mods: Vec<String>,
    /// One of the Mods is enabled.
    pub active: bool,
}

impl Group {
    pub fn title(&self) -> String {
        self.name.clone().unwrap_or_else(|| t!("settings.persist.unlinked"))
    }
}

fn character(state: &SavedState) -> Option<&str> {
    state.character_name.as_deref().filter(|name| !name.is_empty())
}

/// The name a state is listed under among those of its character.
pub fn mod_name(state: &SavedState) -> &str {
    let names = [state.mod_name.as_deref().unwrap_or_default(), &state.name, &state.id];
    names.into_iter().find(|name| !name.is_empty()).unwrap_or_default()
}

fn group<'a>(states: impl Iterator<Item = (usize, &'a SavedState, Option<&'a str>)>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, state, name) in states {
        let position = groups.iter().position(|group| group.name.as_deref() == name).unwrap_or_else(|| {
            groups.push(Group { name: name.map(str::to_owned), ..Default::default() });
            groups.len() - 1
        });
        let group = &mut groups[position];
        group.entries.push(index);
        group.active |= state.active;
        let name = mod_name(state);
        if !group.mods.iter().any(|known| known == name) {
            group.mods.push(name.into());
        }
    }
    groups.sort_by(|a, b| {
        a.name.is_none().cmp(&b.name.is_none()).then_with(|| collate::compare(&a.title(), &b.title()))
    });
    groups
}

pub fn by_character(states: &[SavedState]) -> Vec<Group> {
    group(states.iter().enumerate().map(|(index, state)| (index, state, character(state))))
}

/// The Mods of a character, or those of no character.
pub fn by_mod(states: &[SavedState], of: Option<&str>) -> Vec<Group> {
    let own = states.iter().enumerate().filter(|(_, state)| character(state) == of);
    group(own.map(|(index, state)| (index, state, Some(mod_name(state)))))
}

fn contains(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query)
}

/// Whether a group is found by its own name or that of one of its Mods.
pub fn group_matches(group: &Group, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || contains(&group.title(), &query) || group.mods.iter().any(|name| contains(name, &query))
}

/// Whether a state is found by its script or by one of its variables.
pub fn state_matches(state: &SavedState, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || contains(&state.ini_path, &query)
        || state.variables.iter().any(|variable| contains(&variable.name, &query) || contains(&variable.value, &query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: &str, character: &str, name: &str, active: bool) -> SavedState {
        SavedState {
            id: id.into(),
            character_name: (!character.is_empty()).then(|| character.into()),
            mod_name: (!name.is_empty()).then(|| name.into()),
            active,
            ..Default::default()
        }
    }

    #[test]
    fn states_without_a_mod_come_last_and_are_found_by_id() {
        let states = [
            state("1", "", "", false),
            state("2", "佩丽卡", "日常", true),
            state("3", "佩丽卡", "日常", false),
            state("4", "别礼", "x", false),
        ];
        let characters = by_character(&states);
        let names: Vec<_> = characters.iter().map(|group| group.name.as_deref()).collect();
        assert_eq!(names, [Some("别礼"), Some("佩丽卡"), None]);
        let perlica = &characters[1];
        assert_eq!((perlica.entries.as_slice(), perlica.mods.len(), perlica.active), (&[1, 2][..], 1, true));
        assert_eq!(by_mod(&states, None)[0].name.as_deref(), Some("1"));
        assert!(group_matches(perlica, " 日") && !group_matches(&characters[0], "日"));
    }
}
