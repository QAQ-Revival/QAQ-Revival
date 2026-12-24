//! Zoom and position of a viewer.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui_kit::{App, Bounds, FocusHandle, Pixels, Point, point, px, size};

const CLOSEST: f32 = 16.;

/// What a viewer shows of its content. At 1 the whole content fits; `pan` moves its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    pub zoom: f32,
    pub pan: Point<Pixels>,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self { zoom: 1., pan: Point::default() }
    }
}

impl ViewTransform {
    pub fn is_fitted(&self) -> bool {
        (self.zoom - 1.).abs() < 0.001 && self.pan == Point::default()
    }

    /// Where content that fills `bounds` when fitted is drawn.
    pub fn apply(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let drawn = size(bounds.size.width * self.zoom, bounds.size.height * self.zoom);
        Bounds::centered_at(bounds.center() + self.pan, drawn)
    }
}

pub(super) struct Grab {
    pub pointer: Point<Pixels>,
    pub pan: Point<Pixels>,
    pub moved: bool,
}

pub(super) struct View {
    pub focus: FocusHandle,
    pub shown: ViewTransform,
    pub target: ViewTransform,
    /// The wheel zooms.
    pub active: bool,
    pub frame: Frame,
    pub grab: Option<Grab>,
    /// Where the line between two compared pictures is, from 0 to 1.
    pub split: f32,
    pub splitting: bool,
    pub stepped: Option<Instant>,
}

/// The area content is looked at through.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub bounds: Bounds<Pixels>,
    /// The part of the bounds the content covers when fitted.
    pub covered: (f32, f32),
}

/// The zoom of a [`Viewer`](super::Viewer). The page keeps it; copies share one state.
#[derive(Clone)]
pub struct ViewerState(pub(super) Rc<RefCell<View>>);

impl ViewerState {
    pub fn new(cx: &mut App) -> Self {
        Self(Rc::new(RefCell::new(View {
            focus: cx.focus_handle().tab_stop(true),
            shown: ViewTransform::default(),
            target: ViewTransform::default(),
            active: false,
            frame: Frame { bounds: Bounds::default(), covered: (1., 1.) },
            grab: None,
            split: 0.5,
            splitting: false,
            stepped: None,
        })))
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.0.borrow().focus.clone()
    }

    pub fn transform(&self) -> ViewTransform {
        self.0.borrow().shown
    }

    /// Shows everything again, at once. Call it when something else is shown.
    pub fn reset(&self) {
        let mut view = self.0.borrow_mut();
        view.shown = ViewTransform::default();
        view.target = view.shown;
        view.stepped = None;
    }

    /// Glides back until everything can be seen.
    pub fn fit(&self) {
        self.0.borrow_mut().target = ViewTransform::default();
    }

    /// Zooms by a factor around the middle.
    pub fn zoom_by(&self, factor: f32) {
        let mut view = self.0.borrow_mut();
        let center = view.frame.bounds.center();
        view.target = view.frame.zoomed(view.target, factor, center);
    }
}

impl Frame {
    /// Zooms so that what is under `pointer` stays there.
    pub fn zoomed(&self, from: ViewTransform, factor: f32, pointer: Point<Pixels>) -> ViewTransform {
        let zoom = (from.zoom * factor).clamp(1., CLOSEST);
        let away = pointer - self.bounds.center();
        let scale = zoom / from.zoom;
        let pan = point(away.x - (away.x - from.pan.x) * scale, away.y - (away.y - from.pan.y) * scale);
        ViewTransform { zoom, pan: self.within(zoom, pan) }
    }

    /// Keeps the content from being moved away from the edges it reaches.
    pub fn within(&self, zoom: f32, pan: Point<Pixels>) -> Point<Pixels> {
        let room = |length: Pixels, covered: f32| ((length * covered * zoom - length) / 2.).max(px(0.));
        let (across, along) =
            (room(self.bounds.size.width, self.covered.0), room(self.bounds.size.height, self.covered.1));
        point(pan.x.clamp(-across, across), pan.y.clamp(-along, along))
    }
}

impl View {
    /// Moves towards the target. Returns whether it is still moving.
    pub fn step(&mut self) -> bool {
        if self.shown == self.target {
            self.stepped = None;
            return false;
        }
        let now = Instant::now();
        let elapsed = self.stepped.replace(now).map_or(1. / 120., |last| (now - last).as_secs_f32()).min(0.05);
        let part = 1. - (-elapsed * 20.).exp();
        let near = |a: f32, b: f32| a + (b - a) * part;
        self.shown.zoom = near(self.shown.zoom, self.target.zoom);
        self.shown.pan = point(
            px(near(self.shown.pan.x.into(), self.target.pan.x.into())),
            px(near(self.shown.pan.y.into(), self.target.pan.y.into())),
        );
        let left = self.target.pan - self.shown.pan;
        if (self.shown.zoom - self.target.zoom).abs() < 0.002 && left.magnitude() < 0.3 {
            self.shown = self.target;
            self.stepped = None;
            return false;
        }
        true
    }
}

/// The size of a picture drawn whole into bounds, as a part of them.
pub(super) fn covered(picture: (f32, f32), bounds: Bounds<Pixels>) -> (f32, f32) {
    let (width, height) = (f32::from(bounds.size.width).max(1.), f32::from(bounds.size.height).max(1.));
    let scale = (width / picture.0.max(1.)).min(height / picture.1.max(1.));
    (picture.0 * scale / width, picture.1 * scale / height)
}

/// Where content of this shape is drawn, a little inside of its edges so that nothing beneath it
/// shows beside them.
pub(super) fn content_bounds(content: (f32, f32), view: ViewTransform, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let (across, along) = covered(content, bounds);
    let whole = view.apply(bounds);
    Bounds::centered_at(whole.center(), size(whole.size.width * across, whole.size.height * along)).inset(px(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_under_the_pointer_stays() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(400.), px(200.)));
        let frame = Frame { bounds, covered: (1., 1.) };
        let pointer = point(px(200.), px(100.));
        let view = frame.zoomed(ViewTransform::default(), 2., pointer);
        // The pointer was a quarter from the left and from the top.
        let drawn = view.apply(bounds);
        assert_eq!(drawn.origin + point(drawn.size.width * 0.25, drawn.size.height * 0.25), pointer);
        // Zooming out again ends with everything in view.
        assert!(frame.zoomed(view, 0.1, pointer).is_fitted());
    }

    #[test]
    fn the_ground_ends_inside_the_content() {
        let bounds = Bounds::new(point(px(10.), px(0.)), size(px(400.), px(200.)));
        let view = ViewTransform { zoom: 2., pan: point(px(5.), px(0.)) };
        // 50 wide and 200 high when fitted, twice that when zoomed.
        let ground = content_bounds((100., 400.), view, bounds);
        assert_eq!(ground, Bounds::new(point(px(166.), px(-99.)), size(px(98.), px(398.))));
    }

    #[test]
    fn a_narrow_picture_stays_in_the_middle() {
        let bounds = Bounds::new(Point::default(), size(px(400.), px(200.)));
        let covered = covered((100., 200.), bounds);
        assert_eq!(covered, (0.25, 1.));
        let frame = Frame { bounds, covered };
        assert_eq!(frame.within(2., point(px(90.), px(500.))), point(px(0.), px(100.)));
    }
}
