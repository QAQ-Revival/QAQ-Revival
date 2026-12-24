//! Choosing a part of a picture.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    App, Bounds, CursorStyle, DispatchPhase, FocusHandle, Hitbox, HitboxBehavior, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    RenderOnce, ScrollDelta, ScrollEvent, Styled, Window, black, canvas, div, fill, outline, point,
    prelude::FluentBuilder, px, size, white,
};
use qaqr_core::t;

use crate::{
    button::IconButton,
    icon::Lucide,
    picture::Picture,
    theme::radius,
};

const CLOSEST: f32 = 3.;
const STEP: f32 = 1.15;
/// The space around the frame.
const MARGIN: Pixels = px(24.);
/// How near to an edge a press takes hold of it.
const REACH: Pixels = px(12.);
/// The smallest part that can be chosen, in each direction.
const SMALLEST: f32 = 0.04;

/// Left, top, width, height, in parts of the picture.
type Area = [f32; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    left: bool,
    top: bool,
    right: bool,
    bottom: bool,
}

struct Grab {
    pointer: Point<Pixels>,
    area: Area,
    held: Held,
}

struct Crop {
    focus: FocusHandle,
    zoom: f32,
    /// The middle of what is chosen.
    center: (f32, f32),
    /// What is chosen when any shape is allowed.
    free: Area,
    turns: u8,
    aspect: Option<f32>,
    /// Width and height of the turned picture.
    size: Option<(f32, f32)>,
    /// Where the whole picture is drawn, and where the frame is.
    drawn: Bounds<Pixels>,
    frame: Bounds<Pixels>,
    grab: Option<Grab>,
}

/// What is chosen in a [`Cropper`]. Whoever opens it keeps this; copies share it.
#[derive(Clone)]
pub struct CropperState(Rc<RefCell<Crop>>);

impl CropperState {
    pub fn new(cx: &mut App) -> Self {
        Self(Rc::new(RefCell::new(Crop {
            focus: cx.focus_handle().tab_stop(true),
            zoom: 1.,
            center: (0.5, 0.5),
            free: [0., 0., 1., 1.],
            turns: 0,
            aspect: None,
            size: None,
            drawn: Bounds::default(),
            frame: Bounds::default(),
            grab: None,
        })))
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.0.borrow().focus.clone()
    }

    /// Left, top, width and height of what is chosen, in parts of the picture after its turns.
    /// Until the picture is there that is all of it.
    pub fn area(&self) -> [f32; 4] {
        self.0.borrow().area()
    }

    /// Quarter turns clockwise that come before the crop.
    pub fn turns(&self) -> u8 {
        self.0.borrow().turns
    }

    /// Chooses everything again. Call it when another picture is loaded.
    pub fn reset(&self) {
        let mut crop = self.0.borrow_mut();
        crop.turns = 0;
        crop.size = None;
        crop.begin();
    }

    fn turn(&self) {
        let mut crop = self.0.borrow_mut();
        crop.turns = (crop.turns + 1) % 4;
        crop.size = None;
        crop.begin();
    }

    fn zoom_by(&self, factor: f32) {
        let mut crop = self.0.borrow_mut();
        crop.zoom = (crop.zoom * factor).clamp(1., CLOSEST);
        crop.hold();
    }
}

impl Crop {
    fn begin(&mut self) {
        (self.zoom, self.center, self.free, self.grab) = (1., (0.5, 0.5), [0., 0., 1., 1.], None);
    }

    fn area(&self) -> Area {
        match (self.aspect, self.size) {
            (Some(aspect), Some(size)) => framed(size, aspect, self.zoom, self.center),
            (Some(_), None) => [0., 0., 1., 1.],
            (None, _) => self.free,
        }
    }

    /// Takes the middle back to where the frame is inside of the picture.
    fn hold(&mut self) {
        let [left, top, width, height] = self.area();
        self.center = (left + width / 2., top + height / 2.);
    }

    /// Follows the pointer from where it took hold.
    fn drag(&mut self, to: Point<Pixels>) {
        let Some(grab) = &self.grab else { return };
        let (across, along) = (
            (to.x - grab.pointer.x) / self.drawn.size.width.max(px(1.)),
            (to.y - grab.pointer.y) / self.drawn.size.height.max(px(1.)),
        );
        let start = grab.area;
        if self.aspect.is_some() {
            // The picture moves, the frame stands still.
            self.center = (start[0] + start[2] / 2. - across, start[1] + start[3] / 2. - along);
            self.hold();
        } else {
            self.free = resized(start, grab.held, (across, along));
        }
    }

