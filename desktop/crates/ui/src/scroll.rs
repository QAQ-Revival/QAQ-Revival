//! Scrolling content with a thin bar over it, and a page whose content passes beneath a blurred
//! top bar.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Axis, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, ParentElement, Pixels, RenderOnce, ScrollHandle, StatefulInteractiveElement, Style, Styled,
    Window, base::{ScrollbarHandle, ScrollbarMode}, div, point, prelude::FluentBuilder, px, relative, size,
};

use crate::{
    focus::part,
    surface::Surface,
    theme::{ThemeExt, Tokens},
};

/// Our scrollbar for anything that scrolls: a `ScrollHandle`, a `UniformListScrollHandle` or a
/// `ListState`. Put it into the element around the scrolling one, which must be `relative`. It lies
/// over the content and shows while something scrolls or the pointer is near.
///
/// ```ignore
/// div().relative().child(uniform_list(..).track_scroll(&handle)).child(scrollbar("bar", &handle, Axis::Vertical, cx))
/// ```
pub fn scrollbar<H: ScrollbarHandle + Clone, I: Into<ElementId>>(
    id: I,
    handle: &H,
    axis: Axis,
    cx: &App,
) -> impl IntoElement + use<H, I> {
    let tokens = cx.tokens();
    let (rest, near, held) =
        (tokens.fg3.opacity(0.38), tokens.fg3.opacity(0.62), tokens.fg3.opacity(0.85));
    let bar = gpui_kit::base::Scrollbar::new(handle)
        .id(id)
        .axis(axis)
        .mode(ScrollbarMode::Hover)
        .styles(move |styles| {
            let clear = gpui_kit::transparent_black();
            styles
                .track(|track| track.bg(clear).border_color(clear))
                .track_hover(|track| track.bg(clear).border_color(clear))
                .track_active(|track| track.bg(clear).border_color(clear))
                .thumb(|thumb| thumb.bg(rest).width(px(4.)).inset(px(3.)).radius(px(4.)).min_length(px(36.)))
                .thumb_hover(|thumb| thumb.bg(near).width(px(7.)).inset(px(3.)).radius(px(4.)).min_length(px(36.)))
                .thumb_active(|thumb| thumb.bg(held).width(px(7.)).inset(px(3.)).radius(px(4.)).min_length(px(36.)))
        });
    div().absolute().inset_0().child(bar)
}

/// Content that scrolls up and down below a thin bar. It takes the space it is given; the content
/// is as high as it is.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    handle: Option<ScrollHandle>,
    children: Vec<AnyElement>,
}

impl ScrollArea {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), handle: None, children: Vec::new() }
    }
    /// The view's own handle, to scroll from code or to remember the place.
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

fn handle_of(id: &ElementId, given: Option<ScrollHandle>, window: &mut Window, cx: &mut App) -> ScrollHandle {
    match given {
        Some(handle) => handle,
        None => window.use_keyed_state(part(id, "scroll"), cx, |_, _| ScrollHandle::new()).read(cx).clone(),
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = handle_of(&self.id, self.handle, window, cx);
        div()
            .relative()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id(self.id.clone())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .child(div().w_full().flex().flex_col().children(self.children)),
            )
            .child(scrollbar(part(&self.id, "bar"), &handle, Axis::Vertical, cx))
    }
}

type Body = Box<dyn FnOnce(Insets, &mut Window, &mut App) -> AnyElement>;

/// The room the bars of a [`ScrollPage`] take at the top and at the bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: Pixels,
    pub bottom: Pixels,
}

/// A page or an island: its content scrolls beneath a bar at the top and one at the bottom, which
/// blur what passes. The bars are measured in the same frame, so nothing is guessed and nothing
/// jumps.
///
/// ```ignore
/// ScrollPage::new("settings").bar(PageHead::new("设置")).child(groups)
/// ```
pub struct ScrollPage {
    id: ElementId,
    handle: Option<ScrollHandle>,
    bar: Option<AnyElement>,
    footer: Option<AnyElement>,
    padding: Pixels,
    corner: Pixels,
    children: Vec<AnyElement>,
    body: Option<Body>,
}

impl ScrollPage {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            handle: None,
            bar: None,
            footer: None,
            padding: px(16.),
            corner: px(0.),
            children: Vec::new(),
            body: None,
        }
    }
    /// What stays at the top. It gets the page's padding and blurs what passes beneath.
    pub fn bar(mut self, bar: impl IntoElement) -> Self {
        self.bar = Some(bar.into_any_element());
        self
    }
    /// What stays at the bottom, such as the buttons of a sheet.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
    /// The space around the bar and the content, 16 unless set.
    pub fn padding(mut self, padding: Pixels) -> Self {
        self.padding = padding;
        self
    }
    /// The radius of the island the page fills, so that the bars follow its corners.
    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
    /// Content that scrolls by itself, a virtual list or grid. It fills the page and keeps the
    /// given room free above its first and below its last row.
    pub fn body<E: IntoElement>(mut self, body: impl FnOnce(Insets, &mut Window, &mut App) -> E + 'static) -> Self {
        self.body = Some(Box::new(move |insets, window, cx| body(insets, window, cx).into_any_element()));
        self
    }
}

