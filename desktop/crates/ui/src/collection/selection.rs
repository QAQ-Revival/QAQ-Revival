//! Which items are chosen, with Ctrl and Shift as in Explorer.

use std::{collections::HashSet, hash::Hash};

use gpui_kit::Modifiers;

/// The chosen items by what identifies them, so they stay chosen when the list changes.
///
/// ```ignore
/// fn select(&mut self, item: usize, window: &mut Window, cx: &mut Context<Self>) {
///     self.selection.pick(self.shown[item].id, window.modifiers(), self.shown.iter().map(|item| item.id));
///     cx.notify();
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Selection<T> {
    chosen: HashSet<T>,
    anchor: Option<T>,
    current: Option<T>,
}

impl<T> Default for Selection<T> {
    fn default() -> Self {
        Self { chosen: HashSet::new(), anchor: None, current: None }
    }
}

impl<T: Clone + Eq + Hash> Selection<T> {
    /// A click or a step of the keyboard: alone it chooses only this item, with Ctrl it adds or
    /// removes it, with Shift it chooses everything from the last choice to it. `order` lists
    /// all items as they are shown.
    pub fn pick(&mut self, item: T, modifiers: Modifiers, order: impl IntoIterator<Item = T>) {
        self.current = Some(item.clone());
        if modifiers.shift
            && let Some(anchor) = self.anchor.clone()
        {
            let order: Vec<T> = order.into_iter().collect();
            let place = |wanted: &T| order.iter().position(|item| item == wanted);
            if let (Some(from), Some(to)) = (place(&anchor), place(&item)) {
                if !modifiers.control {
                    self.chosen.clear();
                }
                self.chosen.extend(order[from.min(to)..=from.max(to)].iter().cloned());
                return;
            }
        }
        self.anchor = Some(item.clone());
        if modifiers.control {
            self.toggle(item);
        } else {
            self.chosen.clear();
            self.chosen.insert(item);
        }
    }

    /// Adds or removes one item, as its checkbox does.
    pub fn toggle(&mut self, item: T) {
        self.anchor = Some(item.clone());
        self.current = Some(item.clone());
        if !self.chosen.remove(&item) {
            self.chosen.insert(item);
        }
    }

    pub fn choose_all(&mut self, items: impl IntoIterator<Item = T>) {
        self.chosen = items.into_iter().collect();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Forgets items that are gone.
    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.chosen.retain(&keep);
        self.anchor = self.anchor.take().filter(&keep);
        self.current = self.current.take().filter(&keep);
    }

    pub fn contains(&self, item: &T) -> bool {
        self.chosen.contains(item)
    }
    pub fn len(&self) -> usize {
        self.chosen.len()
    }
    pub fn is_empty(&self) -> bool {
        self.chosen.is_empty()
    }
    /// The item the keyboard is at.
    pub fn current(&self) -> Option<&T> {
        self.current.as_ref()
    }
    /// In no particular order.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.chosen.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_adds_and_shift_spans() {
        let mut selection = Selection::default();
        let sorted = |selection: &Selection<i32>| {
            let mut items: Vec<i32> = selection.iter().copied().collect();
            items.sort_unstable();
            items
        };
        let (none, shift, control) = (Modifiers::none(), Modifiers::shift(), Modifiers { control: true, ..Default::default() });
        selection.pick(3, none, 0..9);
        selection.pick(6, control, 0..9);
        assert_eq!(sorted(&selection), [3, 6]);
        selection.pick(4, shift, 0..9);
        assert_eq!(sorted(&selection), [4, 5, 6]);
        selection.pick(8, shift, 0..9);
        assert_eq!(sorted(&selection), [6, 7, 8]);
        assert_eq!(selection.current(), Some(&8));
        selection.pick(1, none, 0..9);
        assert_eq!(sorted(&selection), [1]);
    }
}
