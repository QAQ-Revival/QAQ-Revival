//! A column of things the user puts into an order by dragging.

use std::ops::Range;

use qaqr_ui::{motion, prelude::*};

/// What is being dragged. Each column has its own `list`, so nothing falls into another one.
#[derive(Clone)]
pub struct Dragged {
    pub list: &'static str,
    pub id: SharedString,
}

/// The picture that follows the pointer.
pub struct DragPicture(Box<dyn Fn(&mut App) -> AnyElement>);

impl DragPicture {
    pub fn new(picture: impl Fn(&mut App) -> AnyElement + 'static) -> Self {
        Self(Box::new(picture))
    }
}

impl Render for DragPicture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(cx)
    }
}

/// The order while it is being changed.
#[derive(Default)]
pub struct Sorting {
    dragged: Option<SharedString>,
}

impl Sorting {
    /// Forgets the drag once the button was released. Call it while rendering.
    pub fn settle(&mut self, cx: &App) {
        if self.dragged.is_some() && !cx.has_active_drag() {
            self.dragged = None;
        }
    }

    pub fn is_dragged(&self, id: &str) -> bool {
        self.dragged.as_deref() == Some(id)
    }

    /// The new order when `dragged` is held `offset` below the top of the first slot.
    pub fn moved(&mut self, ids: &[SharedString], dragged: &SharedString, offset: Pixels, step: Pixels) -> Option<Vec<SharedString>> {
        self.dragged = Some(dragged.clone());
        let from = ids.iter().position(|id| id == dragged)?;
        let to = ((offset / step).floor().max(0.) as usize).min(ids.len() - 1);
        shift(ids, from, to)
    }
}

/// Whether a key moves a thing, and then whether down: Alt with an arrow.
pub fn step_of(event: &KeyDownEvent) -> Option<bool> {
    match event.keystroke.key.as_str() {
        "up" if event.keystroke.modifiers.alt => Some(false),
        "down" if event.keystroke.modifiers.alt => Some(true),
        _ => None,
    }
}

/// The order after one step up or down with the keyboard.
pub fn stepped(ids: &[SharedString], id: &SharedString, down: bool) -> Option<Vec<SharedString>> {
    let from = ids.iter().position(|other| other == id)?;
    shift(ids, from, if down { from + 1 } else { from.checked_sub(1)? })
}

fn shift(ids: &[SharedString], from: usize, to: usize) -> Option<Vec<SharedString>> {
    if from == to || to >= ids.len() {
        return None;
    }
    let mut ids = ids.to_vec();
    let id = ids.remove(from);
    ids.insert(to, id);
    Some(ids)
}

/// Puts a new order of the visible things into the whole one; the hidden ones keep their places.
pub fn merge(all: &[SharedString], visible: &[SharedString]) -> Vec<SharedString> {
    let mut next = visible.iter();
    all.iter().map(|id| if visible.contains(id) { next.next().unwrap_or(id).clone() } else { id.clone() }).collect()
}

/// Where a thing stands now, on its way to its slot.
pub fn glide(list: &'static str, id: &SharedString, slot: usize, step: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
    let key = ElementId::from(SharedString::from(format!("{list}-{id}")));
    step * motion::animate(key, slot as f32, motion::NORMAL, window, cx)
}

/// Which `count` of `total` things to show so that the one at `current` is among them.
pub fn window_around(total: usize, count: usize, current: Option<usize>) -> Range<usize> {
    let count = count.min(total);
    match current {
        Some(current) if current >= count => current + 1 - count..current + 1,
        _ => 0..count,
    }
}

#[cfg(test)]
mod tests {
    // The prelude brings GPUI's attribute of the same name.
    use std::prelude::v1::test;

    use super::*;

    fn ids(text: &str) -> Vec<SharedString> {
        text.chars().map(|letter| letter.to_string().into()).collect()
    }

    #[test]
    fn a_dragged_thing_takes_the_slot_below_the_pointer() {
        let mut sorting = Sorting::default();
        let mut held = |offset: f32| sorting.moved(&ids("abcd"), &"b".into(), px(offset), px(50.));
        assert_eq!(held(160.), Some(ids("acdb")));
        assert_eq!(held(900.), Some(ids("acdb")));
        assert_eq!(held(-20.), Some(ids("bacd")));
        assert_eq!(held(70.), None);
    }

    #[test]
    fn hidden_things_keep_their_places() {
        assert_eq!(merge(&ids("aXbcY"), &ids("cab")), ids("cXabY"));
        assert_eq!(stepped(&ids("abc"), &"a".into(), false), None);
        assert_eq!(stepped(&ids("abc"), &"a".into(), true), Some(ids("bac")));
    }

    #[test]
    fn the_current_one_is_always_shown() {
        assert_eq!(window_around(9, 3, Some(1)), 0..3);
        assert_eq!(window_around(9, 3, Some(6)), 4..7);
        assert_eq!(window_around(2, 5, None), 0..2);
    }
}
