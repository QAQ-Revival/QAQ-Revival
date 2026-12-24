//! Two pictures of one thing, divided by a line.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ContentMask, CursorStyle, DispatchPhase, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, MouseUpEvent, ParentElement, SharedString, Styled, bounds, canvas, div, point,
    prelude::FluentBuilder, px, size, white,
};

use super::state::{ViewTransform, ViewerState};
use crate::{
    icon::{Lucide, icon},
    label::Badge,
    picture::Picture,
    theme::Tokens,
};

/// What [`Viewer::compare`](super::Viewer::compare) shows: the first picture on the left of the
/// line, the second on its right.
#[derive(Clone)]
pub struct Comparison {
    before: Picture,
    after: Picture,
    labels: Option<(SharedString, SharedString)>,
}

impl Comparison {
    pub fn new(before: Picture, after: Picture) -> Self {
        Self { before: before.contain(), after: after.contain().bare(), labels: None }
    }

    /// What the two sides are called.
    pub fn labels(mut self, before: impl Into<SharedString>, after: impl Into<SharedString>) -> Self {
        self.labels = Some((before.into(), after.into()));
        self
    }

    pub(super) fn size(&self, cx: &App) -> Option<(f32, f32)> {
        self.after.size(cx).or_else(|| self.before.size(cx))
    }

    pub(super) fn draw(self, state: &ViewerState, view: ViewTransform, tokens: &Tokens) -> AnyElement {
        let split = state.0.borrow().split;
        let splitting = state.0.borrow().splitting;
        let (before, after) = (Rc::new(self.before), Rc::new(self.after));
        let pictures = canvas(
            |_, _, _| (),
            move |area, (), window, cx| {
                let drawn = view.apply(area);
                let line = area.size.width * split;
                let sides = [
                    (before, bounds(area.origin, size(line, area.size.height))),
                    (after, bounds(area.origin + point(line, px(0.)), size(area.size.width - line, area.size.height))),
                ];
                for (picture, side) in sides {
                    window.with_content_mask(Some(ContentMask { bounds: side }), |window| {
                        picture.paint(drawn, window, cx);
                    });
                }
            },
        );
        let label = |text: SharedString, left: bool| {
            div()
                .absolute()
                .top(px(10.))
                .map(|label| if left { label.left(px(10.)) } else { label.right(px(10.)) })
                .child(Badge::new(text).on_image())
        };
        let grab = state.clone();
        div()
            .absolute()
            .inset_0()
            .child(pictures.absolute().inset_0())
            .when_some(self.labels, |sides, (before, after)| {
                sides.child(label(before, true)).child(label(after, false))
            })
            .child(
                div().absolute().top_0().bottom_0().left(gpui_kit::relative(split)).w(px(0.)).child(
                    div()
                        .absolute()
                        .left(px(-1.))
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(white().opacity(0.9)),
                ),
            )
            .child(
                div()
                    .id("divider")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(gpui_kit::relative(split))
                    .ml(px(-18.))
                    .w(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .block_mouse_except_scroll()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .child(
                        div()
                            .size(px(34.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(if splitting { tokens.accent } else { white() })
                            .shadow(tokens.shadow_card())
                            .child(icon(
                                Lucide::ChevronsLeftRight,
                                px(18.),
                                if splitting { tokens.accent_fg } else { gpui_kit::black().opacity(0.8) },
                            )),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        grab.0.borrow_mut().splitting = true;
                        cx.stop_propagation();
                        window.refresh();
                    }),
            )
            .when(splitting, |sides| sides.child(follow(state.clone()).absolute().inset_0()))
            .into_any_element()
    }
}

fn follow(state: ViewerState) -> gpui_kit::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |area, (), window, _| {
            let view = window.current_view();
            let moving = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let part = (event.position.x - area.left()) / area.size.width.max(px(1.));
                    moving.0.borrow_mut().split = part.clamp(0.02, 0.98);
                    cx.stop_propagation();
                    cx.notify(view);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    state.0.borrow_mut().splitting = false;
                    cx.notify(view);
                }
            });
        },
    )
}
