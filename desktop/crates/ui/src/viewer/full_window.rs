//! Views over the whole window: they fade in, take the keyboard and give it back.

use std::time::Instant;

use gpui_kit::{
    AnyView, App, Context, Entity, FocusHandle, Global, InteractiveElement, IntoElement, KeyDownEvent,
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
