//! The text of posts, and Markdown.

use std::{cell::Cell, ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Element, ElementId, FontStyle, FontWeight, GlobalElementId,
    HighlightStyle, Hitbox, HitboxBehavior, Hsla, InspectorElementId, InteractiveElement, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce,
    SharedString, StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText, Subscription, TextLayout,
    UnderlineStyle, Window,
    base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun},
    component::text::TextView,
    div, fill, point,
    prelude::FluentBuilder,
    px, size, white,
};
use qaqr_core::api::sites::{Block, Inline, RichText};

use crate::{
    icon::{Lucide, icon},
    picture::Picture,
    surface::{Surface, hairline},
    theme::{FONT_DISPLAY, FONT_MONO, ThemeExt, Tokens, radius, text},
    viewer::{Lightbox, LightboxPage},
};

type Load = Rc<dyn Fn(&str) -> Picture>;
type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnPicture = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Pictures are not made higher than this; a click shows them large.
const TALLEST: Pixels = px(560.);

/// Draws the text of a post. It is as high as it needs to be. Text can be selected and copied.
///
/// ```ignore
/// RichTextView::new("post", post.text.clone())
///     .picture(|url| Picture::cached(cache_file(url), move || download(url)))
///     .on_link(cx.listener(|this, url: &str, window, cx| this.open(url, window, cx)))
/// ```
#[derive(IntoElement)]
pub struct RichTextView {
    id: ElementId,
    text: Arc<RichText>,
    picture: Option<Load>,
    on_link: Option<OnLink>,
    on_picture: Option<OnPicture>,
}

impl RichTextView {
    pub fn new(id: impl Into<ElementId>, text: Arc<RichText>) -> Self {
        Self { id: id.into(), text, picture: None, on_link: None, on_picture: None }
    }

    /// Makes a picture from its address. Without this pictures are left out.
    pub fn picture(mut self, load: impl Fn(&str) -> Picture + 'static) -> Self {
        self.picture = Some(Rc::new(load));
        self
    }

    /// A link was clicked, or a video.
    pub fn on_link(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(handler));
        self
    }

    /// Picture number so and so was clicked. Without this all of them open in a [`Lightbox`].
    pub fn on_picture(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_picture = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RichTextView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut writer = Writer {
            tokens: cx.tokens().clone(),
            picture: self.picture,
            on_link: self.on_link,
            on_picture: self.on_picture,
            pictures: collect(&self.text),
            runs: 0,
            shown: 0,
        };
        let content = writer.blocks(&self.text, window, cx);
        div().id(self.id).w_full().text_size(text::BODY).line_height(px(21.)).child(content)
    }
}

