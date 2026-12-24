//! Looking at one thing closely: a picture or something the graphics card draws.
//!
//! The wheel belongs to the page until the viewer is clicked. A second click, or the pointer
//! leaving it, gives the wheel back.

mod compare;
mod crop;
mod full_window;
mod lightbox;
mod state;

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, CursorStyle, DispatchPhase, ElementId, Hitbox, HitboxBehavior, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    RenderOnce, ScrollDelta, ScrollEvent, SharedString, Size, Styled, Window, canvas, div, fill, prelude::FluentBuilder, px,
    white,
};
use qaqr_core::t;

pub use compare::Comparison;
pub use crop::{Cropper, CropperState};
pub use full_window::FullWindow;
pub(crate) use full_window::{init, open_since, tell_pointer};
pub use lightbox::{Lightbox, LightboxPage};
pub use state::{ViewTransform, ViewerState};

use crate::{
    button::IconButton,
    icon::Lucide,
    picture::Picture,
    surface::Surface,
    theme::{ThemeExt, Tokens, radius, text},
};
use state::{Grab, content_bounds, covered};

/// One step of the wheel, or one press of a button.
const STEP: f32 = 1.25;
/// A press that moves less than this is a click.
const STILL: f32 = 4.;

type On<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type Draw = Box<dyn FnOnce(ViewTransform, &mut Window, &mut App) -> AnyElement>;

enum Content {
    Picture(Picture),
    Compare(Comparison),
    Draw(Draw),
}

/// Shows something with zoom. It fills its parent.
///
/// ```ignore
/// Viewer::new("cover", &self.viewer, Picture::file(path))
///     .pages(self.shown, self.pictures.len(), cx.listener(|this, page: &usize, _, cx| this.show(*page, cx)))
///     .on_full_screen(cx.listener(|this, _, window, cx| this.open_lightbox(window, cx)))
/// ```
#[derive(IntoElement)]
pub struct Viewer {
    id: ElementId,
    state: ViewerState,
    content: Content,
    pages: Option<(usize, usize, On<usize>)>,
    on_full_screen: Option<On<()>>,
    actions: Vec<AnyElement>,
    takes_wheel: bool,
    quiet: bool,
    size: Option<(f32, f32)>,
    checkered: bool,
    corner: Pixels,
}

impl Viewer {
    pub fn new(id: impl Into<ElementId>, state: &ViewerState, picture: Picture) -> Self {
        Self::build(id.into(), state, Content::Picture(picture.contain()))
    }

    /// Two pictures of the same thing, divided by a line that can be moved.
    pub fn compare(id: impl Into<ElementId>, state: &ViewerState, comparison: Comparison) -> Self {
        Self::build(id.into(), state, Content::Compare(comparison))
    }

    /// Anything that draws itself with a zoom, such as a model. `draw` makes an element that
    /// fills the viewer.
    pub fn draw<E: IntoElement>(
        id: impl Into<ElementId>,
        state: &ViewerState,
        draw: impl FnOnce(ViewTransform, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        let draw: Draw = Box::new(move |view, window, cx| draw(view, window, cx).into_any_element());
        Self::build(id.into(), state, Content::Draw(draw))
    }

    fn build(id: ElementId, state: &ViewerState, content: Content) -> Self {
        Self {
            id,
            state: state.clone(),
            content,
            pages: None,
            on_full_screen: None,
            actions: Vec::new(),
            takes_wheel: false,
            quiet: false,
            size: None,
            checkered: false,
            corner: radius::CARD,
        }
    }

    /// Which of how many is shown. Arrows at the sides and the arrow keys go to the others.
    pub fn pages(
        mut self,
        shown: usize,
        count: usize,
        on_change: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.pages = Some((shown, count, Rc::new(on_change)));
        self
    }

    /// Adds the button for full screen; Enter does the same.
    pub fn on_full_screen(mut self, handler: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self.on_full_screen = Some(Rc::new(handler));
        self
    }

    /// Adds a button in the lower right corner; use small ones with `on_image`.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }

    /// The wheel always zooms, for a viewer that has the window to itself.
    pub fn takes_wheel(mut self) -> Self {
        self.takes_wheel = true;
        self
    }

    /// Without the buttons that lie on the picture.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// The shape of what is drawn, so that it cannot be moved away from the edges. Pictures know
    /// their own.
    pub fn content_size(mut self, size: Size<Pixels>) -> Self {
        self.size = Some((size.width.into(), size.height.into()));
        self
    }

    /// A pattern of squares beneath content that is partly transparent. It ends where the content
    /// does when its size is known; see [`content_size`](Self::content_size).
    pub fn checkered(mut self) -> Self {
        self.checkered = true;
        self
    }

    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }

    fn handle_key(&self) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        let state = self.state.clone();
        let pages = self.pages.clone();
        let on_full_screen = self.on_full_screen.clone();
        move |event, window, cx| {
            if event.keystroke.modifiers.control || event.keystroke.modifiers.alt {
                return;
            }
            let turn = |forward: bool, window: &mut Window, cx: &mut App| {
                let Some((shown, count, on_change)) = &pages else { return false };
                let next = if forward { Some(shown + 1).filter(|next| next < count) } else { shown.checked_sub(1) };
                if let Some(next) = next {
                    on_change(&next, window, cx);
                }
                true
            };
            let handled = match event.keystroke.key.as_str() {
                "left" => turn(false, window, cx),
                "right" => turn(true, window, cx),
                "+" | "=" => {
                    state.zoom_by(STEP);
                    true
                }
                "-" => {
                    state.zoom_by(1. / STEP);
                    true
                }
                "0" => {
                    state.fit();
                    true
                }
                "enter" => match &on_full_screen {
                    Some(handler) => {
                        handler(&(), window, cx);
                        true
                    }
                    None => false,
                },
                _ => false,
            };
            if handled {
                cx.stop_propagation();
                window.refresh();
            }
        }
    }
}

impl RenderOnce for Viewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let on_key = self.handle_key();
        let (view, active, grabbed, size) = {
            let mut state = self.state.0.borrow_mut();
            let size = match &self.content {
                Content::Picture(picture) => picture.size(cx),
                Content::Compare(comparison) => comparison.size(cx),
                Content::Draw(_) => None,
            }
            .or(self.size);
            state.frame.covered = size.map_or((1., 1.), |size| covered(size, state.frame.bounds));
            if state.step() {
                window.request_animation_frame();
            }
            (state.shown, state.active, state.grab.as_ref().is_some_and(|grab| grab.moved), size)
        };
        let content = match self.content {
            Content::Picture(picture) => picture.viewed(view).into_any_element(),
            Content::Compare(comparison) => comparison.draw(&self.state, view, &tokens),
            Content::Draw(draw) => draw(view, window, cx),
        };
        let zoomed = view.zoom > 1.001;
        let state = self.state.clone();
        div()
            .id(self.id.clone())
            .group("viewer")
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(self.corner)
            .track_focus(&self.state.focus_handle())
            .on_key_down(on_key)
            .cursor(match (zoomed, grabbed) {
                (_, true) => CursorStyle::ClosedHand,
                (true, false) => CursorStyle::OpenHand,
                _ => CursorStyle::PointingHand,
            })
            .when(self.checkered, |viewer| {
                let square = gpui_kit::checkerboard(tokens.fg3.opacity(0.14), 12.);
                let ground = canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let area = match size {
                            Some(size) => content_bounds(size, view, bounds),
                            None => bounds,
                        };
                        window.paint_quad(fill(area, square));
                    },
                );
                viewer.child(ground.absolute().inset_0())
            })
            .child(content)
            .child(watch(state, self.takes_wheel).absolute().inset_0())
            .when(active && !self.takes_wheel, |viewer| {
                viewer.child(
                    div().absolute().inset_0().rounded(self.corner).border_2().border_color(tokens.accent.opacity(0.8)),
                )
            })
            .when(!self.quiet, |viewer| {
                viewer.children(self.pages.map(|pages| turning(&self.id, pages, !self.takes_wheel, &tokens))).child(buttons(
                    &self.id,
                    &self.state,
                    view,
                    self.actions,
                    self.on_full_screen,
                ))
            })
    }
}

