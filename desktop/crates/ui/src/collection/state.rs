//! What a grid or list remembers between frames.

use std::{cell::RefCell, collections::HashMap, hash::Hash, rc::Rc, time::Instant};

use gpui_kit::{App, Bounds, FocusHandle, Pixels, Point, Size, base::ScrollbarHandle, point, px, size};

use super::{
    drag::Hover,
    layout::{Arrangement, Layout, Shape},
};

/// Where a list stands. Keep it when a page is left and hand it back to [`VirtualState::restore`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollPlace(pub(super) f32);

/// Where an item is brought to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reveal {
    /// Scrolls as little as possible, not at all when the item can be seen.
    #[default]
    Nearest,
    Center,
    Top,
}

/// An item seen in the last frame, by which the list finds its place again.
pub(super) struct Seen {
    pub key: u64,
    pub item: usize,
    /// Where it was in the content.
    pub y: f32,
}

pub(super) struct Inner {
    pub focus: FocusHandle,
    pub viewport: Bounds<Pixels>,
    /// The part of the viewport covered by a bar.
    pub top: f32,
    pub offset: f32,
    /// Where a wheel step or a jump is gliding to.
    pub target: Option<f32>,
    pub stepped: Option<Instant>,
    pub reveal: Option<(usize, Reveal)>,
    pub seen: Vec<Seen>,
    pub shape: Option<Shape>,
    pub sections: Vec<usize>,
    pub arrangement: Arrangement,
    pub item_height: f32,
    pub layout: Rc<Layout>,
    /// Items on their way to a new place while others are dragged.
    pub moving: HashMap<u64, Moving>,
    pub hover: Option<Hover>,
    pub since_drag: Option<Instant>,
    /// The number of items for which the end was announced.
    pub announced: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct Moving {
    pub from: Point<f32>,
    pub to: Point<f32>,
    pub since: Instant,
}

/// The scroll position, focus and drag of a [`VirtualGrid`](super::VirtualGrid) or
/// [`VirtualList`](super::VirtualList). The page keeps it; copies share one state.
#[derive(Clone)]
pub struct VirtualState(pub(super) Rc<RefCell<Inner>>);

impl VirtualState {
    pub fn new(cx: &mut App) -> Self {
        Self(Rc::new(RefCell::new(Inner {
            focus: cx.focus_handle().tab_stop(true),
            viewport: Bounds::default(),
            top: 0.,
            offset: 0.,
            target: None,
            stepped: None,
            reveal: None,
            seen: Vec::new(),
            shape: None,
            sections: Vec::new(),
            arrangement: Arrangement::default(),
            item_height: 0.,
            layout: Rc::default(),
            moving: HashMap::new(),
            hover: None,
            since_drag: None,
            announced: None,
        })))
    }

    /// Takes the keyboard when focused.
    pub fn focus_handle(&self) -> FocusHandle {
        self.0.borrow().focus.clone()
    }

    /// Scrolls until the item can be seen. It glides when it is near.
    pub fn reveal(&self, item: usize) {
        self.reveal_at(item, Reveal::Nearest);
    }

    pub fn reveal_at(&self, item: usize, place: Reveal) {
        self.0.borrow_mut().reveal = Some((item, place));
    }

    /// Call it when a filter or another folder shows different items.
    pub fn scroll_to_top(&self) {
        let mut inner = self.0.borrow_mut();
        inner.offset = 0.;
        inner.target = None;
        inner.reveal = None;
        inner.announced = None;
        inner.seen.clear();
    }

    pub fn place(&self) -> ScrollPlace {
        ScrollPlace(self.0.borrow().offset)
    }

    pub fn restore(&self, place: ScrollPlace) {
        self.scroll_to_top();
        self.0.borrow_mut().offset = place.0;
    }

    /// How many cards stand side by side in the last frame.
    pub fn columns(&self) -> usize {
        self.0.borrow().layout.columns.max(1)
    }

    /// True while something hovers that would be put into this list.
    pub fn is_drop_target(&self) -> bool {
        self.0.borrow().hover.is_some()
    }

    pub(super) fn id(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
}

impl Inner {
    pub fn max_offset(&self) -> f32 {
        (self.layout.height - f32::from(self.viewport.size.height)).max(0.)
    }

    /// Glides to an offset, or jumps closer first when it is far away.
    pub fn glide_to(&mut self, offset: f32) {
        let offset = offset.clamp(0., self.max_offset());
        let reach = f32::from(self.viewport.size.height) * 1.2;
        self.offset = self.offset.clamp(offset - reach, offset + reach);
        self.target = Some(offset);
    }

