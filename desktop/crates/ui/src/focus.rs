//! Keyboard focus of controls: a tab stop per control and a ring that follows its shape.

use std::sync::Arc;

use gpui_kit::{
    App, BorderStyle, Bounds, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement, Pixels, Styled, Window,
    canvas, px, quad, transparent_black,
};

use crate::theme::Tokens;

/// The key context of every control that handles Enter and Space itself. A dialog confirms on
/// Enter only when no such control has the focus.
pub const CONTROL: &str = "QaqrControl";

/// The identity of a part of a control.
pub fn part(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// The tab stop of the control `id`, the same in every frame.
pub fn focus_handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(part(id, "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
}

/// Makes an element a tab stop that a dialog leaves Enter to.
pub trait Focusable: InteractiveElement + Sized {
    fn control(self, focus: &FocusHandle) -> Self {
        self.key_context(CONTROL).track_focus(focus)
    }
}

impl<E: InteractiveElement> Focusable for E {}

pub(crate) fn paint_ring(bounds: Bounds<Pixels>, corner: Pixels, width: Pixels, color: Hsla, window: &mut Window) {
    let outer = bounds.dilate(width);
    let limit = outer.size.width.min(outer.size.height) / 2.;
    window.paint_quad(quad(
        outer,
        (corner + width).min(limit),
        transparent_black(),
        width,
        color,
        BorderStyle::default(),
    ));
}

/// Shows the keyboard focus around the parent, which must be `relative` or `absolute` and have the
/// corner radius `corner`. An ancestor that clips its content cuts the ring off.
pub fn focus_ring(focus: &FocusHandle, corner: Pixels, tokens: &Tokens) -> impl IntoElement + use<> {
    let focus = focus.clone();
    let color = tokens.accent;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if focus.is_focused(window) && window.last_input_was_keyboard() {
                paint_ring(bounds.dilate(px(1.5)), corner + px(1.5), px(2.), color, window);
            }
        },
    )
    .absolute()
    .inset_0()
}
