//! Islands side by side. The gaps between them are dragged to share out the width.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Div, ElementId, Entity, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    Styled, Window, canvas, div, prelude::FluentBuilder, px,
};
use qaqr_core::prefs;

use crate::{
    motion::{self, animate},
    surface::Surface,
    theme::{ThemeExt, Tokens},
};

const GAP: Pixels = px(8.);
/// The keyboard moves a gap by this much.
const STEP: Pixels = px(16.);

struct Side {
    content: Option<AnyElement>,
    default: Pixels,
    min: Pixels,
    max: Pixels,
    open: bool,
}

impl Side {
    fn new(default: f32, min: f32, max: f32) -> Self {
        Self { content: None, default: px(default), min: px(min), max: px(max), open: true }
    }
}

/// A list, the content and the details of a page. Each part becomes an island and is given the
/// whole of it; only the content is needed.
///
/// ```ignore
/// Panes::new("library", "qaqr.panes.library")
///     .list(self.characters(cx))
///     .content(self.mods(cx))
///     .details(self.details(cx))
/// ```
#[derive(IntoElement)]
pub struct Panes {
    id: ElementId,
    key: &'static str,
    list: Side,
    details: Side,
    content: Option<AnyElement>,
    content_min: Pixels,
}

impl Panes {
    /// The widths are remembered as the preference `key`.
    pub fn new(id: impl Into<ElementId>, key: &'static str) -> Self {
        Self {
            id: id.into(),
            key,
            list: Side::new(236., 180., 420.),
            details: Side::new(332., 260., 560.),
            content: None,
            content_min: px(320.),
        }
    }

    pub fn list(mut self, list: impl IntoElement) -> Self {
        self.list.content = Some(list.into_any_element());
        self
    }
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }
    pub fn details(mut self, details: impl IntoElement) -> Self {
        self.details.content = Some(details.into_any_element());
        self
    }
    pub fn list_width(mut self, default: Pixels, min: Pixels, max: Pixels) -> Self {
        (self.list.default, self.list.min, self.list.max) = (default, min, max);
        self
    }
    pub fn details_width(mut self, default: Pixels, min: Pixels, max: Pixels) -> Self {
        (self.details.default, self.details.min, self.details.max) = (default, min, max);
        self
    }
    /// The content is not made narrower than this by dragging.
    pub fn content_min(mut self, width: Pixels) -> Self {
        self.content_min = width;
        self
    }
    /// Slides the list away.
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.list.open = !collapsed;
        self
    }
    /// Slides the details away while nothing is selected. Keep giving them, or they vanish at once.
    pub fn details_open(mut self, open: bool) -> Self {
        self.details.open = open;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    List,
    Details,
}

struct Grab {
    which: Which,
    pointer: Pixels,
    width: Pixels,
}

struct Widths {
    key: &'static str,
    list: Option<Pixels>,
    details: Option<Pixels>,
    bounds: Bounds<Pixels>,
    grab: Option<Grab>,
}

impl Widths {
    fn load(key: &'static str) -> Self {
        let stored: Option<[Option<f32>; 2]> = prefs::json(key);
        let [list, details] = stored.unwrap_or_default().map(|width| width.map(px));
        Self { key, list, details, bounds: Bounds::default(), grab: None }
    }

    fn store(&self) {
        prefs::set_json(self.key, &[self.list, self.details].map(|width| width.map(f32::from)));
    }

    fn set(&mut self, which: Which, width: Option<Pixels>) {
        match which {
            Which::List => self.list = width,
            Which::Details => self.details = width,
        }
    }
}

/// How far one side may be dragged.
#[derive(Clone, Copy)]
struct Limits {
    min: Pixels,
    max: Pixels,
    /// What the other side and the content need.
    others: Pixels,
}

impl Limits {
    fn clamp(&self, width: Pixels, room: Pixels) -> Pixels {
        width.min(self.max).min(room - self.others).max(self.min)
    }
}

impl RenderOnce for Panes {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let key = self.key;
        let named = |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let state = window.use_keyed_state(named("widths"), cx, |_, _| Widths::load(key));
        let (list_width, details_width, grabbed) = {
            let widths = state.read(cx);
            (
                widths.list.unwrap_or(self.list.default).clamp(self.list.min, self.list.max),
                widths.details.unwrap_or(self.details.default).clamp(self.details.min, self.details.max),
                widths.grab.as_ref().map(|grab| grab.which),
            )
        };
        let shown = |side: &Side, name, window: &mut Window, cx: &mut App| {
            let open = side.open && side.content.is_some();
            animate(named(name), if open { 1. } else { 0. }, motion::SLOW, window, cx)
        };
        let list_shown = shown(&self.list, "list", window, cx);
        let details_shown = shown(&self.details, "details", window, cx);
        let list_limits = Limits {
            min: self.list.min,
            max: self.list.max,
            others: self.content_min + GAP + (details_width + GAP) * details_shown,
        };
        let details_limits = Limits {
            min: self.details.min,
            max: self.details.max,
            others: self.content_min + GAP + (list_width + GAP) * list_shown,
        };

