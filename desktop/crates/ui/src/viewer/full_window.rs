//! Views over the whole window: they fade in, take the keyboard and give it back.

use std::time::Instant;

use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, Global, InteractiveElement, IntoElement, KeyDownEvent,
    MouseMoveEvent, PlatformInput,
    ParentElement, Render, Styled, WeakEntity, Window, WindowId, base, black, deferred, div,
    prelude::FluentBuilder, px, white,
};

use crate::{
    motion::{NORMAL, ease_out},
    theme::ThemeExt,
};

/// Below menus, dialogs and messages, so that they can be used in such a view.
const PRIORITY: usize = 40;

type OnClose = Box<dyn FnOnce(&mut Window, &mut App)>;

/// Shows one view over everything in the window, on a dark blurred ground. The view draws
/// everything itself. Escape closes it unless the view stops that key.
pub struct FullWindow;

impl FullWindow {
    /// `focus` gets the keyboard. `on_close` runs once, however it is closed.
    pub fn open(
        view: impl Into<AnyView>,
        focus: Option<FocusHandle>,
        on_close: impl FnOnce(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(layer) = layer(window, cx) else { return };
        let open = Open {
            view: view.into(),
            previous: window.focused(cx),
            on_close: Box::new(on_close),
            since: Instant::now(),
            own_focus: cx.focus_handle(),
        };
        focus.as_ref().unwrap_or(&open.own_focus).focus(window, cx);
        let before = layer.update(cx, |layer, cx| {
            cx.notify();
            layer.open.replace(open)
        });
        if let Some(before) = before {
            (before.on_close)(window, cx);
        }
        tell_pointer(window);
    }

    pub fn close(window: &mut Window, cx: &mut App) {
        let Some(layer) = layer(window, cx) else { return };
        let open = layer.update(cx, |layer, cx| {
            cx.notify();
            layer.open.take()
        });
        if let Some(open) = open {
            if let Some(previous) = open.previous {
                previous.focus(window, cx);
            }
            (open.on_close)(window, cx);
        }
    }

    pub fn is_open(window: &Window, cx: &App) -> bool {
        layer(window, cx).is_some_and(|layer| layer.read(cx).open.is_some())
    }
}

/// When the view that covers the window was opened. Dialogs that are older lie beneath it.
pub(crate) fn open_since(window: &Window, cx: &App) -> Option<Instant> {
    layer(window, cx)?.read(cx).open.as_ref().map(|open| open.since)
}

/// Lets elements notice that something was opened over them although the pointer rests: they are
/// no longer hovered, and a hint that was about to appear does not. Call it after opening.
pub(crate) fn tell_pointer(window: &mut Window) {
    // After a key nothing is hovered, and a move would take the ring of the keyboard focus away.
    if window.last_input_was_keyboard() {
        return;
    }
    // The first frame draws the new layer; only then is the rest covered.
    window.on_next_frame(|window, _| {
        window.on_next_frame(|window, cx| {
            let event = MouseMoveEvent {
                position: window.mouse_position(),
                pressed_button: None,
                modifiers: window.modifiers(),
            };
            window.dispatch_event(PlatformInput::MouseMove(event), cx);
        });
    });
}

#[derive(Default)]
struct Layers(Vec<(WindowId, WeakEntity<Layer>)>);

impl Global for Layers {}

fn layer(window: &Window, cx: &App) -> Option<Entity<Layer>> {
    let id = window.window_handle().window_id();
    cx.try_global::<Layers>()?.0.iter().find(|(other, _)| *other == id)?.1.upgrade()
}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(Layers::default());
    base::Root::register_plugin::<Layer>(cx, |window, cx| {
        let (id, this) = (window.window_handle().window_id(), cx.weak_entity());
        let layers = &mut cx.global_mut::<Layers>().0;
        layers.retain(|(other, layer)| *other != id && layer.upgrade().is_some());
        layers.push((id, this));
        Layer { open: None }
    });
}

struct Open {
    view: AnyView,
    previous: Option<FocusHandle>,
    on_close: OnClose,
    since: Instant,
    /// Keeps Escape working for a view that has nothing to focus.
    own_focus: FocusHandle,
}

struct Layer {
    open: Option<Open>,
}

impl base::RootPlugin for Layer {
    fn has_open_layers(&self, _: &App) -> bool {
        self.open.is_some()
    }
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else { return div().into_any_element() };
        let effects = cx.tokens().effects;
        let progress = (open.since.elapsed().as_secs_f32() / NORMAL.as_secs_f32()).min(1.);
        if progress < 1. {
            window.request_animation_frame();
        }
        deferred(
            div()
                .id("full-window")
                .absolute()
                .inset_0()
                .occlude()
                .track_focus(&open.own_focus)
                .opacity(ease_out(progress))
                .bg(black().opacity(if effects { 0.78 } else { 0.94 }))
                .when(effects, |ground| ground.backdrop_blur(px(36.)))
                .text_color(white())
                .on_key_down(|event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        // The layer may be drawing the view this key came from.
                        window.defer(cx, FullWindow::close);
                    }
                })
                .child(open.view.clone()),
        )
        .with_priority(PRIORITY)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui_kit::{AppContext, Modifiers, StatefulInteractiveElement, TestAppContext, point};

    use super::*;

    /// A button that opens a full window, and counts how often its hint was made.
    struct Page(Rc<Cell<usize>>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hints = self.0.clone();
            div().size_full().child(
                div()
                    .id("open")
                    .size(px(100.))
                    .tooltip(move |_, cx| {
                        hints.set(hints.get() + 1);
                        cx.new(|_| Nothing).into()
                    })
                    .on_click(|_, window, cx| {
                        let view = cx.new(|_| Nothing);
                        FullWindow::open(view, None, |_, _| {}, window, cx);
                    }),
            )
        }
    }

    struct Nothing;

    impl Render for Nothing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui_kit::test]
    fn the_hint_of_the_pressed_button_stays_away(cx: &mut TestAppContext) {
        crate::testing::init(cx);
        cx.update(init);
        for opens in [false, true] {
            let hints = Rc::new(Cell::new(0));
            let page = hints.clone();
            let (_, cx) = cx.add_window_view(move |window, cx| {
                let page = cx.new(|_| Page(page));
                base::Root::new(page, window, cx)
            });
            let place = point(px(50.), px(50.));
            cx.simulate_mouse_move(place, None, Modifiers::default());
            if opens {
                cx.simulate_click(place, Modifiers::default());
                assert!(cx.update(|window, cx| FullWindow::is_open(window, cx)));
            }
            for _ in 0..3 {
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
            }
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            // Without the full window the hint comes as usual.
            assert_eq!(hints.get(), usize::from(!opens));
        }
    }
}
