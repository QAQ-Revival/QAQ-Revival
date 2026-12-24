//! A row of small pictures, scrolled with the wheel.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt, div, prelude::FluentBuilder, px, white,
};

use crate::{
    collection::ItemDrag,
    icon::{Lucide, icon},
    label::tooltip,
    picture::Picture,
    theme::{ThemeExt, text},
};

type On<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type OnDrag = Rc<dyn Fn(&ItemDrag, usize, &mut Window, &mut App)>;

struct Thumb {
    picture: Option<Picture>,
    label: Option<SharedString>,
    count: Option<SharedString>,
}

/// Small pictures beside each other, one of them chosen: the pages of a viewer, or tabs that
/// show what they lead to.
///
/// ```ignore
/// ThumbStrip::new("outfits", self.outfit)
///     .picture(Some(cover)).label("泳装").count("2/5")
///     .on_change(cx.listener(|this, index: &usize, _, cx| this.open(*index, cx)))
/// ```
#[derive(IntoElement)]
pub struct ThumbStrip {
    id: ElementId,
    selected: usize,
    thumbs: Vec<Thumb>,
    size: Pixels,
    on_image: bool,
    on_change: Option<On<usize>>,
    on_drop: Option<OnDrag>,
}

impl ThumbStrip {
    pub fn new(id: impl Into<ElementId>, selected: usize) -> Self {
        Self {
            id: id.into(),
            selected,
            thumbs: Vec::new(),
            size: px(52.),
            on_image: false,
            on_change: None,
            on_drop: None,
        }
    }
    /// Adds a picture, or an empty place for one that is missing.
    pub fn picture(mut self, picture: Option<Picture>) -> Self {
        self.thumbs.push(Thumb { picture, label: None, count: None });
        self
    }
    /// Writes a name beside the last added picture, which makes it a tab.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        if let Some(thumb) = self.thumbs.last_mut() {
            thumb.label = Some(label.into());
        }
        self
    }
    /// A number after the name of the last added one.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        if let Some(thumb) = self.thumbs.last_mut() {
            thumb.count = Some(count.into());
        }
        self
    }
    /// The height of a picture.
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    /// For a strip over a dark picture.
    pub fn on_image(mut self) -> Self {
        self.on_image = true;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Items of a list can be dropped on a tab.
    pub fn on_drop(mut self, handler: impl Fn(&ItemDrag, usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ThumbStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let key = ElementId::NamedChild(Arc::new(self.id.clone()), "scroll".into());
        let state = window.use_keyed_state(key, cx, |_, _| (ScrollHandle::new(), usize::MAX));
        let handle = state.read(cx).0.clone();
        if state.read(cx).1 != self.selected {
            handle.scroll_to_item(self.selected);
            state.update(cx, |state, _| state.1 = self.selected);
        }
        let (fg, quiet, hover, field) = if self.on_image {
            (white(), white().opacity(0.72), white().opacity(0.1), white().opacity(0.12))
        } else {
            (tokens.fg, tokens.fg2, tokens.hover, tokens.control)
        };
        let corner = px((f32::from(self.size) * 0.2).clamp(6., 10.));
        // Room for the ring, inside of what scrolls.
        let edge = px(3.);
        div()
            .id(self.id)
            .w_full()
            .flex()
            .gap(px(6.))
            .overflow_x_scroll()
            .track_scroll(&handle)
            .children(self.thumbs.into_iter().enumerate().map(|(index, thumb)| {
                let chosen = index == self.selected;
                let named = thumb.label.is_some();
                let accept = tokens.accent;
                let on_change = self.on_change.clone().filter(|_| !chosen);
                div()
                    .id(index)
                    .test_support()
                    .role(Role::Tab)
                    .aria_selected(chosen)
                    .when_some(thumb.label.clone(), |tab, label| tab.aria_label(label))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(9.))
                    .p(edge)
                    .when(named, |tab| tab.pr(px(12.)))
                    .rounded(corner + edge)
                    .border_2()
                    .border_color(if chosen { tokens.accent } else { gpui_kit::transparent_black() })
                    .when(named && chosen, |tab| tab.bg(tokens.accent_soft))
                    .when(!chosen, |tab| tab.cursor_pointer().hover(move |style| style.bg(hover)))
                    .child(
                        div()
                            .size(self.size)
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(corner)
                            .bg(field)
                            .when(!chosen && !named, |picture| picture.opacity(0.7))
                            .map(|place| match thumb.picture {
                                Some(picture) => place.child(picture.rounded(corner)),
                                None => place.child(icon(Lucide::Image, px(18.), quiet)),
                            }),
                    )
                    .when_some(thumb.label, |tab, label| {
                        tab.child(
                            div()
                                .max_w(px(160.))
                                .child(
                                    div()
                                        .id("label")
                                        .truncate()
                                        .font_weight(if chosen { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                        .text_color(if chosen { fg } else { quiet })
                                        .tooltip(tooltip(label.clone()))
                                        .child(label),
                                )
                                .when_some(thumb.count, |label, count| {
                                    label.child(
                                        div().text_size(text::TINY).text_color(quiet.opacity(0.8)).child(count),
                                    )
                                }),
                        )
                    })
                    .when_some(on_change, |tab, handler| {
                        tab.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            handler(&index, window, cx)
                        })
                    })
                    .when_some(self.on_drop.clone(), |tab, handler| {
                        tab.drag_over::<ItemDrag>(move |style, _, _, _| style.border_color(accept))
                            .on_drop(move |drag: &ItemDrag, window, cx| handler(drag, index, window, cx))
                    })
            }))
    }
}
