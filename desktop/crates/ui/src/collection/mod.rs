//! Grids of cards and lists of rows that draw only what can be seen.
//!
//! ```ignore
//! // In the page: `grid: VirtualState::new(cx)`.
//! VirtualGrid::new("mods", &self.grid, self.shown.len(), cx.processor(|this, item, _, cx| this.card(item, cx)))
//!     .min_width(px(200.))
//!     .aspect(1.32)
//!     .top(px(112.))
//!     .key(cx.processor(|this, item: usize, _, _| this.shown[item].id))
//!     .current(self.current)
//!     .on_select(cx.listener(|this, item: &usize, _, cx| this.select(*item, cx)))
//! ```

mod drag;
mod layout;
mod selection;
mod state;

use std::{marker::PhantomData, rc::Rc, time::Instant};

use gpui_kit::{
    AnyElement, App, AvailableSpace, Axis, Bounds, ContentMask, DispatchPhase, Element, ElementId, GlobalElementId,
    Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement, IntoElement, KeyDownEvent, LayoutId,
    ParentElement, Pixels, Size, RenderOnce, ScrollDelta, ScrollEvent, StatefulInteractiveElement, Style, Styled, Window,
    div, point,
    prelude::FluentBuilder,
    px, relative, size,
};

pub use drag::{DragPlate, ItemDrag, Lift, Moved, Received};
pub use selection::Selection;
pub use state::{Reveal, ScrollPlace, VirtualState};

use crate::{
    focus::CONTROL,
    motion::{NORMAL, ease_out},
    scroll::scrollbar,
    surface::Surface,
    theme::{ThemeExt, radius},
};
use drag::{DragView, Hover};
use layout::{Arrangement, Gap, Layout, Shape, Slot};
use state::{Inner, Moving, Seen, key_of};

/// Pixels a wheel moves for each line the system asks for; three lines are one step.
const WHEEL_LINE: f32 = 36.;
/// Items this far outside are drawn too, so their pictures are ready when they come in.
const AHEAD: f32 = 160.;
/// How near to an edge a drag starts to scroll.
const EDGE: f32 = 56.;

type Draw = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
type On<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type OnDrag<T> = Rc<dyn Fn(&ItemDrag, T, &mut Window, &mut App)>;

#[derive(Clone)]
enum Height {
    Same(Pixels),
    OfWidth(Rc<dyn Fn(Pixels) -> Pixels>),
    Each(Rc<dyn Fn(usize, Size<Pixels>, &App) -> Pixels>),
}

pub struct Cards;
pub struct Rows;

/// Cards of a minimum width that fill the row.
pub type VirtualGrid = Virtual<Cards>;
/// Rows below each other.
pub type VirtualList = Virtual<Rows>;

/// What [`VirtualGrid`] and [`VirtualList`] share. Give it the space of its parent.
///
/// Arrow keys, Home, End and Page keys move the current item once the list has the focus; a
/// click into it gives it the focus.
#[derive(IntoElement)]
pub struct Virtual<K: 'static> {
    id: ElementId,
    state: VirtualState,
    sections: Vec<usize>,
    draw: Draw,
    key: Option<Rc<dyn Fn(usize, &mut Window, &mut App) -> u64>>,
    draw_heading: Option<Draw>,
    header: Option<AnyElement>,
    footer: Option<AnyElement>,
    height: Height,
    min_width: Option<Pixels>,
    max_width: Option<Pixels>,
    max_columns: usize,
    gap: Pixels,
    padding: Pixels,
    bottom: Option<Pixels>,
    top: Pixels,
    heading: Pixels,
    section_gap: Pixels,
    waterfall: bool,
    current: Option<usize>,
    on_select: Option<On<usize>>,
    on_open: Option<On<usize>>,
    on_toggle: Option<On<usize>>,
    on_select_all: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    lift: Option<Rc<dyn Fn(usize, &mut Window, &mut App) -> Lift>>,
    on_move: Option<On<Moved>>,
    accepts: Option<Rc<dyn Fn(&ItemDrag, &App) -> bool>>,
    on_receive: Option<On<Received>>,
    takes: Option<Rc<dyn Fn(&ItemDrag, usize, &App) -> bool>>,
    on_drop_into: Option<OnDrag<usize>>,
    on_near_end: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    kind: PhantomData<K>,
}

