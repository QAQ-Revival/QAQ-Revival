//! What is carried when items are dragged.

use std::{
    any::Any,
    cell::{OnceCell, RefCell},
    rc::{Rc, Weak},
};

use gpui_kit::{
    AnyElement, App, AppContext, Context, IntoElement, ParentElement, Pixels, Point, Render, SharedString, Size,
    Styled, Window, div, point, prelude::FluentBuilder, px,
};

use crate::{
    icon::{Lucide, icon},
    surface::Surface,
    theme::{FONT, ThemeExt, radius, text},
};

/// What the page wants carried when an item is grabbed. See [`draggable`](super::Virtual::draggable).
pub struct Lift {
    items: Vec<usize>,
    payload: Rc<dyn Any>,
}

impl Lift {
    pub fn one(item: usize) -> Self {
        Self::many(vec![item])
    }

    /// Several items at once, such as all that are selected.
    pub fn many(mut items: Vec<usize>) -> Self {
        items.sort_unstable();
        items.dedup();
        Self { items, payload: Rc::new(()) }
    }

    /// A value for whoever receives the items.
    pub fn with(mut self, payload: impl Any) -> Self {
        self.payload = Rc::new(payload);
        self
    }
}

/// Items on their way. GPUI's `on_drop::<ItemDrag>` and `drag_over::<ItemDrag>` receive it too,
/// so any element can be a place to drop them.
#[derive(Clone)]
pub struct ItemDrag(Rc<Carried>);

pub(super) struct Carried {
    source: usize,
    grabbed: OnceCell<(Lift, Size<Pixels>)>,
}

thread_local! {
    /// The drag that is going on. GPUI drops the value when it ends.
    static CURRENT: RefCell<Weak<Carried>> = const { RefCell::new(Weak::new()) };
}

impl ItemDrag {
    pub(super) fn new(source: usize) -> Self {
        Self(Rc::new(Carried { source, grabbed: OnceCell::new() }))
    }

    pub(super) fn start(&self, lift: Lift, size: Size<Pixels>) {
        let _ = self.0.grabbed.set((lift, size));
        CURRENT.set(Rc::downgrade(&self.0));
    }

    /// The items being dragged now, from any list.
    pub fn current(cx: &App) -> Option<Self> {
        if !cx.has_active_drag() {
            return None;
        }
        CURRENT.with_borrow(Weak::upgrade).map(Self)
    }

    /// Their positions in the list they come from, in ascending order.
    pub fn items(&self) -> &[usize] {
        self.0.grabbed.get().map_or(&[], |grabbed| &grabbed.0.items)
    }

    /// The value the page attached with [`Lift::with`], when it is of this type.
    pub fn payload<T: 'static>(&self) -> Option<&T> {
        self.0.grabbed.get()?.0.payload.downcast_ref()
    }

    /// Whether the items come from the list with this state.
    pub fn is_from(&self, state: &super::VirtualState) -> bool {
        self.0.source == state.id()
    }

    pub(super) fn height(&self) -> f32 {
        self.0.grabbed.get().map_or(0., |grabbed| grabbed.1.height.into())
    }
}

/// A new place for items of one list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    /// Their positions now, in ascending order.
    pub items: Vec<usize>,
    /// The position now of the item they go before. The length of the list means the end.
    pub before: usize,
    /// The section they are put into.
    pub section: usize,
}

impl Moved {
    /// Carries the move out. Do this at once, then store it: the list shows what the page has.
    pub fn apply<T>(&self, list: &mut Vec<T>) {
        let mut rest = Vec::with_capacity(list.len());
        let mut moving = Vec::with_capacity(self.items.len());
        let mut at = self.before;
        for (index, item) in list.drain(..).enumerate() {
            if self.items.binary_search(&index).is_ok() {
                at -= usize::from(index < self.before);
                moving.push(item);
            } else {
                rest.push(item);
            }
        }
        let at = at.min(rest.len());
        rest.splice(at..at, moving);
        *list = rest;
    }
}

/// Where a drag from another list was released.
#[derive(Clone)]
pub struct Received {
    pub drag: ItemDrag,
    pub before: usize,
    pub section: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hover {
    Between { section: usize, before: usize },
    Into(usize),
}

type Picture = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

/// The items under the pointer while they are dragged.
pub(super) struct DragView {
    pub item: usize,
    pub count: usize,
    pub size: Size<Pixels>,
    /// From the item's corner to the pointer.
    pub grabbed: Point<Pixels>,
    pub draw: Picture,
}

impl DragView {
    pub fn open(self, cx: &mut App) -> gpui_kit::Entity<Self> {
        cx.new(|_| self)
    }
}

impl Render for DragView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let item = (self.draw)(self.item, window, cx);
        // Wide rows are carried by a shorter plate, held where they were grabbed.
        let width = self.size.width.min(px(320.));
        let shift = (self.grabbed.x - width / 2.).clamp(px(0.), (self.size.width - width).max(px(0.)));
        // It is drawn outside of the page and inherits none of its text style.
        div()
            .font_family(FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .relative()
            .left(shift)
            .w(width)
            .h(self.size.height)
            .child(
            div()
                .size_full()
                .opacity(0.94)
                .rounded(radius::CARD)
                .overflow_hidden()
                .bg(tokens.surface2)
                .shadow(tokens.shadow_popover())
                .child(item),
        )
        .when(self.count > 1, |view| {
            view.child(
                div()
                    .absolute()
                    .top(px(-8.))
                    .right(px(-8.))
                    .h(px(22.))
                    .min_w(px(22.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(tokens.accent)
                    .text_color(tokens.accent_fg)
                    .text_size(text::TINY)
                    .child(SharedString::from(self.count.to_string())),
            )
        })
    }
}

/// A small plate with a name, for dragging something that is not an item of a list.
pub struct DragPlate {
    name: SharedString,
    icon: Lucide,
    grabbed: Point<Pixels>,
}

impl DragPlate {
    /// Hand it to GPUI's `on_drag`: `.on_drag(value, DragPlate::of("name", Lucide::Tag))`.
    pub fn of<T>(
        name: impl Into<SharedString>,
        icon: Lucide,
    ) -> impl Fn(&T, Point<Pixels>, &mut Window, &mut App) -> gpui_kit::Entity<Self> + 'static {
        let name = name.into();
        move |_, grabbed, _, cx| cx.new(|_| Self { name: name.clone(), icon, grabbed })
    }
}

impl Render for DragPlate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let place = self.grabbed + point(px(10.), px(8.));
        div().font_family(FONT).pl(place.x).pt(place.y).child(
            div()
                .glass(&tokens, radius::CONTROL)
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(text::SMALL)
                .text_color(tokens.fg)
                .child(icon(self.icon, px(14.), tokens.fg2))
                .child(self.name.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moved_items_keep_their_order() {
        let moved = |items: &[usize], before| {
            let mut list = vec!['a', 'b', 'c', 'd', 'e'];
            Moved { items: items.to_vec(), before, section: 0 }.apply(&mut list);
            list.into_iter().collect::<String>()
        };
        assert_eq!(moved(&[1], 4), "acdbe");
        assert_eq!(moved(&[3], 0), "dabce");
        assert_eq!(moved(&[0, 2], 5), "bdeac");
        assert_eq!(moved(&[1, 3], 2), "abdce");
    }
}
