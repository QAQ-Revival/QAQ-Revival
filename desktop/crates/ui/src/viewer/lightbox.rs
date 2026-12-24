//! Pictures over the whole window.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px, white,
};
use qaqr_core::t;

use super::{Comparison, FullWindow, Viewer, ViewerState};
use crate::{button::IconButton, icon::Lucide, picture::Picture, strip::ThumbStrip, theme::text};

/// One picture, or two that are compared.
pub struct LightboxPage {
    picture: Option<Picture>,
    comparison: Option<Comparison>,
    thumb: Option<Picture>,
    name: SharedString,
}

impl LightboxPage {
    pub fn new(picture: Picture) -> Self {
        Self { thumb: Some(picture.clone()), picture: Some(picture), comparison: None, name: SharedString::default() }
    }
    pub fn compare(comparison: Comparison) -> Self {
        Self { picture: None, comparison: Some(comparison), thumb: None, name: SharedString::default() }
    }
    /// A smaller picture for the row of thumbnails.
    pub fn thumb(mut self, picture: Picture) -> Self {
        self.thumb = Some(picture);
        self
    }
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }
}

type Pages = Rc<dyn Fn(usize, &mut Window, &mut App) -> LightboxPage>;
type Extra = Rc<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;
type OnPage = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type Follow = Box<dyn FnOnce(&mut Context<LightboxView>) -> Subscription>;

/// Shows pictures over the whole window until Escape is pressed.
///
/// ```ignore
/// Lightbox::new(pages).at(index)
///     .above(|index, window, cx| choices(index))
///     .on_page(cx.listener(|this, index: &usize, _, cx| this.show(*index, cx)))
///     .follow(&cx.entity())
///     .open(window, cx);
/// ```
pub struct Lightbox {
    count: usize,
    page: Pages,
    shown: usize,
    above: Option<Extra>,
    below: Option<Extra>,
    on_page: Option<OnPage>,
    follows: Vec<Follow>,
}

impl Lightbox {
    pub fn new(pages: Vec<LightboxPage>) -> Self {
        let pages: Vec<_> = pages
            .into_iter()
            .map(|page| (page.picture, page.comparison.map(Rc::new), page.thumb, page.name))
            .collect();
        Self::of(pages.len(), move |index, _, _| {
            let (picture, comparison, thumb, name) = &pages[index];
            LightboxPage {
                picture: picture.clone(),
                comparison: comparison.as_deref().cloned(),
                thumb: thumb.clone(),
                name: name.clone(),
            }
        })
    }

    /// Pages that are asked for whenever the window is drawn, for pictures that change while
    /// they are shown. See [`follow`](Self::follow).
    pub fn of(count: usize, page: impl Fn(usize, &mut Window, &mut App) -> LightboxPage + 'static) -> Self {
        Self {
            count,
            page: Rc::new(page),
            shown: 0,
            above: None,
            below: None,
            on_page: None,
            follows: Vec::new(),
        }
    }

    /// The page to begin with.
    pub fn at(mut self, index: usize) -> Self {
        self.shown = index;
        self
    }

    /// The page's own choices, in the middle of the upper bar.
    pub fn above<E: IntoElement>(mut self, draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static) -> Self {
        self.above = Some(Rc::new(move |index, window, cx| draw(index, window, cx).into_any_element()));
        self
    }

    /// More of them below the picture.
    pub fn below<E: IntoElement>(mut self, draw: impl Fn(usize, &mut Window, &mut App) -> E + 'static) -> Self {
        self.below = Some(Rc::new(move |index, window, cx| draw(index, window, cx).into_any_element()));
        self
    }

    /// Another picture is shown.
    pub fn on_page(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_page = Some(Rc::new(handler));
        self
    }

    /// Draws again whenever this view does, so choices above and below show its state.
    pub fn follow<T: 'static>(mut self, view: &Entity<T>) -> Self {
        let view = view.clone();
        self.follows.push(Box::new(move |cx| cx.observe(&view, |_, _, cx| cx.notify())));
        self
    }

    pub fn open(mut self, window: &mut Window, cx: &mut App) {
        if self.count == 0 {
            return;
        }
        let viewer = ViewerState::new(cx);
        let focus = viewer.focus_handle();
        let view = cx.new(|cx| {
            let follows = std::mem::take(&mut self.follows).into_iter().map(|follow| follow(cx)).collect();
            self.shown = self.shown.min(self.count - 1);
            LightboxView { lightbox: self, viewer, _follows: follows }
        });
        FullWindow::open(view, Some(focus), |_, _| {}, window, cx);
    }
}

struct LightboxView {
    lightbox: Lightbox,
    viewer: ViewerState,
    _follows: Vec<Subscription>,
}

impl LightboxView {
    fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.lightbox.shown == index || index >= self.lightbox.count {
            return;
        }
        self.lightbox.shown = index;
        self.viewer.reset();
        if let Some(handler) = self.lightbox.on_page.clone() {
            // The page may open or close something, which must not happen while this changes.
            window.defer(cx, move |window, cx| handler(&index, window, cx));
        }
        cx.notify();
    }
}

impl Render for LightboxView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (index, count, viewer) = (self.lightbox.shown, self.lightbox.count, self.viewer.clone());
        let (draw_page, above, below) =
            (self.lightbox.page.clone(), self.lightbox.above.clone(), self.lightbox.below.clone());
        let page = draw_page(index, window, cx);
        let turn = cx.listener(|this, index: &usize, window, cx| this.show(*index, window, cx));
        let shown = match (page.picture, page.comparison) {
            (Some(picture), _) => Viewer::new("picture", &viewer, picture),
            (None, Some(comparison)) => Viewer::compare("picture", &viewer, comparison),
            (None, None) => Viewer::draw("picture", &viewer, |_, _, _| div()),
        };
        let strip = (count > 1).then(|| {
            let mut strip = ThumbStrip::new("thumbs", index).on_image();
            for index in 0..count {
                strip = strip.picture(draw_page(index, window, cx).thumb);
            }
            strip.on_change(cx.listener(|this, index: &usize, window, cx| this.show(*index, window, cx)))
        });
        let name = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_baseline()
            .gap(px(10.))
            .child(div().min_w_0().truncate().text_size(text::LARGE).child(page.name))
            .when(count > 1, |name| {
                name.child(
                    div()
                        .flex_none()
                        .text_size(text::SMALL)
                        .text_color(white().opacity(0.6))
                        .child(SharedString::from(format!("{} / {count}", index + 1))),
                )
            });
        let close = IconButton::new("close", Lucide::X, t!("common.actions.close"))
            .on_image()
            .on_click(|_, window, cx| FullWindow::close(window, cx));
        div()
            .id("lightbox")
            .size_full()
            .flex()
            .flex_col()
            // What the page's own choices did may show anywhere in here.
            .on_click(|_, window, _| window.refresh())
            .child(
                div()
                    .h(px(60.))
                    .w_full()
                    .px(px(16.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .child(name)
                    .children(above.map(|draw| div().flex().flex_none().child(draw(index, window, cx))))
                    .child(div().flex_1().flex().justify_end().child(close)),
            )
            .child(
                div().flex_1().min_h_0().px(px(16.)).child(shown.pages(index, count, turn).takes_wheel()),
            )
            .children(below.map(|draw| {
                div().flex().flex_none().justify_center().px(px(16.)).pt(px(12.)).child(draw(index, window, cx))
            }))
            .child(div().flex_none().py(px(12.)).px(px(16.)).children(strip))
    }
}