impl VirtualGrid {
    /// `draw` makes one card. It is given the size of its cell and should fill it.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        state: &VirtualState,
        count: usize,
        draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        let mut this = Self::build(id.into(), state, count, draw);
        this.min_width = Some(px(200.));
        this.height = Height::OfWidth(Rc::new(|width| width * 1.32));
        this.gap = px(14.);
        this.padding = px(16.);
        this
    }

    /// Cards are at least this wide and share what is left of the row.
    pub fn min_width(mut self, width: Pixels) -> Self {
        self.min_width = Some(width);
        self
    }

    /// Cards are at most this wide. What is left of the row stays free.
    pub fn max_width(mut self, width: Pixels) -> Self {
        self.max_width = Some(width);
        self
    }

    pub fn max_columns(mut self, columns: usize) -> Self {
        self.max_columns = columns;
        self
    }

    /// The height of a card as a multiple of its width.
    pub fn aspect(mut self, ratio: f32) -> Self {
        self.height = Height::OfWidth(Rc::new(move |width| (width * ratio).round()));
        self
    }

    /// The height of a card from its width, such as a square picture with a line of text below.
    pub fn height_of(mut self, height: impl Fn(Pixels) -> Pixels + 'static) -> Self {
        self.height = Height::OfWidth(Rc::new(height));
        self
    }

    /// Puts cards of different heights closely below each other instead of into rows. Such a
    /// grid cannot be reordered by dragging.
    pub fn waterfall(mut self) -> Self {
        self.waterfall = true;
        self
    }
}

impl VirtualList {
    /// `draw` makes one row. It is given the size of its cell and should fill it.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        state: &VirtualState,
        count: usize,
        draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self::build(id.into(), state, count, draw)
    }
}