        div()
            .id(self.id.clone())
            .relative()
            .size_full()
            .flex()
            .child(watch(&state, list_limits, details_limits))
            .when_some(self.list.content.filter(|_| list_shown > 0.), |row, content| {
                row.child(side(content, list_width, self.list.min, list_shown, false, &tokens)).child(gap(
                    named("list-gap"),
                    Which::List,
                    &state,
                    list_width,
                    list_limits,
                    grabbed == Some(Which::List),
                    list_shown,
                    &tokens,
                ))
            })
            .child(
                div()
                    .flex_1()
                    .flex_basis(self.content_min)
                    .min_w(px(200.))
                    .h_full()
                    .relative()
                    .overflow_hidden()
                    .island(&tokens)
                    .children(self.content),
            )
            .when_some(self.details.content.filter(|_| details_shown > 0.), |row, content| {
                row.child(gap(
                    named("details-gap"),
                    Which::Details,
                    &state,
                    details_width,
                    details_limits,
                    grabbed == Some(Which::Details),
                    details_shown,
                    &tokens,
                ))
                .child(side(content, details_width, self.details.min, details_shown, true, &tokens))
            })
            .when(grabbed.is_some(), |row| {
                // Keeps the pointer's shape and everything beneath it still while a gap is dragged.
                row.child(div().absolute().inset_0().occlude().cursor(CursorStyle::ResizeLeftRight))
            })
    }
}

/// An island at the side. It is moved out of the row as a whole, its content never squeezed.
fn side(content: AnyElement, width: Pixels, min: Pixels, shown: f32, right: bool, tokens: &Tokens) -> Div {
    let still = shown >= 1.;
    div()
        .h_full()
        .relative()
        .flex_grow_0()
        .flex_shrink(if still { 1. } else { 0. })
        .flex_basis(width * shown)
        .min_w(if still { min } else { px(0.) })
        .when(!still, |clip| clip.overflow_hidden().opacity(shown))
        .child(
            div()
                .h_full()
                .relative()
                .overflow_hidden()
                .island(tokens)
                .map(|island| if still { island.w_full() } else { island.absolute().top_0().w(width) })
                .when(!still && !right, |island| island.right_0())
                .when(!still && right, |island| island.left_0())
                .child(content),
        )
}

#[allow(clippy::too_many_arguments)]
fn gap(
    id: ElementId,
    which: Which,
    state: &Entity<Widths>,
    width: Pixels,
    limits: Limits,
    grabbed: bool,
    shown: f32,
    tokens: &Tokens,
) -> impl IntoElement {
    let (state, by_key) = (state.clone(), state.clone());
    let line = if grabbed { tokens.accent } else { tokens.fg3.opacity(0.) };
    let hover_line = if grabbed { tokens.accent } else { tokens.fg3.opacity(0.7) };
    let focus_line = tokens.accent;
    div()
        .id(id)
        .group("gap")
        .w(GAP * shown)
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .tab_index(0)
        .focus_visible(move |style| style.bg(focus_line.opacity(0.4)).rounded(px(4.)))
        .child(
            div()
                .w(px(3.))
                .h(px(44.))
                .rounded_full()
                .bg(line)
                .group_hover("gap", move |style| style.bg(hover_line)),
        )
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            state.update(cx, |widths, cx| {
                if event.click_count > 1 {
                    widths.set(which, None);
                    widths.grab = None;
                    widths.store();
                } else {
                    widths.grab = Some(Grab { which, pointer: event.position.x, width });
                }
                cx.notify();
            });
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let outward = match event.keystroke.key.as_str() {
                "left" => -STEP,
                "right" => STEP,
                _ => return,
            };
            cx.stop_propagation();
            let change = if which == Which::List { outward } else { -outward };
            by_key.update(cx, |widths, cx| {
                widths.set(which, Some(limits.clamp(width + change, widths.bounds.size.width)));
                widths.store();
                cx.notify();
            });
        })
}

/// Follows the pointer wherever it goes while a gap is held.
fn watch(state: &Entity<Widths>, list: Limits, details: Limits) -> impl IntoElement {
    let (measured, state) = (state.clone(), state.clone());
    canvas(
        move |bounds, _, cx| {
            measured.update(cx, |widths, _| widths.bounds = bounds);
        },
        move |_, (), window, cx| {
            if state.read(cx).grab.is_none() {
                return;
            }
            let moving = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                moving.update(cx, |widths, cx| {
                    let Some(Grab { which, pointer, width }) = widths.grab else { return };
                    let moved = event.position.x - pointer;
                    let (wanted, limits) = match which {
                        Which::List => (width + moved, list),
                        Which::Details => (width - moved, details),
                    };
                    let room = widths.bounds.size.width;
                    widths.set(which, Some(limits.clamp(wanted, room)));
                    cx.notify();
                });
                cx.stop_propagation();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    state.update(cx, |widths, cx| {
                        if widths.grab.take().is_some() {
                            widths.store();
                            cx.notify();
                        }
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