/// The addresses and names of all pictures, in the order they are drawn.
fn collect(text: &RichText) -> Rc<Vec<(String, String)>> {
    fn walk(text: &RichText, found: &mut Vec<(String, String)>) {
        for block in &text.blocks {
            match block {
                Block::Image { url, name, .. } => found.push((url.clone(), name.clone())),
                Block::List { items, .. } => items.iter().for_each(|item| walk(item, found)),
                Block::Quote { content } => walk(content, found),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(text, &mut found);
    Rc::new(found)
}

struct Writer {
    tokens: Tokens,
    picture: Option<Load>,
    on_link: Option<OnLink>,
    on_picture: Option<OnPicture>,
    pictures: Rc<Vec<(String, String)>>,
    /// How many pieces of text and pictures were written; they number their elements.
    runs: usize,
    shown: usize,
}

impl Writer {
    fn blocks(&mut self, text: &RichText, window: &mut Window, cx: &mut App) -> AnyElement {
        let blocks: Vec<AnyElement> = text.blocks.iter().map(|block| self.block(block, window, cx)).collect();
        div().flex().flex_col().w_full().min_w_0().gap(px(10.)).children(blocks).into_any_element()
    }

    fn block(&mut self, block: &Block, window: &mut Window, cx: &mut App) -> AnyElement {
        let tokens = self.tokens.clone();
        match block {
            Block::Paragraph { text } => self.run(text).into_any_element(),
            Block::Heading { level, text } => {
                let size = match level {
                    1 => text::TITLE,
                    2 => px(17.),
                    3 => text::LARGE,
                    _ => text::BODY,
                };
                div()
                    .pt(px(6.))
                    .font_family(FONT_DISPLAY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(size)
                    .line_height(size * 1.4)
                    .child(self.run(text))
                    .into_any_element()
            }
            Block::List { ordered, items } => {
                let rows: Vec<AnyElement> = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let mark: SharedString =
                            if *ordered { format!("{}.", index + 1).into() } else { "•".into() };
                        div()
                            .flex()
                            .w_full()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_none()
                                    .min_w(px(16.))
                                    .flex()
                                    .justify_end()
                                    .text_color(tokens.fg3)
                                    .child(mark),
                            )
                            .child(div().flex_1().min_w_0().child(self.blocks(item, window, cx)))
                            .into_any_element()
                    })
                    .collect();
                div().flex().flex_col().w_full().gap(px(5.)).children(rows).into_any_element()
            }
            Block::Quote { content } => div()
                .w_full()
                .pl(px(12.))
                .border_l_2()
                .border_color(tokens.line_strong)
                .text_color(tokens.fg2)
                .child(self.blocks(content, window, cx))
                .into_any_element(),
            Block::Code { text } => {
                let text = Inline { text: text.clone(), ..Default::default() };
                div()
                    .w_full()
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(radius::CONTROL)
                    .bg(tokens.control)
                    .font_family(FONT_MONO)
                    .text_size(text::SMALL)
                    .line_height(px(19.))
                    .child(self.run(std::slice::from_ref(&text)))
                    .into_any_element()
            }
            Block::Image { url, link, .. } => self.image(url, link.as_deref(), cx),
            Block::Video { url, poster, .. } => self.video(url, poster),
            Block::Rule => div().w_full().py(px(4.)).child(hairline(&tokens)).into_any_element(),
        }
    }

    fn run(&mut self, inlines: &[Inline]) -> Run {
        let tokens = &self.tokens;
        let mut content = String::new();
        let mut styles = Vec::new();
        let mut links = Vec::new();
        let mut codes = Vec::new();
        for inline in inlines.iter().filter(|inline| !inline.text.is_empty()) {
            let start = content.len();
            content.push_str(&inline.text);
            let range = start..content.len();
            let color = match (&inline.link, inline.strike) {
                (Some(_), _) => Some(tokens.accent_text),
                (None, true) => Some(tokens.fg3),
                (None, false) => None,
            };
            let style = HighlightStyle {
                color,
                font_weight: inline.bold.then_some(FontWeight::BOLD),
                font_style: inline.italic.then_some(FontStyle::Italic),
                strikethrough: inline
                    .strike
                    .then_some(StrikethroughStyle { thickness: px(1.), color: Some(tokens.fg2) }),
                ..Default::default()
            };
            if style != HighlightStyle::default() {
                styles.push((range.clone(), style));
            }
            if inline.code {
                codes.push(range.clone());
            }
            if let Some(link) = &inline.link {
                links.push((range, SharedString::from(link)));
            }
        }
        self.runs += 1;
        Run {
            id: ("text", self.runs).into(),
            text: content.into(),
            styles,
            links: links.into(),
            codes,
            plate: tokens.control_hover,
            on_link: self.on_link.clone(),
            selection: tokens.accent.opacity(0.34),
            styled: StyledText::new(""),
        }
    }

    fn image(&mut self, url: &str, link: Option<&str>, cx: &mut App) -> AnyElement {
        let index = self.shown;
        self.shown += 1;
        let Some(load) = self.picture.clone() else { return div().into_any_element() };
        let picture = load(url);
        let natural = picture.size(cx);
        let link = link.map(SharedString::from).zip(self.on_link.clone());
        let (on_picture, pictures) = (self.on_picture.clone(), self.pictures.clone());
        // Until the picture is there its place has the shape most of them have.
        let (width, height) = natural.unwrap_or((960., 540.));
        let shrink = (f32::from(TALLEST) / height.max(1.)).min(1.);
        let linked = link.is_some();
        div()
            .id(("picture", index))
            .relative()
            .w_full()
            .max_w(px(width * shrink))
            .map(|mut place| {
                place.style().aspect_ratio = Some(width.max(1.) / height.max(1.));
                place
            })
            .cursor_pointer()
            .child(picture.contain().rounded(radius::CONTROL))
            .when(linked, |place| {
                place.child(
                    div()
                        .absolute()
                        .right(px(8.))
                        .bottom(px(8.))
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .plate(&self.tokens)
                        .child(icon(Lucide::ExternalLink, px(13.), white())),
                )
            })
            .on_click(move |_, window, cx| match (&link, &on_picture) {
                (Some((link, handler)), _) => handler(link, window, cx),
                (None, Some(handler)) => handler(index, window, cx),
                (None, None) => {
                    let page = |(url, name): &(String, String)| LightboxPage::new(load(url)).name(name.clone());
                    Lightbox::new(pictures.iter().map(page).collect()).at(index).open(window, cx);
                }
            })
            .into_any_element()
    }

    fn video(&mut self, url: &str, poster: &str) -> AnyElement {
        self.runs += 1;
        let poster = self.picture.as_ref().filter(|_| !poster.is_empty()).map(|load| load(poster));
        let (url, on_link) = (url.to_owned(), self.on_link.clone());
        div()
            .id(("video", self.runs))
            .relative()
            .w_full()
            .max_w(px(480.))
            .h(px(270.))
            .rounded(radius::CONTROL)
            .bg(self.tokens.control)
            .cursor_pointer()
            .children(poster.map(|poster| poster.rounded(radius::CONTROL)))
            .child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .size(px(52.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .plate(&self.tokens)
                        .child(icon(Lucide::Play, px(22.), white())),
                ),
            )
            .on_click(move |_, window, cx| {
                if let Some(handler) = &on_link {
                    handler(&url, window, cx);
                }
            })
            .into_any_element()
    }
}

/// Markdown, such as the notes of a release. Text can be selected; links open in the browser
/// unless they are handled.
#[derive(IntoElement)]
pub struct MarkdownView {
    id: ElementId,
    text: SharedString,
    on_link: Option<OnLink>,
}

impl MarkdownView {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), text: text.into(), on_link: None }
    }
    pub fn on_link(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_link = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for MarkdownView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The library asks for a handler that can change threads; the handle of an entity can.
        let key = ElementId::NamedChild(Arc::new(self.id.clone()), "link".into());
        let handler = window.use_keyed_state(key, cx, |_, _| None::<OnLink>);
        handler.update(cx, |handler, _| *handler = self.on_link);
        div().w_full().text_size(text::BODY).line_height(px(21.)).child(
            TextView::markdown(self.id, self.text).selectable(true).on_link_click(move |url, _, window, cx| {
                match handler.read(cx).clone() {
                    Some(handler) => handler(url, window, cx),
                    None => cx.open_url(url),
                }
            }),
        )
    }
}