impl<K: 'static> Virtual<K> {
    fn build<E: IntoElement>(
        id: ElementId,
        state: &VirtualState,
        count: usize,
        draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            id,
            state: state.clone(),
            sections: vec![count],
            draw: Rc::new(move |item, window, cx| draw(item, window, cx).into_any_element()),
            key: None,
            draw_heading: None,
            header: None,
            footer: None,
            height: Height::Same(px(44.)),
            min_width: None,
            max_width: None,
            max_columns: usize::MAX,
            gap: px(2.),
            padding: px(8.),
            bottom: None,
            top: px(0.),
            heading: px(0.),
            section_gap: px(12.),
            waterfall: false,
            current: None,
            on_select: None,
            on_open: None,
            on_toggle: None,
            on_select_all: None,
            lift: None,
            on_move: None,
            accepts: None,
            on_receive: None,
            takes: None,
            on_drop_into: None,
            on_near_end: None,
            kind: PhantomData,
        }
    }

    /// All items are this high.
    pub fn item_height(mut self, height: Pixels) -> Self {
        self.height = Height::Same(height);
        self
    }

    /// A height for each item, from its position and the room for it: its width, and what is visible of the page
    /// between the bar and the lower edge. Asked for every item in each frame, so it should only look something up.
    pub fn heights(mut self, height: impl Fn(usize, Size<Pixels>, &App) -> Pixels + 'static) -> Self {
        self.height = Height::Each(Rc::new(height));
        self
    }

    pub fn gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }

    /// The space around the content.
    pub fn padding(mut self, padding: Pixels) -> Self {
        self.padding = padding;
        self
    }

    /// More space below the last item, where something floats over the list.
    pub fn bottom(mut self, bottom: Pixels) -> Self {
        self.bottom = Some(bottom);
        self
    }

    /// The height of the bar that lies over the upper end. Content begins below it and scrolls
    /// beneath it; headings stick to its lower edge.
    pub fn top(mut self, top: Pixels) -> Self {
        self.top = top;
        self
    }

    /// Something above the first item that scrolls along, as high as it wants to be.
    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Some(header.into_any_element());
        self
    }

    /// Something below the last item that scrolls along.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// Divides the items into sections: how many each has, how high a heading is and what it
    /// shows. The heading of the section in view sticks to the top.
    pub fn sections<E: IntoElement>(
        mut self,
        counts: Vec<usize>,
        heading: Pixels,
        draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.sections = counts;
        self.heading = heading;
        self.draw_heading = Some(Rc::new(move |section, window, cx| draw(section, window, cx).into_any_element()));
        self
    }

    pub fn section_gap(mut self, gap: Pixels) -> Self {
        self.section_gap = gap;
        self
    }

    /// What identifies an item when others come, go or change places. With it the list keeps its
    /// place, hovered and animated parts stay with their item, and a drag moves smoothly.
    pub fn key<T: std::hash::Hash>(mut self, key: impl Fn(usize, &mut Window, &mut App) -> T + 'static) -> Self {
        self.key = Some(Rc::new(move |item, window, cx| key_of(key(item, window, cx))));
        self
    }

    /// The item the keyboard starts from: the selected one.
    pub fn current(mut self, item: Option<usize>) -> Self {
        self.current = item;
        self
    }

    /// The keyboard went to another item. `window.modifiers()` tells whether Shift is held; see
    /// [`Selection::pick`].
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Enter was pressed on the current item.
    pub fn on_open(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    /// Space was pressed on the current item.
    pub fn on_toggle(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Ctrl+A was pressed.
    pub fn on_select_all(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select_all = Some(Rc::new(handler));
        self
    }

    /// Items can be dragged. `lift` is asked when one is grabbed and says what is carried.
    pub fn draggable(mut self, lift: impl Fn(usize, &mut Window, &mut App) -> Lift + 'static) -> Self {
        self.lift = Some(Rc::new(lift));
        self
    }

    /// Items change places by dragging, or with Alt and the arrow keys. Reorder what the page
    /// has with [`Moved::apply`] at once and store it afterwards.
    pub fn on_move(mut self, handler: impl Fn(&Moved, &mut Window, &mut App) + 'static) -> Self {
        self.on_move = Some(Rc::new(handler));
        self
    }

    /// Opens a gap for items dragged from another list when `accepts` says so.
    pub fn on_receive(
        mut self,
        accepts: impl Fn(&ItemDrag, &App) -> bool + 'static,
        handler: impl Fn(&Received, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.accepts = Some(Rc::new(accepts));
        self.on_receive = Some(Rc::new(handler));
        self
    }

    /// Items can be dropped into those items for which `takes` says so, like Mods into a folder.
    pub fn on_drop_into(
        mut self,
        takes: impl Fn(&ItemDrag, usize, &App) -> bool + 'static,
        handler: impl Fn(&ItemDrag, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.takes = Some(Rc::new(takes));
        self.on_drop_into = Some(Rc::new(handler));
        self
    }

    /// Called when the end is less than a screen away, once for each number of items: load more.
    pub fn on_near_end(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_near_end = Some(Rc::new(handler));
        self
    }

    fn reorders(&self) -> bool {
        self.on_move.is_some() && !self.waterfall
    }

    fn handle_key(&self, count: usize) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        let state = self.state.clone();
        let current = self.current.filter(|item| *item < count);
        let (on_select, on_open, on_toggle) = (self.on_select.clone(), self.on_open.clone(), self.on_toggle.clone());
        let on_move = self.on_move.clone().filter(|_| self.reorders());
        let on_select_all = self.on_select_all.clone();
        let sections = self.sections.clone();
        move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if key == "escape" && cx.stop_active_drag(window) {
                cx.stop_propagation();
                return;
            }
            // Keys pressed in a field or button inside an item are not meant for the list.
            if count == 0 || !state.focus_handle().is_focused(window) {
                return;
            }
            let modifiers = event.keystroke.modifiers;
            let (layout, offset, page, single) = {
                let inner = state.0.borrow();
                let height = f32::from(inner.viewport.size.height) - inner.top;
                (inner.layout.clone(), inner.target.unwrap_or(inner.offset) + inner.top, height, inner.layout.columns < 2)
            };
            let step = |from: usize| -> Option<usize> {
                match key {
                    "left" if !single => from.checked_sub(1),
                    "right" if !single => Some(from + 1).filter(|next| *next < count),
                    "up" => layout.beside(from, false),
                    "down" => layout.beside(from, true),
                    _ => None,
                }
            };
            if modifiers.alt && !modifiers.control {
                let (Some(on_move), Some(from)) = (&on_move, current) else { return };
                let Some(to) = step(from) else { return };
                let section = section_of(&sections, from);
                if section_of(&sections, to) != section {
                    return;
                }
                cx.stop_propagation();
                let before = if to > from { to + 1 } else { to };
                on_move(&Moved { items: vec![from], before, section }, window, cx);
                state.reveal(to);
                window.refresh();
                return;
            }
            if key == "a" && modifiers.control && !modifiers.shift {
                if let Some(handler) = &on_select_all {
                    cx.stop_propagation();
                    handler(window, cx);
                }
                return;
            }
            if modifiers.control || modifiers.platform {
                return;
            }
            let run = |handler: &Option<On<usize>>, window: &mut Window, cx: &mut App| {
                if let (Some(handler), Some(item)) = (handler, current) {
                    cx.stop_propagation();
                    handler(&item, window, cx);
                }
            };
            let next = match key {
                "enter" => return run(&on_open, window, cx),
                "space" => return run(&on_toggle, window, cx),
                "home" => Some(0),
                "end" => Some(count - 1),
                "pageup" | "pagedown" => {
                    let from = current.and_then(|item| layout.slot_of(item)).map_or(offset, |slot| slot.y);
                    let to = if key == "pageup" { from - page } else { from + page };
                    layout.first_below(to)
                }
                "up" | "down" | "left" | "right" => match current {
                    Some(from) => step(from),
                    None => layout.first_below(offset),
                },
                _ => return,
            };
            let Some(on_select) = &on_select else { return };
            cx.stop_propagation();
            if let Some(next) = next.filter(|next| Some(*next) != current) {
                on_select(&next, window, cx);
                state.reveal(next);
                window.refresh();
            }
        }
    }

    fn handle_drop(&self) -> impl Fn(&ItemDrag, &mut Window, &mut App) + 'static {
        let (state, sections) = (self.state.clone(), self.sections.clone());
        let (on_move, on_receive, on_drop_into) =
            (self.on_move.clone(), self.on_receive.clone(), self.on_drop_into.clone());
        move |drag, window, cx| {
            let hover = {
                let mut inner = state.0.borrow_mut();
                inner.since_drag = Some(Instant::now());
                inner.hover.take()
            };
            match hover {
                Some(Hover::Into(item)) => {
                    if let Some(handler) = &on_drop_into {
                        handler(drag, item, window, cx);
                    }
                }
                Some(Hover::Between { section, before }) if drag.is_from(&state) => {
                    let items = drag.items().to_vec();
                    // Released where it was picked up. The end of a section and the beginning of
                    // the next one are the same position, but not the same place.
                    let stays = items.last().is_some_and(|last| last - items[0] + 1 == items.len())
                        && (items[0]..=items[items.len() - 1] + 1).contains(&before)
                        && items.iter().all(|item| section_of(&sections, *item) == section);
                    if let Some(handler) = on_move.as_ref().filter(|_| !stays) {
                        handler(&Moved { items, before, section }, window, cx);
                    }
                }
                Some(Hover::Between { section, before }) => {
                    if let Some(handler) = &on_receive {
                        handler(&Received { drag: drag.clone(), before, section }, window, cx);
                    }
                }
                None => {}
            }
        }
    }
}

