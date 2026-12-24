//! One line of choices that may be longer than the place it has: the outfits of a preview, the
//! animations of a model. It scrolls, and a button shows all of them at once.

use std::rc::Rc;

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt, black, div,
    prelude::FluentBuilder, px,
    white,
};
use qaqr_core::t;

use crate::{
    button::IconButton,
    check::{Chip, chips},
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::Lucide,
    label::tooltip,
    menu::close_popup,
    surface::Surface,
    theme::{ThemeExt, radius, text},
};

type Handler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

#[derive(Clone)]
struct Choice {
    label: SharedString,
    hint: Option<SharedString>,
    marked: bool,
}

/// ```ignore
/// ChoiceStrip::new("animations", self.animation)
///     .choices(names)
///     .on_change(cx.listener(|this, index: &usize, _, cx| this.play(*index, cx)))
/// ```
#[derive(IntoElement)]
pub struct ChoiceStrip {
    id: ElementId,
    selected: usize,
    choices: Vec<Choice>,
    label: Option<SharedString>,
    floating: bool,
    on_change: Option<Handler>,
}

/// What the strip remembers between frames.
#[derive(Default)]
struct Track {
    handle: ScrollHandle,
    shown: Option<(usize, usize)>,
    overflows: bool,
}

impl ChoiceStrip {
    pub fn new(id: impl Into<ElementId>, selected: usize) -> Self {
        Self { id: id.into(), selected, choices: Vec::new(), label: None, floating: false, on_change: None }
    }
    pub fn choice(mut self, label: impl Into<SharedString>) -> Self {
        self.choices.push(Choice { label: label.into(), hint: None, marked: false });
        self
    }
    pub fn choices(self, labels: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        labels.into_iter().fold(self, Self::choice)
    }
    /// Explains the last added choice.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        if let Some(choice) = self.choices.last_mut() {
            choice.hint = Some(hint.into());
        }
        self
    }
    /// Puts a dot in the accent before the last added choice when `marked`.
    pub fn marked(mut self, marked: bool) -> Self {
        if let Some(choice) = self.choices.last_mut() {
            choice.marked = marked;
        }
        self
    }
    /// What is chosen here, for screen readers.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// For a strip that lies on a picture: it brings its own ground.
    pub fn floating(mut self) -> Self {
        self.floating = true;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

pub const HEIGHT: Pixels = px(30.);

impl RenderOnce for ChoiceStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let thumb = if tokens.dark { tokens.surface3 } else { white() };
        let focus = focus_handle(&self.id, window, cx);
        let track = window.use_keyed_state(part(&self.id, "track"), cx, |_, _| Track::default());
        // Without a notification, which would draw the page again and again.
        let (handle, overflows) = track.update(cx, |track, _| {
            let shown = Some((self.selected, self.choices.len()));
            if track.shown != shown {
                track.shown = shown;
                track.handle.scroll_to_item(self.selected);
            }
            (track.handle.clone(), track.overflows)
        });
        let measured = handle.clone();
        // What is hidden is only known once the line was laid out.
        window.on_next_frame(move |_, cx| {
            let wider = measured.max_offset().x > px(1.);
            if track.read(cx).overflows != wider {
                track.update(cx, |track, cx| {
                    track.overflows = wider;
                    cx.notify();
                });
            }
        });
        let all: Rc<[Choice]> = self.choices.clone().into();
        let (selected, on_change) = (self.selected, self.on_change.clone());
        let last = all.len().saturating_sub(1);
        let on_key = self.on_change.clone().map(|handler| {
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let next = match event.keystroke.key.as_str() {
                    "left" if selected > 0 => selected - 1,
                    "right" if selected < last => selected + 1,
                    "home" => 0,
                    "end" => last,
                    _ => return,
                };
                cx.stop_propagation();
                if next != selected {
                    handler(&next, window, cx);
                }
            }
        });
        let row = div()
            .id(part(&self.id, "row"))
            .h_full()
            .min_w_0()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(2.))
            .overflow_x_scroll()
            .track_scroll(&handle)
            .children(self.choices.into_iter().enumerate().map(|(index, choice)| {
                let chosen = index == self.selected;
                let handler = self.on_change.clone().filter(|_| !chosen);
                div()
                    .id(index)
                    .test_support()
                    .role(Role::Tab)
                    .aria_label(choice.label.clone())
                    .aria_selected(chosen)
                    .h(HEIGHT - px(6.))
                    .px(px(10.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .rounded(radius::CONTROL - px(2.))
                    .text_size(text::SMALL)
                    .text_color(if chosen { tokens.fg } else { tokens.fg2 })
                    .whitespace_nowrap()
                    .when(chosen, |item| {
                        item.bg(thumb).shadow(vec![
                            gpui_kit::BoxShadow::new(px(0.), px(1.), black().opacity(0.16)).blur_radius(px(3.)),
                        ])
                    })
                    .when(!chosen, |item| {
                        item.cursor_pointer().hover(|style| style.text_color(tokens.fg).bg(tokens.hover))
                    })
                    .when(choice.marked, |item| {
                        item.child(div().size(px(6.)).flex_none().rounded_full().bg(tokens.accent))
                    })
                    .child(choice.label)
                    .when_some(choice.hint, |item, hint| item.tooltip(tooltip(hint)))
                    .when_some(handler, |item, handler| {
                        item.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            handler(&index, window, cx)
                        })
                    })
            }));
        div()
            .id(self.id.clone())
            .role(Role::TabList)
            .when_some(self.label, |strip, label| strip.aria_label(label))
            .control(&focus)
            .when_some(on_key, |strip, handler| strip.on_key_down(handler))
            .relative()
            .h(HEIGHT)
            .max_w_full()
            .min_w_0()
            .p(px(3.))
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded(radius::CONTROL + px(1.))
            .map(|strip| {
                if self.floating {
                    strip.glass(&tokens, radius::CONTROL + px(1.)).occlude()
                } else {
                    strip.bg(tokens.control)
                }
            })
            .child(row)
            .child(focus_ring(&focus, radius::CONTROL + px(1.), &tokens))
            .when(overflows, |strip| {
                strip.child(
                    IconButton::new(part(&self.id, "all"), Lucide::ChevronDown, t!("overlay.library.expand"))
                        .size(HEIGHT - px(6.))
                        .align_end()
                        .popover(move |_, _| {
                            let (all, on_change) = (all.clone(), on_change.clone());
                            div().p(px(10.)).max_w(px(420.)).child(chips().children(all.iter().enumerate().map(
                                |(index, choice)| {
                                    let on_change = on_change.clone();
                                    Chip::new(("choice", index), choice.label.clone())
                                        .selected(index == selected)
                                        .on_click(move |_, window, cx| {
                                            close_popup(window, cx);
                                            if let Some(handler) = &on_change {
                                                handler(&index, window, cx);
                                            }
                                        })
                                },
                            )))
                        }),
                )
            })
    }
}