/// A piece of text that can be selected and has links.
struct Run {
    id: ElementId,
    text: SharedString,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    links: Rc<[(Range<usize>, SharedString)]>,
    /// Pieces of code, each on a small plate.
    codes: Vec<Range<usize>>,
    plate: Hsla,
    on_link: Option<OnLink>,
    selection: Hsla,
    styled: StyledText,
}

struct Kept {
    handle: TextSelectionHandle,
    /// The link under the pointer, and the one that was pressed.
    over: Rc<Cell<Option<usize>>>,
    pressed: Rc<Cell<Option<usize>>>,
    // A drag changes the selection without a frame of its own.
    _refresh: Subscription,
}

struct Shared {
    handle: TextSelectionHandle,
    over: Rc<Cell<Option<usize>>>,
    pressed: Rc<Cell<Option<usize>>>,
}

impl Element for Run {
    type RequestLayoutState = Shared;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Shared) {
        let fallback = || GlobalElementId::default();
        let own = id.cloned().unwrap_or_else(fallback);
        let shared = window.with_element_state(&own, |kept: Option<Kept>, window| {
            let kept = kept.unwrap_or_else(|| {
                let handle = TextSelectionHandle::new(self.text.clone(), cx);
                let _refresh = handle.refresh_window_on_change(window, cx);
                Kept { handle, over: Rc::default(), pressed: Rc::default(), _refresh }
            });
            let shared =
                Shared { handle: kept.handle.clone(), over: kept.over.clone(), pressed: kept.pressed.clone() };
            (shared, kept)
        });
        let mut styles = self.styles.clone();
        if let Some((range, _)) = shared.over.get().and_then(|link| self.links.get(link))
            && let Some((_, style)) = styles.iter_mut().find(|(styled, _)| styled == range)
        {
            style.underline = Some(UnderlineStyle { thickness: px(1.), color: style.color, wavy: false });
        }
        self.styled = StyledText::new(self.text.clone()).with_highlights(styles);
        let (layout, ()) = self.styled.request_layout(id, inspector, window, cx);
        (layout, shared)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Shared,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled.prepaint(id, inspector, bounds, &mut (), window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shared: &mut Shared,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let handle = &shared.handle;
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx)
            .in_paint_order();
        handle.register(registration, window, cx);
        let layout = self.styled.layout().clone();
        for code in &self.codes {
            for part in marked(&layout, code, bounds) {
                let plate = Bounds::from_corners(
                    part.origin + point(px(-3.), px(1.5)),
                    part.bottom_right() + point(px(3.), px(-1.5)),
                );
                window.paint_quad(fill(plate, self.plate).corner_radii(px(5.)));
            }
        }
        let projection =
            handle.update_runs(&[TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)], cx);
        for range in projection.ranges().iter().flatten() {
            for part in marked(&layout, range, bounds) {
                window.paint_quad(fill(part, self.selection));
            }
        }
        self.styled.paint(id, inspector, bounds, &mut (), &mut (), window, cx);
        self.follow(layout, shared, hitbox, window);
    }
}