impl<K: 'static> RenderOnce for Virtual<K> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.sections.iter().sum();
        let state = self.state.clone();
        div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .overflow_hidden()
            // A dialog leaves Enter to a list that opens something with it.
            .when(self.on_open.is_some() || self.on_toggle.is_some(), |list| list.key_context(CONTROL))
            .track_focus(&state.focus_handle())
            .on_key_down(self.handle_key(count))
            .on_drop(self.handle_drop())
            .child(Body { list: self, count, around: (0., 0.) })
            .child(scrollbar("bar", &state, Axis::Vertical, cx))
    }
}

struct Body<K: 'static> {
    list: Virtual<K>,
    count: usize,
    /// How high the header and the footer are.
    around: (f32, f32),
}

struct Frame {
    hitbox: Hitbox,
    /// Drawn in this order, clipped to the list.
    parts: Vec<AnyElement>,
}

impl<K: 'static> Body<K> {
    fn shape(&self, bounds: Bounds<Pixels>) -> Shape {
        let list = &self.list;
        // A heading has its own height and needs no space above it.
        let lead = if list.heading > px(0.) && self.around.0 == 0. { px(0.) } else { list.padding };
        Shape {
            width: bounds.size.width.into(),
            top: f32::from(list.top + lead) + self.around.0,
            sides: list.padding.into(),
            bottom: f32::from(list.bottom.unwrap_or(list.padding)) + self.around.1,
            min_width: list.min_width.map(Into::into),
            max_width: list.max_width.map_or(f32::INFINITY, Into::into),
            max_columns: list.max_columns,
            gap: list.gap.into(),
            heading: list.heading.into(),
            section_gap: list.section_gap.into(),
            waterfall: list.waterfall,
        }
    }

    /// What a drag that is going on points at.
    fn hover(&self, drag: &ItemDrag, inner: &Inner, closed: &Layout, equal: bool, window: &Window, cx: &App) -> Option<Hover> {
        let pointer = window.mouse_position();
        if !inner.viewport.contains(&pointer) || pointer.y - inner.viewport.top() < self.list.top {
            return None;
        }
        let list = &self.list;
        let local = pointer - inner.viewport.origin;
        let (x, y) = (f32::from(local.x), f32::from(local.y) + inner.offset);
        let own = drag.is_from(&list.state);
        let opens = if own {
            list.reorders()
        } else {
            !list.waterfall && list.accepts.as_ref().is_some_and(|accepts| accepts(drag, cx))
        };
        if let Some(takes) = &list.takes {
            let under = |slot: &&Slot| {
                // Leave a margin for the places between items when there are such places.
                let (across, along) = if opens { (slot.width * 0.2, slot.height * 0.25) } else { (0., 0.) };
                (slot.x + across..=slot.x + slot.width - across).contains(&x)
                    && (slot.y + along..=slot.bottom() - along).contains(&y)
            };
            let item = inner.layout.slots.iter().find(under).and_then(|slot| slot.item);
            if let Some(item) = item.filter(|item| !(own && drag.items().contains(item)) && takes(drag, *item, cx)) {
                return Some(Hover::Into(item));
            }
        }
        if !opens {
            return None;
        }
        let lifted = if own { drag.items() } else { &[] };
        let (section, before) = closed.place_at(x, y, &list.sections, equal, lifted);
        Some(Hover::Between { section, before })
    }

    /// Settles the scroll position and lays the items out.
    fn arrange(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let list = &self.list;
        let shape = self.shape(bounds);
        let width = px(shape.column_width());
        // The header scrolls with the items, but is above the first ones. What follows them may be out of sight.
        let below = list.bottom.unwrap_or(list.padding);
        let room = size(width, (bounds.size.height - px(shape.top) - below).max(px(0.)));
        let (equal, same_height) = match &list.height {
            Height::Same(height) => (true, f32::from(*height)),
            Height::OfWidth(height) => (true, f32::from(height(width))),
            Height::Each(_) => (false, 0.),
        };
        let height_of = |item: usize| match &list.height {
            Height::Each(height) => height(item, room, cx).into(),
            _ => same_height,
        };
        let drag = ItemDrag::current(cx);
        let mut inner = list.state.0.borrow_mut();
        let first_frame = inner.shape.is_none();
        inner.viewport = bounds;
        inner.top = list.top.into();

        let mut arrangement = Arrangement::default();
        let mut hover = None;
        if let Some(drag) = &drag {
            if drag.is_from(&list.state) || inner.hover.is_some() {
                inner.since_drag = Some(Instant::now());
            }
            let own = drag.is_from(&list.state);
            let lifted = if own { drag.items().to_vec() } else { Vec::new() };
            let closed = if equal {
                inner.layout.clone()
            } else {
                let closed = Arrangement { lifted: lifted.clone(), gap: None };
                Rc::new(Layout::new(&shape, &list.sections, &closed, height_of))
            };
            hover = self.hover(drag, &inner, &closed, equal, window, cx);
            if let Some(Hover::Between { section, before }) = hover {
                let height = match lifted.first() {
                    _ if equal => same_height,
                    Some(item) => height_of(*item),
                    None => drag.height(),
                };
                arrangement = Arrangement { lifted, gap: Some(Gap { section, before, height }) };
            }
        }
        inner.hover = hover;

        let unchanged = equal
            && inner.shape.as_ref() == Some(&shape)
            && inner.sections == list.sections
            && inner.arrangement == arrangement
            && inner.item_height == same_height;
        if !unchanged {
            inner.layout = Rc::new(Layout::new(&shape, &list.sections, &arrangement, height_of));
            inner.shape = Some(shape);
            inner.sections.clone_from(&list.sections);
            inner.arrangement = arrangement;
            inner.item_height = same_height;
        }
        drop(inner);

        if drag.is_none() {
            let state = list.state.0.clone();
            if let Some(key) = list.key.clone() {
                // Asking for keys runs code of the page, which may use the state.
                let seen = state.borrow().seen.iter().map(|seen| (seen.item, seen.key)).collect::<Vec<_>>();
                let held = seen.iter().all(|(item, id)| *item < self.count && key(*item, window, cx) == *id);
                let keys: Vec<u64> =
                    if held { Vec::new() } else { (0..self.count).map(|item| key(item, window, cx)).collect() };
                let mut inner = state.borrow_mut();
                if held {
                    let kept: std::collections::HashMap<usize, u64> = seen.into_iter().collect();
                    inner.hold_place(self.count, |item| kept.get(&item).copied().unwrap_or_default());
                } else {
                    inner.hold_place(self.count, |item| keys[item]);
                }
            } else {
                state.borrow_mut().hold_place(self.count, |item| item as u64);
            }
        }

        let mut inner = list.state.0.borrow_mut();
        if let Some((item, how)) = inner.reveal.take() {
            inner.reveal_now(item.min(self.count.saturating_sub(1)), how);
        }
        if inner.step() {
            window.request_animation_frame();
        }
        if drag.is_some() && (inner.hover.is_some() || inner.arrangement.gap.is_some()) {
            let y = f32::from(window.mouse_position().y - bounds.top());
            let height = f32::from(bounds.size.height);
            let above = (EDGE - (y - inner.top)).max(0.) / EDGE;
            let below = (EDGE - (height - y)).max(0.) / EDGE;
            let speed = (below.min(1.).powi(2) - above.min(1.).powi(2)) * 14.;
            if speed.abs() > 0.05 {
                inner.target = None;
                inner.offset += speed;
                window.request_animation_frame();
            }
        }
        if !first_frame || inner.layout.height > 0. {
            inner.offset = inner.offset.clamp(0., inner.max_offset());
        }
        if drag.is_none() && inner.since_drag.is_some_and(|since| since.elapsed() > NORMAL * 2) {
            inner.since_drag = None;
            inner.moving.clear();
        }
    }

    fn item(&self, item: usize, key: u64, slot: &Slot, dimmed: bool, window: &mut Window, cx: &mut App) -> AnyElement {
        let list = &self.list;
        let content = (list.draw)(item, window, cx);
        let into = list.state.0.borrow().hover == Some(Hover::Into(item));
        let lifts = list.lift.is_some() || list.reorders();
        let accent = cx.tokens().accent;
        div()
            .id(("item", key))
            .relative()
            .size_full()
            .when(dimmed, |cell| cell.opacity(0.32))
            .when(lifts, |cell| {
                let (lift, draw, state) = (list.lift.clone(), list.draw.clone(), list.state.clone());
                let extent = size(px(slot.width), px(slot.height));
                cell.on_drag(ItemDrag::new(list.state.id()), move |drag, grabbed, window, cx| {
                    let lift = lift.as_ref().map_or_else(|| Lift::one(item), |lift| lift(item, window, cx));
                    drag.start(lift, extent);
                    // Escape has to reach the list.
                    state.focus_handle().focus(window, cx);
                    DragView { item, count: drag.items().len(), size: extent, grabbed, draw: draw.clone() }.open(cx)
                })
            })
            .child(content)
            .when(into, |cell| {
                cell.child(div().absolute().inset_0().rounded(radius::CARD).border_2().border_color(accent))
            })
            .into_any_element()
    }
}