    /// What a press at this point takes hold of. Nothing held at the edges moves the whole.
    fn held(&self, at: Point<Pixels>) -> Option<Held> {
        if self.aspect.is_some() {
            return Some(Held::default());
        }
        if !self.frame.dilate(REACH).contains(&at) {
            return None;
        }
        let near = |a: Pixels, b: Pixels| (a - b).abs() <= REACH;
        let (left, right) = (near(at.x, self.frame.left()), near(at.x, self.frame.right()));
        let (top, bottom) = (near(at.y, self.frame.top()), near(at.y, self.frame.bottom()));
        // A narrow frame is near on both sides.
        Some(Held { left: left && !right, right, top: top && !bottom, bottom })
    }

    fn place(&mut self, bounds: Bounds<Pixels>) {
        let room = bounds.inset(MARGIN);
        let Some((width, height)) = self.size else { return };
        if self.aspect.is_none() {
            self.drawn = fitted(room, width / height);
            self.frame = part(self.drawn, self.free);
            return;
        }
        let [left, top, wide, high] = self.area();
        self.frame = fitted(room, wide * width / (high * height).max(f32::EPSILON));
        let drawn = size(self.frame.size.width / wide, self.frame.size.height / high);
        self.drawn = Bounds::new(self.frame.origin - point(drawn.width * left, drawn.height * top), drawn);
    }
}

/// The largest part of a picture with this shape, made smaller by the zoom.
fn framed((width, height): (f32, f32), aspect: f32, zoom: f32, center: (f32, f32)) -> Area {
    let own = width / height.max(1.);
    let (wide, high) = if own > aspect { (aspect / own, 1.) } else { (1., own / aspect) };
    let (wide, high) = (wide / zoom, high / zoom);
    let begin = |center: f32, length: f32| (center - length / 2.).clamp(0., 1. - length);
    [begin(center.0, wide), begin(center.1, high), wide, high]
}

fn resized([left, top, width, height]: Area, held: Held, (across, along): (f32, f32)) -> Area {
    let side = |begin: f32, length: f32, low: bool, high: bool, change: f32| {
        let end = begin + length;
        match (low, high) {
            (true, _) => {
                let begin = (begin + change).clamp(0., end - SMALLEST);
                (begin, end - begin)
            }
            (_, true) => (begin, (length + change).clamp(SMALLEST, 1. - begin)),
            _ => ((begin + change).clamp(0., 1. - length), length),
        }
    };
    if held == Held::default() {
        let (left, width) = side(left, width, false, false, across);
        let (top, height) = side(top, height, false, false, along);
        return [left, top, width, height];
    }
    // An edge that is not held stays where it is.
    let (left, width) = if held.left || held.right { side(left, width, held.left, held.right, across) } else { (left, width) };
    let (top, height) = if held.top || held.bottom { side(top, height, held.top, held.bottom, along) } else { (top, height) };
    [left, top, width, height]
}

/// The largest bounds of this shape in the middle of others.
fn fitted(room: Bounds<Pixels>, aspect: f32) -> Bounds<Pixels> {
    let width = room.size.width.min(room.size.height * aspect).max(px(1.));
    Bounds::centered_at(room.center(), size(width, width / aspect.max(f32::EPSILON)))
}

fn part(whole: Bounds<Pixels>, [left, top, width, height]: Area) -> Bounds<Pixels> {
    Bounds::new(
        whole.origin + point(whole.size.width * left, whole.size.height * top),
        size(whole.size.width * width, whole.size.height * height),
    )
}

/// Lets the user choose a part of a picture. It fills its parent.
///
/// With a fixed shape the frame stands still, and the picture is dragged and zoomed beneath it.
/// Without one the frame has edges that can be dragged.
///
/// ```ignore
/// Cropper::new(&self.crop, Picture::file(path)).aspect(3. / 4.)
/// // On confirm: self.crop.area()
/// ```
#[derive(IntoElement)]
pub struct Cropper {
    state: CropperState,
    picture: Picture,
    aspect: Option<f32>,
    turnable: bool,
}

