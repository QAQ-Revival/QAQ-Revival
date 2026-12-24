//! Everything that floats above a window: menus, dialogs, sheets and messages.
//!
//! One [`Overlay`] belongs to each window. The window's root draws it, so a page only opens things
//! and never places them itself.

pub(crate) mod layer;
pub(crate) mod popup;

use gpui_kit::{
    App, Context, Entity, Global, InteractiveElement, IntoElement, ParentElement, Pixels, Render, Styled, WeakEntity,
    Window, WindowId, base, deferred, div, prelude::FluentBuilder,
};

use crate::{toast::ToastEntry, viewer::open_since};
use layer::Layer;
use popup::Popup;

/// A window below this width, such as the one over a game, has no room for things side by side.
pub(crate) const NARROW: gpui_kit::Pixels = gpui_kit::px(560.);
/// Above what pages defer, below what their dialogs defer.
const PRIORITY: usize = 50;
/// Below a view that covers the window, which draws at 40.
const BENEATH: usize = 30;

#[derive(Default)]
struct Overlays(Vec<(WindowId, WeakEntity<Overlay>)>);

impl Global for Overlays {}

pub struct Overlay {
    pub(crate) popups: Vec<Popup>,
    pub(crate) layers: Vec<Layer>,
    pub(crate) questions: layer::Questions,
    pub(crate) toasts: Vec<ToastEntry>,
    /// What messages leave free at the foot of the window.
    pub(crate) toast_room: Pixels,
    pub(crate) hover: Option<gpui_kit::Task<()>>,
    next: u64,
}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(Overlays::default());
    base::Root::register_plugin::<Overlay>(cx, Overlay::new);
    popup::init(cx);
    layer::init(cx);
}

impl Overlay {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = window.window_handle().window_id();
        let this = cx.weak_entity();
        let overlays = &mut cx.global_mut::<Overlays>().0;
        overlays.retain(|(other, overlay)| *other != id && overlay.upgrade().is_some());
        overlays.push((id, this));
        Self {
            popups: Vec::new(),
            layers: Vec::new(),
            questions: Default::default(),
            toasts: Vec::new(),
            toast_room: Pixels::ZERO,
            hover: None,
            next: 0,
        }
    }

    pub(crate) fn of(window: &Window, cx: &App) -> Option<Entity<Self>> {
        let id = window.window_handle().window_id();
        cx.try_global::<Overlays>()?.0.iter().find(|(other, _)| *other == id)?.1.upgrade()
    }

    /// The overlay of the window the user is in, for messages that come from no window.
    pub(crate) fn current(cx: &App) -> Option<(WindowId, Entity<Self>)> {
        let overlays = &cx.try_global::<Overlays>()?.0;
        let active = cx.active_window().map(|window| window.window_id());
        let find = |wanted: Option<WindowId>| {
            overlays
                .iter()
                .filter(|(id, _)| wanted.is_none_or(|wanted| wanted == *id))
                .find_map(|(id, overlay)| Some((*id, overlay.upgrade()?)))
        };
        active.and_then(|id| find(Some(id))).or_else(|| find(None))
    }

    pub(crate) fn all(cx: &App) -> Vec<Entity<Self>> {
        cx.try_global::<Overlays>()
            .map(|overlays| overlays.0.iter().filter_map(|(_, overlay)| overlay.upgrade()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl base::RootPlugin for Overlay {
    fn has_open_layers(&self, _: &App) -> bool {
        !self.popups.is_empty() || !self.layers.is_empty() || !self.toasts.is_empty()
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covered = open_since(window, cx).map_or(0, |since| self.opened_before(since));
        let mut beneath = self.render_layers(window, cx);
        let above = beneath.split_off(covered);
        let popups = self.render_popups(window, cx);
        let toasts = self.render_toasts_list(window, cx);
        let nothing_above = above.is_empty() && popups.is_none() && toasts.is_none();
        // Both have the same id, so a sheet keeps its state when it moves from one to the other.
        let plane = || div().id("overlay").absolute().inset_0();
        div()
            .size_full()
            .when(!beneath.is_empty(), |root| {
                root.child(deferred(plane().children(beneath)).with_priority(BENEATH))
            })
            .when(!nothing_above, |root| {
                root.child(
                    deferred(plane().children(above).children(popups).children(toasts)).with_priority(PRIORITY),
                )
            })
    }
}