impl<K: 'static> Element for Body<K> {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        Some("items".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size = size(relative(1.).into(), relative(1.).into());
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let (mut header, mut footer) = (self.list.header.take(), self.list.footer.take());
        let inner_width = (bounds.size.width - self.list.padding * 2.).max(px(1.));
        let spacing = f32::from(self.list.padding).min(16.);
        let mut measure = |part: &mut Option<AnyElement>| {
            let space = size(AvailableSpace::Definite(inner_width), AvailableSpace::MinContent);
            part.as_mut().map_or(0., |part| f32::from(part.layout_as_root(space, window, cx).height) + spacing)
        };
        self.around = (measure(&mut header), measure(&mut footer));
        self.arrange(bounds, window, cx);
        let list = &self.list;
        let (layout, offset, dragging) = {
            let inner = list.state.0.borrow();
            (inner.layout.clone(), inner.offset, inner.since_drag.is_some())
        };
        // Whole device pixels keep text sharp while it moves.
        let scale = window.scale_factor();
        let offset = (offset * scale).round() / scale;
        let height = f32::from(bounds.size.height);
        let drag = ItemDrag::current(cx).filter(|drag| drag.is_from(&list.state));
        let mut parts = Vec::new();
        let mut seen = Vec::new();

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let above = f32::from(list.top) + if list.heading > px(0.) { spacing } else { list.padding.into() };
            let below = layout.height - f32::from(list.bottom.unwrap_or(list.padding)) - self.around.1 + spacing;
            for (part, y) in [(header, above), (footer, below)] {
                let Some(mut part) = part else { continue };
                part.prepaint_at(bounds.origin + point(list.padding, px(y - offset)), window, cx);
                parts.push(part);
            }
            for index in layout.visible(offset - AHEAD, offset + height + AHEAD) {
                let slot = layout.slots[index];
                let mut place = point(slot.x, slot.y);
                let mut element = match slot.item {
                    Some(item) => {
                        let key = list.key.as_ref().map_or(item as u64, |key| key(item, window, cx));
                        if slot.bottom() - offset > f32::from(list.top) {
                            seen.push(Seen { key, item, y: slot.y });
                        }
                        if dragging {
                            place = self.moving(key, place, window);
                        }
                        let dimmed = drag.as_ref().is_some_and(|drag| drag.items().contains(&item));
                        self.item(item, key, &slot, dimmed, window, cx)
                    }
                    None => gap(cx),
                };
                let space = size(AvailableSpace::Definite(px(slot.width)), AvailableSpace::Definite(px(slot.height)));
                element.layout_as_root(space, window, cx);
                element.prepaint_at(bounds.origin + point(px(place.x), px(place.y - offset)), window, cx);
                parts.push(element);
            }
            if let Some(draw) = &list.draw_heading {
                let (top, high) = (f32::from(list.top), f32::from(list.heading));
                for heading in &layout.headings {
                    let natural = heading.y - offset;
                    let y = natural.max(top.min(heading.end - offset - high));
                    if y + high < top || y > height {
                        continue;
                    }
                    let content = draw(heading.section, window, cx);
                    let mut element = self.heading(heading.section, content, natural < top - 0.5, cx);
                    let space = size(
                        AvailableSpace::Definite(bounds.size.width),
                        AvailableSpace::Definite(list.heading),
                    );
                    element.layout_as_root(space, window, cx);
                    element.prepaint_at(bounds.origin + point(px(0.), px(y)), window, cx);
                    parts.push(element);
                }
            }
        });
        let near_end = {
            let mut inner = list.state.0.borrow_mut();
            inner.seen = seen;
            let near = layout.height - offset < height * 2.;
            near && inner.announced.replace(self.count) != Some(self.count)
        };
        if let Some(handler) = list.on_near_end.clone().filter(|_| near_end) {
            window.defer(cx, move |window, cx| handler(window, cx));
        }
        Frame { hitbox, parts }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (state, hitbox, view) = (self.list.state.clone(), frame.hitbox.clone(), window.current_view());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.modifiers.control || !hitbox.should_handle_scroll(window) {
                return;
            }
            let mut inner = state.0.borrow_mut();
            let limit = inner.max_offset();
            let from = inner.target.unwrap_or(inner.offset);
            let (distance, steps) = match event.delta {
                ScrollDelta::Lines(lines) => (lines.y * WHEEL_LINE, true),
                ScrollDelta::Pixels(pixels) => (pixels.y.into(), false),
            };
            let to = (from - distance).clamp(0., limit);
            // At its end the list leaves the wheel to what is around it.
            if (to - from).abs() < 0.01 {
                return;
            }
            if steps {
                inner.target = Some(to);
            } else {
                inner.offset = to;
                inner.target = None;
            }
            cx.stop_propagation();
            cx.notify(view);
        });
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for part in &mut frame.parts {
                part.paint(window, cx);
            }
        });
    }
}