impl Cropper {
    pub fn new(state: &CropperState, picture: Picture) -> Self {
        Self { state: state.clone(), picture, aspect: None, turnable: false }
    }
    /// Width divided by height of what can be chosen.
    pub fn aspect(mut self, aspect: f32) -> Self {
        self.aspect = Some(aspect);
        self
    }
    /// Adds a button that turns the picture; see [`CropperState::turns`].
    pub fn turnable(mut self) -> Self {
        self.turnable = true;
        self
    }
}

impl RenderOnce for Cropper {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let picture = self.picture.turned(self.state.turns()).bare();
        {
            let mut crop = self.state.0.borrow_mut();
            crop.size = picture.size(cx).or(crop.size);
            if crop.aspect != self.aspect {
                crop.aspect = self.aspect;
                crop.begin();
            }
        }
        let fixed = self.aspect.is_some();
        let button = |name: &'static str, icon, label: String, press: fn(&CropperState)| {
            let state = self.state.clone();
            IconButton::new(name, icon, label).small().on_image().on_click(move |_, window, _| {
                press(&state);
                window.refresh();
            })
        };
        let keys = self.state.clone();
        div()
            .id("cropper")
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(radius::CARD)
            .bg(black().opacity(0.5))
            .track_focus(&self.state.focus_handle())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "+" | "=" => keys.zoom_by(STEP),
                    "-" => keys.zoom_by(1. / STEP),
                    key @ ("left" | "right" | "up" | "down") => {
                        let mut crop = keys.0.borrow_mut();
                        let nudge = 0.01;
                        let (across, along) = match key {
                            "left" => (-nudge, 0.),
                            "right" => (nudge, 0.),
                            "up" => (0., -nudge),
                            _ => (0., nudge),
                        };
                        crop.center = (crop.center.0 + across, crop.center.1 + along);
                        crop.hold();
                        crop.free = resized(crop.free, Held::default(), (across, along));
                    }
                    _ => return,
                }
                cx.stop_propagation();
                window.refresh();
            })
            .child(surface(self.state.clone(), picture).absolute().inset_0())
            .when(fixed || self.turnable, |cropper| {
                cropper.child(
                    div().absolute().left_0().right_0().bottom(px(10.)).flex().justify_center().child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .occlude()
                            .when(fixed, |plate| {
                                plate
                                    .child(button("out", Lucide::ZoomOut, t!("desktop.viewer.zoomOut"), |state| {
                                        state.zoom_by(1. / STEP)
                                    }))
                                    .child(button("in", Lucide::ZoomIn, t!("desktop.viewer.zoomIn"), |state| {
                                        state.zoom_by(STEP)
                                    }))
                            })
                            .when(self.turnable, |plate| {
                                plate.child(button(
                                    "turn",
                                    Lucide::RotateCw,
                                    t!("desktop.viewer.turn"),
                                    CropperState::turn,
                                ))
                            }),
                    ),
                )
            })
    }
}

