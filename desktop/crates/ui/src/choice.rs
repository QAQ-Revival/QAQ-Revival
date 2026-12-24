//! Choosing between a few things at once visible.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, base::TestSupportExt, black, div, prelude::FluentBuilder, px,
    white,
};

use crate::{
    focus::{Focusable, focus_handle, focus_ring},
    icon::{Lucide, icon},
    label::tooltip,
    motion::{self, animate},
    theme::{ThemeExt, height, mix, radius, text},
};

type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

struct Segment<T> {
    value: T,
    label: Option<SharedString>,
    icon: Option<Lucide>,
    count: Option<SharedString>,
    hint: Option<SharedString>,
    disabled: bool,
}

/// One row of a few choices, one of them chosen.
#[derive(IntoElement)]
pub struct Segmented<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: T,
    segments: Vec<Segment<T>>,
    height: Pixels,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> Segmented<T> {
    pub fn new(id: impl Into<ElementId>, selected: T) -> Self {
        Self { id: id.into(), selected, segments: Vec::new(), height: height::CONTROL, on_change: None }
    }
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.segments.push(Segment {
            value,
            label: Some(label.into()),
            icon: None,
            count: None,
            hint: None,
            disabled: false,
        });
        self
    }
    /// A choice shown as an icon, named by its tooltip.
    pub fn icon(mut self, value: T, icon: Lucide, hint: impl Into<SharedString>) -> Self {
        self.segments.push(Segment {
            value,
            label: None,
            icon: Some(icon),
            count: None,
            hint: Some(hint.into()),
            disabled: false,
        });
        self
    }
    /// A number after the last added choice.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        if let Some(segment) = self.segments.last_mut() {
            segment.count = Some(count.into());
        }
        self
    }
    /// Explains the last added choice.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        if let Some(segment) = self.segments.last_mut() {
            segment.hint = Some(hint.into());
        }
        self
    }
    /// Turns the last added choice off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Some(segment) = self.segments.last_mut() {
            segment.disabled = disabled;
        }
        self
    }
    pub fn small(mut self) -> Self {
        self.height = height::SMALL;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Segmented<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let values: Vec<T> =
            self.segments.iter().filter(|segment| !segment.disabled).map(|segment| segment.value.clone()).collect();
        let (by_key, present) = (self.on_change.clone(), self.selected.clone());
        let inner = self.height - px(6.);
        let small = self.height <= height::SMALL;
        let thumb = if tokens.dark { tokens.surface3 } else { white() };
        div()
            .id(self.id.clone())
            .role(Role::TabList)
            .relative()
            // Not a `control`: it has no use for Enter, which a dialog around it takes.
            .track_focus(&focus)
            .on_key_down(move |event, window, cx| {
                let step = match event.keystroke.key.as_str() {
                    "left" => values.len().saturating_sub(1),
                    "right" => 1,
                    _ => return,
                };
                let index = values.iter().position(|value| *value == present).unwrap_or(0);
                if let (Some(handler), Some(value)) = (&by_key, values.get((index + step) % values.len().max(1))) {
                    cx.stop_propagation();
                    handler(value, window, cx);
                }
            })
            .h(self.height)
            .p(px(3.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .rounded(radius::CONTROL + px(1.))
            .bg(tokens.control)
            .children(self.segments.into_iter().enumerate().map(|(index, segment)| {
                let selected = segment.value == self.selected;
                let color = if selected { tokens.fg } else { tokens.fg2 };
                let handler = self.on_change.clone().filter(|_| !selected && !segment.disabled);
                div()
                    .id(index)
                    .test_support()
                    .role(Role::Tab)
                    .aria_selected(selected)
                    .when_some(segment.label.clone().or(segment.hint.clone()), |item, label| item.aria_label(label))
                    .h(inner)
                    .min_w(inner)
                    .px(if segment.label.is_some() { px(if small { 9. } else { 12. }) } else { px(6.) })
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .rounded(radius::CONTROL - px(2.))
                    .text_size(if small { text::SMALL } else { text::BODY })
                    .text_color(color)
                    .whitespace_nowrap()
                    .when(selected, |item| {
                        item.bg(thumb).shadow(vec![
                            gpui_kit::BoxShadow::new(px(0.), px(1.), black().opacity(0.16)).blur_radius(px(3.)),
                        ])
                    })
                    .when(segment.disabled, |item| item.opacity(0.45))
                    .when(!selected && !segment.disabled, |item| {
                        item.cursor_pointer().hover(|style| style.text_color(tokens.fg).bg(tokens.hover))
                    })
                    .when_some(segment.icon, |item, name| item.child(icon(name, px(16.), color)))
                    .when_some(segment.label, |item, label| item.child(label))
                    .when_some(segment.count, |item, count| {
                        item.child(div().text_size(text::TINY).text_color(tokens.fg3).child(count))
                    })
                    .when_some(segment.hint, |item, hint| item.tooltip(tooltip(hint)))
                    .when_some(handler, |item, handler| {
                        let value = segment.value.clone();
                        item.on_click(move |_, window, cx| handler(&value, window, cx))
                    })
            }))
            .child(focus_ring(&focus, radius::CONTROL + px(1.), &tokens))
    }
}

/// On or off, applied at once.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    small: bool,
    on_change: Option<Handler<bool>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self { id: id.into(), checked, disabled: false, small: false, on_change: None }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let (width, height) = if self.small { (px(32.), px(18.)) } else { (px(38.), px(22.)) };
        let knob = height - px(6.);
        let on = animate(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "motion".into()),
            if self.checked { 1. } else { 0. },
            motion::NORMAL,
            window,
            cx,
        );
        let off_fill = tokens.fg3.opacity(if tokens.dark { 0.36 } else { 0.42 });
        let fill = if on >= 1. {
            tokens.accent
        } else if on <= 0. {
            off_fill
        } else {
            let mut color = mix(off_fill, tokens.accent, on);
            color.a = off_fill.a + (1. - off_fill.a) * on;
            color
        };
        let checked = self.checked;
        let focus = focus_handle(&self.id, window, cx);
        div()
            .id(self.id)
            .test_support()
            .role(Role::Switch)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .w(width)
            .h(height)
            .flex_none()
            .relative()
            .rounded_full()
            .bg(fill)
            .when(self.disabled, |track| track.opacity(0.42))
            .when(!self.disabled, |track| {
                track.control(&focus).cursor_pointer().when_some(self.on_change, |track, handler| {
                    track.on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        handler(&!checked, window, cx)
                    })
                })
            })
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.) + (width - height) * on)
                    .size(knob)
                    .rounded_full()
                    .bg(white())
                    .shadow(vec![gpui_kit::BoxShadow::new(px(0.), px(1.), black().opacity(0.28)).blur_radius(px(3.))]),
            )
            .child(focus_ring(&focus, px(99.), &tokens))
    }
}