impl<K: 'static> Body<K> {
    /// Where an item is drawn while others make room or close up.
    fn moving(&self, key: u64, to: gpui_kit::Point<f32>, window: &mut Window) -> gpui_kit::Point<f32> {
        let mut inner = self.list.state.0.borrow_mut();
        let now = Instant::now();
        let moving = inner.moving.entry(key).or_insert(Moving { from: to, to, since: now });
        let progress = ((now - moving.since).as_secs_f32() / NORMAL.as_secs_f32()).min(1.);
        let eased = ease_out(progress);
        let at = point(
            moving.from.x + (moving.to.x - moving.from.x) * eased,
            moving.from.y + (moving.to.y - moving.from.y) * eased,
        );
        if moving.to != to {
            *moving = Moving { from: at, to, since: now };
            window.request_animation_frame();
        } else if progress < 1. {
            window.request_animation_frame();
        }
        at
    }

    fn heading(&self, section: usize, content: AnyElement, stuck: bool, cx: &App) -> AnyElement {
        let tokens = cx.tokens();
        let at_top = self.list.top <= px(0.);
        // The headings may have the same buttons, which only differ by where they are.
        div()
            .id(("section", section))
            .size_full()
            .px(self.list.padding)
            .when(stuck, |strip| {
                strip
                    .bar(tokens)
                    .border_b_1()
                    .border_color(tokens.line)
                    .when(at_top, |strip| strip.rounded_t(radius::ISLAND - px(1.)))
                    .block_mouse_except_scroll()
            })
            .child(content)
            .into_any_element()
    }
}