impl Run {
    fn follow(&self, layout: TextLayout, shared: &Shared, hitbox: &Hitbox, window: &mut Window) {
        let Some(on_link) = self.on_link.clone().filter(|_| !self.links.is_empty()) else { return };
        let view = window.current_view();
        let links = self.links.clone();
        let link_at = {
            let hitbox = hitbox.clone();
            Rc::new(move |at: Point<Pixels>, window: &Window| {
                let index = layout.index_for_position(at).ok().filter(|_| hitbox.is_hovered(window))?;
                links.iter().position(|(range, _)| range.contains(&index))
            })
        };
        if link_at(window.mouse_position(), window).is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        window.on_mouse_event({
            let (over, link_at) = (shared.over.clone(), link_at.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let link = link_at(event.position, window);
                    if over.replace(link) != link {
                        cx.notify(view);
                    }
                }
            }
        });
        window.on_mouse_event({
            let (pressed, link_at) = (shared.pressed.clone(), link_at.clone());
            move |event: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    pressed.set(link_at(event.position, window));
                }
            }
        });
        let (pressed, links) = (shared.pressed.clone(), self.links.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            // Released on the same link; a selection that ends elsewhere opens nothing.
            let Some(link) = pressed.take().filter(|link| link_at(event.position, window) == Some(*link)) else {
                return;
            };
            cx.stop_propagation();
            on_link(&links[link].1, window, cx);
        });
    }
}

/// The areas behind selected text.
fn marked(layout: &TextLayout, range: &Range<usize>, bounds: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let (Some(start), Some(end)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else {
        return Vec::new();
    };
    let line = layout.line_height();
    if start.y == end.y {
        return vec![Bounds::new(start, size(end.x - start.x, line))];
    }
    let mut parts = vec![Bounds::new(start, size(bounds.right() - start.x, line))];
    if end.y > start.y + line {
        let between = point(bounds.left(), start.y + line);
        parts.push(Bounds::new(between, size(bounds.size.width, end.y - between.y)));
    }
    parts.push(Bounds::new(point(bounds.left(), end.y), size(end.x - bounds.left(), line)));
    parts
}
