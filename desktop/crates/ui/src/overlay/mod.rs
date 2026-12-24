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
        // A step of a dialog can take the focused control with it. The dialog still gets the keys.
        cx.on_focus_lost(window, |overlay, window, cx| overlay.take_focus(window, cx)).detach();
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{
        AppContext, Modifiers, StatefulInteractiveElement, TestAppContext, VisualTestContext, point, px,
    };

    use super::*;
    use crate::{
        button::IconButton,
        dialog::{DialogButton, Question, Sheet},
        icon::Lucide,
        menu::{Menu, MenuItem, open_menu_at},
    };

    type Open = fn(&mut Window, &mut App);

    /// Does something when clicked, and counts how often its hint was made.
    struct Page {
        hints: Rc<Cell<usize>>,
        open: Open,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (hints, open) = (self.hints.clone(), self.open);
            div().size_full().child(
                div()
                    .id("open")
                    .size(px(100.))
                    .tooltip(move |_, cx| {
                        hints.set(hints.get() + 1);
                        cx.new(|_| Nothing).into()
                    })
                    .on_click(move |_, window, cx| open(window, cx)),
            )
        }
    }

    struct Nothing;

    impl Render for Nothing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn window<'a>(hints: &Rc<Cell<usize>>, open: Open, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
        let hints = hints.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let page = cx.new(|_| Page { hints, open });
            base::Root::new(page, window, cx)
        });
        cx
    }

    fn frames(cx: &mut VisualTestContext) {
        for _ in 0..4 {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
    }

    fn entries() -> Menu {
        Menu::new().items((0..8).map(|index| MenuItem::new(format!("{index}"))))
    }

    #[gpui_kit::test]
    fn the_hint_of_what_opened_a_layer_stays_away(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        cx.update(init);
        cx.update(crate::viewer::init);
        let opens: [(Open, usize); 4] = [
            (|_, _| {}, 1),
            (|window, cx| open_menu_at(point(px(300.), px(300.)), |_, _| entries(), window, cx), 0),
            (
                |window, cx| {
                    Sheet::new("").open(window, cx);
                },
                0,
            ),
            (|window, cx| Question::new("").then(window, cx, |_, _| {}), 0),
        ];
        for (index, (open, expected)) in opens.into_iter().enumerate() {
            let hints = Rc::new(Cell::new(0));
            let cx = window(&hints, open, cx);
            let place = point(px(50.), px(50.));
            cx.simulate_mouse_move(place, None, Modifiers::default());
            cx.simulate_click(place, Modifiers::default());
            frames(cx);
            if index == 0 {
                // A click alone takes the hint away; the next move asks for it again.
                cx.simulate_mouse_move(place + point(px(1.), px(0.)), None, Modifiers::default());
            }
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            assert_eq!(hints.get(), expected, "case {index}");
        }
    }

    /// A button with a panel, in which a button has a menu.
    struct Nested {
        picked: Rc<Cell<usize>>,
    }

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let picked = self.picked.clone();
            let panel = move |_: &mut Window, _: &mut App| {
                let picked = picked.clone();
                let inner = IconButton::new("inner", Lucide::Ellipsis, "").size(px(40.)).menu(move |_, _| {
                    let picked = picked.clone();
                    Menu::new().item(MenuItem::new("entry").on_click(move |_, _, _| picked.set(picked.get() + 1)))
                });
                div().size(px(300.)).child(inner)
            };
            div().size_full().child(IconButton::new("outer", Lucide::Ellipsis, "").size(px(100.)).popover(panel))
        }
    }

    #[gpui_kit::test]
    fn a_menu_in_a_panel_leaves_the_panel_open(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        cx.update(init);
        cx.update(crate::viewer::init);
        let picked = Rc::new(Cell::new(0));
        let shown = picked.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let page = cx.new(|_| Nested { picked: shown });
            base::Root::new(page, window, cx)
        });
        let press = |x: f32, y: f32, cx: &mut VisualTestContext| {
            frames(cx);
            cx.simulate_click(point(px(x), px(y)), Modifiers::default());
            frames(cx);
            cx.update(|window, cx| Overlay::of(window, cx).map_or(0, |overlay| overlay.read(cx).popups.len()))
        };
        let (outer, inner, entry, panel, outside) = ((50., 50.), (30., 127.), (40., 170.), (290., 390.), (600., 500.));
        frames(cx);
        assert_eq!(press(outer.0, outer.1, cx), 1);
        assert_eq!(press(inner.0, inner.1, cx), 2);
        assert_eq!(press(entry.0, entry.1, cx), 1, "choosing closes the menu alone");
        assert_eq!(picked.get(), 1);
        assert_eq!(press(inner.0, inner.1, cx), 2);
        assert_eq!(press(panel.0, panel.1, cx), 1, "so does a press on the panel");
        assert_eq!(press(inner.0, inner.1, cx), 2);
        cx.simulate_keystrokes("escape");
        frames(cx);
        assert_eq!(press(inner.0, inner.1, cx), 2, "and Escape");
        assert_eq!(press(outside.0, outside.1, cx), 0);
    }

    #[gpui_kit::test]
    fn enter_confirms_after_the_focused_control_has_gone(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        cx.update(init);
        cx.update(crate::viewer::init);
        let cx = window(&Rc::default(), |_, _| {}, cx);
        let field = cx.update(|_, cx| cx.focus_handle());
        let (confirmed, gone) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        cx.update(|window, cx| {
            let (field, confirmed, gone) = (field.clone(), confirmed.clone(), gone.clone());
            Sheet::new("")
                .body_with(move |_, _| {
                    let field = div().id("field").size(px(20.)).track_focus(&field);
                    div().children((!gone.get()).then_some(field))
                })
                .buttons(move |_, _| {
                    let confirmed = confirmed.clone();
                    let count = move |_: &mut Window, _: &mut App| confirmed.set(confirmed.get() + 1);
                    vec![DialogButton::new("").primary().keep_open().on_click(count)]
                })
                .open(window, cx);
        });
        frames(cx);
        cx.update(|window, cx| window.focus(&field, cx));
        frames(cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(confirmed.get(), 1);
        gone.set(true);
        cx.update(|window, _| window.refresh());
        frames(cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(confirmed.get(), 2);
    }

    #[gpui_kit::test]
    fn an_entry_beneath_a_resting_pointer_is_not_chosen(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        cx.update(init);
        cx.update(crate::viewer::init);
        let cx = window(&Rc::default(), |_, _| {}, cx);
        // At the lower edge the menu moves up until it fits, so that it covers the pointer.
        let height = cx.update(|window, _| window.viewport_size().height);
        let place = point(px(200.), height - px(60.));
        cx.simulate_mouse_move(place, None, Modifiers::default());
        cx.update(|window, cx| open_menu_at(place - point(px(20.), px(0.)), |_, _| entries(), window, cx));
        frames(cx);
        let selected = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| Overlay::of(window, cx).and_then(|overlay| overlay.read(cx).popups[0].selected))
        };
        assert_eq!(selected(cx), None);
        cx.simulate_mouse_move(place + point(px(1.), px(0.)), None, Modifiers::default());
        assert!(selected(cx).is_some());
    }
}