/// Follows wheel and pointer. It lies over the content and beneath the buttons.
fn watch(state: ViewerState, takes_wheel: bool) -> gpui_kit::Canvas<Hitbox> {
    let measured = state.clone();
    canvas(
        move |bounds, window, _| {
            measured.0.borrow_mut().frame.bounds = bounds;
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |bounds, hitbox, window, _| {
            let view = window.current_view();
            window.on_mouse_event({
                let (state, hitbox) = (state.clone(), hitbox.clone());
                move |event: &ScrollEvent, phase, window, cx| {
                    let mut inner = state.0.borrow_mut();
                    let zooms = takes_wheel || inner.active || event.modifiers.control;
                    if phase != DispatchPhase::Bubble || !zooms || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let steps = match event.delta {
                        ScrollDelta::Lines(lines) => lines.y / 3.,
                        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 100.,
                    };
                    inner.target = inner.frame.zoomed(inner.target, STEP.powf(steps), event.position);
                    cx.stop_propagation();
                    cx.notify(view);
                }
            });
            window.on_mouse_event({
                let (state, hitbox) = (state.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && hitbox.is_hovered(window)
                    {
                        let mut inner = state.0.borrow_mut();
                        inner.grab = Some(Grab { pointer: event.position, pan: inner.target.pan, moved: false });
                        cx.notify(view);
                    }
                }
            });
            window.on_mouse_event({
                let state = state.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let mut inner = state.0.borrow_mut();
                    let inner = &mut *inner;
                    if let Some(grab) = &mut inner.grab {
                        let way = event.position - grab.pointer;
                        grab.moved |= f32::from(way.x).hypot(way.y.into()) > STILL;
                        if grab.moved && inner.target.zoom > 1. {
                            inner.target.pan = inner.frame.within(inner.target.zoom, grab.pan + way);
                            inner.shown.pan = inner.target.pan;
                            cx.notify(view);
                        }
                    } else if inner.active && !bounds.contains(&event.position) {
                        inner.active = false;
                        cx.notify(view);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let mut inner = state.0.borrow_mut();
                let Some(grab) = inner.grab.take() else { return };
                if !grab.moved {
                    if event.click_count == 2 {
                        inner.active = true;
                        inner.target = if inner.target.is_fitted() {
                            inner.frame.zoomed(ViewTransform::default(), 2.5, event.position)
                        } else {
                            ViewTransform::default()
                        };
                    } else {
                        inner.active = !inner.active;
                    }
                }
                cx.notify(view);
            });
        },
    )
}

fn named(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

/// The arrows at the sides, and the counter unless it stands elsewhere.
fn turning(
    id: &ElementId,
    (shown, count, on_change): (usize, usize, On<usize>),
    counted: bool,
    tokens: &Tokens,
) -> AnyElement {
    let arrow = |name, icon, label: SharedString, to: Option<usize>, left: bool| {
        let on_change = on_change.clone();
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .map(|side| if left { side.left(px(10.)) } else { side.right(px(10.)) })
            .flex()
            .items_center()
            .children(to.map(|to| {
                div().rounded_full().occlude().child(
                    IconButton::new(named(id, name), icon, label)
                        .on_image()
                        .on_click(move |_, window, cx| on_change(&to, window, cx)),
                )
            }))
    };
    if count < 2 {
        return div().into_any_element();
    }
    div()
        .absolute()
        .inset_0()
        .child(arrow("previous", Lucide::ChevronLeft, t!("desktop.viewer.previous").into(), shown.checked_sub(1), true))
        .child(arrow(
            "next",
            Lucide::ChevronRight,
            t!("desktop.viewer.next").into(),
            Some(shown + 1).filter(|next| *next < count),
            false,
        ))
        .when(counted, |arrows| {
            arrows.child(
                div()
                .absolute()
                .left(px(10.))
                .bottom(px(10.))
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded_full()
                .plate(tokens)
                .text_size(text::SMALL)
                .text_color(white())
                .child(SharedString::from(format!("{} / {count}", shown + 1))),
            )
        })
        .into_any_element()
}

/// The buttons in the lower right corner.
fn buttons(
    id: &ElementId,
    state: &ViewerState,
    view: ViewTransform,
    actions: Vec<AnyElement>,
    on_full_screen: Option<On<()>>,
) -> impl IntoElement {
    let button = |name, icon, label: SharedString, press: fn(&ViewerState)| {
        let state = state.clone();
        IconButton::new(named(id, name), icon, label).small().on_image().on_click(move |_, window, _| {
            press(&state);
            window.refresh();
        })
    };
    let zoomed = !view.is_fitted();
    div()
        .absolute()
        .right(px(10.))
        .bottom(px(10.))
        .flex()
        .gap(px(4.))
        .occlude()
        .children(actions)
        .child(
            button("out", Lucide::ZoomOut, t!("desktop.viewer.zoomOut").into(), |state| state.zoom_by(1. / STEP))
                .disabled(!zoomed),
        )
        .child(button("in", Lucide::ZoomIn, t!("desktop.viewer.zoomIn").into(), |state| state.zoom_by(STEP)))
        .child(button("fit", Lucide::Scan, t!("desktop.viewer.fit").into(), ViewerState::fit).disabled(!zoomed))
        .when_some(on_full_screen, |plate, handler| {
            plate.child(
                IconButton::new(named(id, "full"), Lucide::Maximize2, t!("desktop.viewer.fullScreen"))
                    .small()
                    .on_image()
                    .on_click(move |_, window, cx| handler(&(), window, cx)),
            )
        })
}