/// Draws picture and frame, and follows the pointer.
fn surface(state: CropperState, picture: Picture) -> gpui_kit::Canvas<Hitbox> {
    let placed = state.clone();
    canvas(
        move |bounds, window, _| {
            placed.0.borrow_mut().place(bounds);
            window.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |bounds, hitbox, window, cx| {
            let (drawn, frame, ready, fixed, held) = {
                let crop = state.0.borrow();
                let held = crop.grab.as_ref().map(|grab| grab.held).or_else(|| crop.held(window.mouse_position()));
                (crop.drawn, crop.frame, crop.size.is_some(), crop.aspect.is_some(), held)
            };
            // Until its size is known the picture is only asked for.
            picture.paint(if ready { drawn } else { bounds }, window, cx);
            if ready {
                paint_frame(bounds, frame, !fixed, window);
                window.set_cursor_style(cursor(held, fixed), &hitbox);
            }
            follow(state, hitbox, window);
        },
    )
}

fn cursor(held: Option<Held>, fixed: bool) -> CursorStyle {
    match held {
        _ if fixed => CursorStyle::OpenHand,
        None => CursorStyle::Arrow,
        Some(Held { left: false, right: false, top: false, bottom: false }) => CursorStyle::OpenHand,
        Some(Held { left: false, right: false, .. }) => CursorStyle::ResizeUpDown,
        Some(Held { top: false, bottom: false, .. }) => CursorStyle::ResizeLeftRight,
        Some(Held { left, top, .. }) if left == top => CursorStyle::ResizeUpLeftDownRight,
        Some(_) => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn paint_frame(bounds: Bounds<Pixels>, frame: Bounds<Pixels>, handles: bool, window: &mut Window) {
    let shade = black().opacity(0.56);
    let corners = |left, top, right, bottom| Bounds::from_corners(point(left, top), point(right, bottom));
    for side in [
        corners(bounds.left(), bounds.top(), bounds.right(), frame.top()),
        corners(bounds.left(), frame.bottom(), bounds.right(), bounds.bottom()),
        corners(bounds.left(), frame.top(), frame.left(), frame.bottom()),
        corners(frame.right(), frame.top(), bounds.right(), frame.bottom()),
    ] {
        window.paint_quad(fill(side, shade));
    }
    let line = white().opacity(0.26);
    for third in [1. / 3., 2. / 3.] {
        let across = frame.origin + point(frame.size.width * third, px(0.));
        let along = frame.origin + point(px(0.), frame.size.height * third);
        window.paint_quad(fill(Bounds::new(across, size(px(1.), frame.size.height)), line));
        window.paint_quad(fill(Bounds::new(along, size(frame.size.width, px(1.))), line));
    }
    window.paint_quad(outline(frame, white().opacity(0.92), gpui_kit::BorderStyle::Solid));
    if handles {
        let center = frame.center();
        for (x, y, wide, high) in [
            (frame.left(), frame.top(), 12., 12.),
            (frame.right(), frame.top(), 12., 12.),
            (frame.left(), frame.bottom(), 12., 12.),
            (frame.right(), frame.bottom(), 12., 12.),
            (center.x, frame.top(), 26., 6.),
            (center.x, frame.bottom(), 26., 6.),
            (frame.left(), center.y, 6., 26.),
            (frame.right(), center.y, 6., 26.),
        ] {
            let handle = Bounds::centered_at(point(x, y), size(px(wide), px(high)));
            window.paint_quad(fill(handle, white()).corner_radii(px(wide.min(high) / 2.)));
        }
    }
}

fn follow(state: CropperState, hitbox: Hitbox, window: &mut Window) {
    let view = window.current_view();
    window.on_mouse_event({
        let (state, hitbox) = (state.clone(), hitbox.clone());
        move |event: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                return;
            }
            let steps = match event.delta {
                ScrollDelta::Lines(lines) => lines.y / 3.,
                ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 100.,
            };
            state.zoom_by(STEP.powf(steps));
            cx.stop_propagation();
            cx.notify(view);
        }
    });
    window.on_mouse_event({
        let (state, hitbox) = (state.clone(), hitbox.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                return;
            }
            let mut crop = state.0.borrow_mut();
            let area = crop.area();
            crop.grab = crop.held(event.position).map(|held| Grab { pointer: event.position, area, held });
            cx.notify(view);
        }
    });
    window.on_mouse_event({
        let state = state.clone();
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let mut crop = state.0.borrow_mut();
            if crop.grab.is_some() {
                crop.drag(event.position);
                cx.notify(view);
            } else if crop.aspect.is_none() && hitbox.is_hovered(window) {
                // The pointer's shape says what a press would take hold of.
                cx.notify(view);
            }
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && state.0.borrow_mut().grab.take().is_some() {
            cx.notify(view);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn near(found: Area, wanted: Area) {
        assert!(found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.001), "{found:?} not {wanted:?}");
    }

    #[test]
    fn a_fixed_shape_takes_as_much_as_it_can() {
        // 3:4 out of a wide picture: the whole height.
        near(framed((1600., 800.), 0.75, 1., (0.5, 0.5)), [0.3125, 0., 0.375, 1.]);
        // Out of a tall one: the whole width.
        near(framed((600., 1200.), 0.75, 1., (0.5, 0.5)), [0., 0.1667, 1., 0.6667]);
        // Closer, and pushed against the corner.
        near(framed((1600., 800.), 0.75, 2., (0., 9.)), [0., 0.5, 0.1875, 0.5]);
    }

    #[test]
    fn only_the_held_edges_move() {
        let corner = Held { right: true, bottom: true, ..Default::default() };
        near(resized([0.2, 0.2, 0.4, 0.4], corner, (0.1, 0.9)), [0.2, 0.2, 0.5, 0.8]);
        let left = Held { left: true, ..Default::default() };
        near(resized([0.2, 0.2, 0.4, 0.4], left, (0.9, 0.5)), [0.56, 0.2, 0.04, 0.4]);
        near(resized([0.2, 0.2, 0.4, 0.4], Held::default(), (0.9, -0.1)), [0.6, 0.1, 0.4, 0.4]);
    }
}