impl ParentElement for ScrollPage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

pub struct PageLayers {
    body: AnyElement,
    bars: Vec<AnyElement>,
}

impl ScrollPage {
    fn bar_element(content: AnyElement, top: bool, padding: Pixels, corner: Pixels, tokens: &Tokens) -> AnyElement {
        div()
            .id(if top { "bar" } else { "footer" })
            .occlude()
            .w_full()
            .px(padding)
            .py(px(12.))
            .bar(tokens)
            .border_color(tokens.line)
            .map(|bar| if top { bar.border_b_1().rounded_t(corner) } else { bar.border_t_1().rounded_b(corner) })
            .child(content)
            .into_any_element()
    }
}

impl Element for ScrollPage {
    type RequestLayoutState = ();
    type PrepaintState = PageLayers;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size = size(relative(1.).into(), relative(1.).into());
        style.flex_grow = 1.;
        style.flex_shrink = 1.;
        style.min_size = size(px(0.).into(), px(0.).into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PageLayers {
        let tokens = cx.tokens().clone();
        let mut insets = Insets::default();
        let room = size(bounds.size.width.into(), gpui_kit::AvailableSpace::MinContent);
        let mut bars = Vec::new();
        if let Some(bar) = self.bar.take() {
            let mut bar = Self::bar_element(bar, true, self.padding, self.corner, &tokens);
            insets.top = bar.layout_as_root(room, window, cx).height;
            bars.push((bar, bounds.origin));
        }
        if let Some(footer) = self.footer.take() {
            let mut footer = Self::bar_element(footer, false, self.padding, self.corner, &tokens);
            insets.bottom = footer.layout_as_root(room, window, cx).height;
            bars.push((footer, bounds.origin + point(px(0.), bounds.size.height - insets.bottom)));
        }
        let handle = handle_of(&self.id, self.handle.take(), window, cx);
        let mut body = match self.body.take() {
            Some(body) => body(insets, window, cx),
            None => {
                let (top, bottom) = (insets.top, insets.bottom);
                div()
                    .relative()
                    .size_full()
                    .child(
                        div().id("content").size_full().overflow_y_scroll().track_scroll(&handle).child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .px(self.padding)
                                .pt(top + self.padding)
                                .pb(bottom + self.padding)
                                .children(std::mem::take(&mut self.children)),
                        ),
                    )
                    .child(
                        // The scrollbar runs between the bars.
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(top)
                            .bottom(bottom)
                            .child(scrollbar("scrollbar", &Inner(Rc::new((handle, insets))), Axis::Vertical, cx)),
                    )
                    .into_any_element()
            }
        };
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            body.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            for (bar, origin) in &mut bars {
                bar.prepaint_at(*origin, window, cx);
            }
        });
        PageLayers { body, bars: bars.into_iter().map(|(bar, _)| bar).collect() }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        layers: &mut PageLayers,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            layers.body.paint(window, cx);
            for bar in &mut layers.bars {
                bar.paint(window, cx);
            }
        });
    }
}

/// The part of a scrolling page between its bars, for the scrollbar.
#[derive(Clone)]
struct Inner(Rc<(ScrollHandle, Insets)>);

impl ScrollbarHandle for Inner {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let (handle, insets) = &*self.0;
        let mut bounds = ScrollbarHandle::viewport_bounds(handle);
        bounds.origin.y += insets.top;
        bounds.size.height -= insets.top + insets.bottom;
        bounds
    }
    fn offset(&self) -> gpui_kit::Point<Pixels> {
        ScrollbarHandle::offset(&self.0.0)
    }
    fn set_offset(&self, offset: gpui_kit::Point<Pixels>) {
        ScrollbarHandle::set_offset(&self.0.0, offset);
    }
    fn content_size(&self) -> gpui_kit::Size<Pixels> {
        let (handle, insets) = &*self.0;
        let mut size = ScrollbarHandle::content_size(handle);
        size.height -= insets.top + insets.bottom;
        size
    }
}

/// Scrolls a handle back to its top.
pub fn scroll_to_top(handle: &ScrollHandle) {
    handle.set_offset(point(px(0.), px(0.)));
}

