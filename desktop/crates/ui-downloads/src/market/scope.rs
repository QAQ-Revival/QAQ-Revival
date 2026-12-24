//! Which characters an operation covers: a column with all of them and how many Mods they have.

use std::collections::{BTreeMap, BTreeSet};

use qaqr_ui::prelude::*;

/// Nothing chosen means every character.
#[derive(Default)]
pub struct Scope {
    pub characters: Vec<(SharedString, usize)>,
    chosen: BTreeSet<SharedString>,
}

impl Scope {
    /// Replaces the characters and how many Mods each has. A choice stays as far as it still
    /// exists.
    pub fn set(&mut self, counts: &BTreeMap<String, usize>) {
        self.characters = counts.iter().map(|(name, count)| (name.clone().into(), *count)).collect();
        self.chosen.retain(|name| counts.contains_key(name.as_ref()));
    }

    /// Takes a character in or out; `None` goes back to all of them.
    pub fn pick(&mut self, character: Option<SharedString>) {
        match character {
            None => self.chosen.clear(),
            Some(name) => {
                if !self.chosen.remove(&name) {
                    self.chosen.insert(name);
                }
            }
        }
    }

    pub fn is_all(&self) -> bool {
        self.chosen.is_empty()
    }

    pub fn covers(&self, character: &str) -> bool {
        self.chosen.is_empty() || self.chosen.contains(character)
    }

    /// The chosen names, empty for all.
    pub fn names(&self) -> Vec<String> {
        self.chosen.iter().map(|name| name.to_string()).collect()
    }

    pub fn total(&self) -> usize {
        self.characters.iter().map(|(_, count)| count).sum()
    }
}

/// The column. `on_pick` gets the character, or nothing for "all".
pub fn scope_column<V: 'static>(
    state: &VirtualState,
    scope: fn(&V) -> &Scope,
    locked: bool,
    on_pick: fn(&mut V, Option<SharedString>, &mut Context<V>),
    view: &V,
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let entity = cx.entity();
    let count = scope(view).characters.len() + 1;
    let row = move |index: usize, _: &mut Window, cx: &mut App| {
        let tokens = cx.tokens().clone();
        let scope = scope(entity.read(cx));
        let (name, count, chosen) = match index.checked_sub(1).and_then(|index| scope.characters.get(index)) {
            Some((name, count)) => (Some(name.clone()), *count, !scope.is_all() && scope.covers(name)),
            None => (None, scope.total(), scope.is_all()),
        };
        let label = name.clone().unwrap_or_else(|| t!("characters.filter.all").into());
        let entity = entity.clone();
        div()
            .id(("scope", index))
            .size_full()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(radius::CONTROL)
            .text_color(if chosen { tokens.accent_text } else { tokens.fg })
            .when(chosen, |row| row.bg(tokens.accent_soft))
            .when(locked, |row| row.opacity(0.6))
            .when(!locked, |row| {
                row.cursor_pointer().when(!chosen, |row| row.hover(|style| style.bg(tokens.hover))).on_click(
                    move |_, _, cx| {
                        let name = name.clone();
                        entity.update(cx, |view, cx| on_pick(view, name, cx));
                    },
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(count.to_string()))
    };
    VirtualList::new("scope", state, count, row).item_height(px(32.)).padding(px(0.)).gap(px(1.))
}