    /// Moves towards the target. Returns whether it is still moving.
    pub fn step(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = self.stepped.replace(now).map_or(1. / 120., |last| (now - last).as_secs_f32()).min(0.05);
        let Some(target) = self.target else {
            self.stepped = None;
            return false;
        };
        let target = target.clamp(0., self.max_offset());
        self.offset += (target - self.offset) * (1. - (-elapsed * 19.).exp());
        if (target - self.offset).abs() < 0.4 {
            self.offset = target;
            self.target = None;
            self.stepped = None;
            return false;
        }
        true
    }

    pub fn reveal_now(&mut self, item: usize, how: Reveal) {
        let Some(slot) = self.layout.slot_of(item).copied() else { return };
        let height = f32::from(self.viewport.size.height);
        let heading = self.shape.as_ref().map_or(0., |shape| shape.heading);
        let margin = 8.;
        let (top, bottom) = (slot.y - self.top - heading - margin, slot.bottom() + margin - height);
        let current = self.target.unwrap_or(self.offset);
        let offset = match how {
            Reveal::Center => slot.y + slot.height / 2. - (self.top + height) / 2.,
            Reveal::Top => top,
            Reveal::Nearest if current > top => top,
            Reveal::Nearest if current < bottom => bottom.min(top),
            Reveal::Nearest => return,
        };
        if self.seen.is_empty() {
            // The first frame starts there.
            self.offset = offset.clamp(0., self.max_offset());
        } else {
            self.glide_to(offset);
        }
    }

    /// Keeps what was on the screen in its place when items came, went or moved.
    pub fn hold_place(&mut self, count: usize, key: impl Fn(usize) -> u64) {
        if self.offset < 1. || self.seen.is_empty() {
            return;
        }
        let held = |seen: &Seen| seen.item < count && key(seen.item) == seen.key;
        let anchor = if self.seen.iter().all(held) {
            self.seen.first().map(|seen| (seen.item, seen.y))
        } else {
            let seen: HashMap<u64, f32> = self.seen.iter().map(|seen| (seen.key, seen.y)).collect();
            (0..count)
                .filter_map(|item| Some((item, *seen.get(&key(item))?)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let Some((item, y)) = anchor else { return };
        let Some(slot) = self.layout.slot_of(item) else { return };
        let shift = slot.y - y;
        if shift.abs() > 0.5 {
            self.offset += shift;
            self.target = self.target.map(|target| target + shift);
        }
    }
}

impl ScrollbarHandle for VirtualState {
    /// The part below the bar: the scrollbar ends there.
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let inner = self.0.borrow();
        Bounds::from_corners(inner.viewport.origin + point(px(0.), px(inner.top)), inner.viewport.bottom_right())
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.), px(-self.0.borrow().offset))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let mut inner = self.0.borrow_mut();
        inner.offset = (-f32::from(offset.y)).clamp(0., inner.max_offset());
        inner.target = None;
    }

    fn content_size(&self) -> Size<Pixels> {
        let inner = self.0.borrow();
        size(inner.viewport.size.width, px(inner.layout.height - inner.top))
    }
}

pub(super) fn key_of(value: impl Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, size};

    fn layout(sections: &[usize]) -> Rc<Layout> {
        let shape = Shape {
            width: 100.,
            top: 0.,
            sides: 0.,
            bottom: 0.,
            min_width: None,
            max_width: f32::INFINITY,
            max_columns: 1,
            gap: 0.,
            heading: 0.,
            section_gap: 0.,
            waterfall: false,
        };
        Rc::new(Layout::new(&shape, sections, &Arrangement::default(), |_| 50.))
    }

    #[gpui_kit::test]
    fn the_place_is_kept_but_scrolling_is_not_undone(cx: &mut TestAppContext) {
        let state = cx.update(VirtualState::new);
        let mut inner = state.0.borrow_mut();
        inner.viewport = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(200.)));
        inner.layout = layout(&[100]);
        inner.offset = 510.;
        inner.seen = (10..14).map(|item| Seen { key: item as u64, item, y: item as f32 * 50. }).collect();

        // The wheel moved it after that frame.
        inner.offset = 700.;
        inner.hold_place(100, |item| item as u64);
        assert_eq!(inner.offset, 700.);

        // Two items came before, and the first one seen is gone.
        inner.layout = layout(&[101]);
        let key = |item: usize| match item {
            0 | 1 => 900 + item as u64,
            2..12 => item as u64 - 2,
            _ => item as u64 - 1,
        };
        inner.hold_place(101, key);
        assert_eq!(inner.offset, 750.);
    }
}