/// The section an item is in.
fn section_of(sections: &[usize], item: usize) -> usize {
    let mut end = 0;
    let found = sections.iter().position(|size| {
        end += size;
        item < end
    });
    found.unwrap_or_default()
}

/// The place that opens for what is being dragged.
fn gap(cx: &App) -> AnyElement {
    let tokens = cx.tokens();
    div()
        .size_full()
        .rounded(radius::CARD)
        .bg(tokens.accent_soft)
        .border_1()
        .border_dashed()
        .border_color(tokens.accent.opacity(0.7))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{Context, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext};

    use super::*;

    struct Page {
        state: VirtualState,
        rows: Vec<char>,
        moves: Rc<RefCell<Vec<Moved>>>,
        /// How many rows stand under each heading, for a list with headings.
        sections: Vec<usize>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let list = VirtualList::new("rows", &self.state, self.rows.len(), |_, _, _| div().size_full());
            let sections = self.sections.clone();
            list.when(!sections.is_empty(), |list| list.sections(sections, px(40.), |_, _, _| div()))
                .item_height(px(40.))
                .gap(px(0.))
                .padding(px(0.))
                .on_move(cx.listener(|this, moved: &Moved, _, cx| {
                    moved.apply(&mut this.rows);
                    this.moves.borrow_mut().push(moved.clone());
                    cx.notify();
                }))
        }
    }

    /// The middle of the row at a place in the list, headings included.
    fn row(index: usize) -> gpui_kit::Point<Pixels> {
        point(px(30.), px(40. * index as f32 + 20.))
    }

    fn drag(cx: &mut VisualTestContext, from: usize, to: usize) {
        let left = MouseButton::Left;
        cx.simulate_mouse_down(row(from), left, Modifiers::default());
        cx.simulate_mouse_move(row(from) + point(px(9.), px(0.)), left, Modifiers::default());
        cx.simulate_mouse_move(row(to), left, Modifiers::default());
        // The list looks at the pointer when it is drawn.
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn release(cx: &mut VisualTestContext, at: usize) {
        cx.simulate_mouse_up(row(at), MouseButton::Left, Modifiers::default());
    }

    #[gpui_kit::test]
    fn a_drag_moves_a_row_and_escape_leaves_it(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (page, cx) = cx.add_window_view(|_, cx| Page {
            state: VirtualState::new(cx),
            rows: "abcde".chars().collect(),
            moves: moves.clone(),
            sections: Vec::new(),
        });
        drag(cx, 0, 2);
        release(cx, 2);
        assert_eq!(*moves.borrow(), [Moved { items: vec![0], before: 3, section: 0 }]);
        assert_eq!(page.read_with(cx, |page, _| page.rows.iter().collect::<String>()), "bcade");

        drag(cx, 0, 3);
        assert!(cx.update(|_, cx| cx.has_active_drag()));
        cx.simulate_keystrokes("escape");
        assert!(!cx.update(|_, cx| cx.has_active_drag()));
        release(cx, 3);
        assert_eq!(moves.borrow().len(), 1);
    }

    #[gpui_kit::test]
    fn a_row_can_go_below_a_heading_without_rows(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, cx| Page {
            state: VirtualState::new(cx),
            rows: "abc".chars().collect(),
            moves: moves.clone(),
            sections: vec![3, 0],
        });
        // Its position among the rows is the same as before, and it still is somewhere else.
        drag(cx, 3, 6);
        release(cx, 6);
        assert_eq!(*moves.borrow(), [Moved { items: vec![2], before: 3, section: 1 }]);
        drag(cx, 1, 1);
        release(cx, 1);
        assert_eq!(moves.borrow().len(), 1);
    }
}
