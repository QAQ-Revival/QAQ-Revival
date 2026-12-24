//! Where a model is looked at from.

use std::f32::consts::FRAC_PI_2;

use gpui_kit::{Bounds, Pixels, Point, Size};
use qaqr_core::api::graphics::View;

const ZOOM: std::ops::RangeInclusive<f32> = 0.1..=30.;
/// Radians a model turns per pixel of a drag.
const TURN: f32 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Projection {
    /// Keeps the proportions of small parts, however near they are.
    #[default]
    Orthographic,
    /// With the opening angle of the shorter side in degrees.
    Perspective(f32),
}

/// A camera around the center of what is framed. Coordinates are Z-up.
///
/// `pan` counts from the middle of the element to its edges, 1 to the right and to the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub view: View,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub projection: Projection,
}

/// The place of the pointer in an element as `pan` counts it.
pub fn place(position: Point<Pixels>, bounds: Bounds<Pixels>) -> [f32; 2] {
    let at = position - bounds.origin;
    [2. * (at.x / bounds.size.width) - 1., 1. - 2. * (at.y / bounds.size.height)]
}

impl Camera {
    /// Shows everything in the view.
    pub fn new(view: View) -> Self {
        Self { view, zoom: 1., pan: [0.; 2], projection: Projection::default() }
    }

    pub fn projection(mut self, projection: Projection) -> Self {
        self.projection = projection;
        self
    }

    /// Turns the model with a drag.
    pub fn orbit(&mut self, delta: Point<Pixels>) {
        self.view.yaw -= f32::from(delta.x) * TURN;
        self.view.pitch = (self.view.pitch + f32::from(delta.y) * TURN).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// Moves the model with a drag over an element of this size.
    pub fn drag(&mut self, delta: Point<Pixels>, size: Size<Pixels>) {
        self.pan[0] += 2. * (delta.x / size.width);
        self.pan[1] -= 2. * (delta.y / size.height);
    }

    /// Enlarges around a place, which stays where it is.
    pub fn zoom_at(&mut self, factor: f32, place: [f32; 2]) {
        let zoom = (self.zoom * factor).clamp(*ZOOM.start(), *ZOOM.end());
        for (pan, at) in self.pan.iter_mut().zip(place) {
            *pan = at + (*pan - at) * zoom / self.zoom;
        }
        self.zoom = zoom;
    }

    /// The camera on its way from here to another one, at 0 to 1.
    pub fn toward(&self, to: &Camera, at: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * at;
        // Sizes shrink and grow evenly to the eye when their ratio changes evenly.
        let scale = |from: f32, to: f32| if from > 0. && to > 0. { from * (to / from).powf(at) } else { mix(from, to) };
        // Take the shorter way around.
        let turn = (to.view.yaw - self.view.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        Self {
            view: View {
                center: [0, 1, 2].map(|axis| mix(self.view.center[axis], to.view.center[axis])),
                radius: self.view.radius.max(to.view.radius),
                width: scale(self.view.width.max(self.view.radius * 1e-3), to.view.width.max(to.view.radius * 1e-3)),
                height: scale(self.view.height.max(self.view.radius * 1e-3), to.view.height.max(to.view.radius * 1e-3)),
                yaw: self.view.yaw + turn * at,
                pitch: mix(self.view.pitch, to.view.pitch),
            },
            zoom: scale(self.zoom, to.zoom),
            pan: [0, 1].map(|axis| mix(self.pan[axis], to.pan[axis])),
            projection: to.projection,
        }
    }

    /// Factors from the camera's space to the element, and the distance of a perspective camera, 0
    /// for an orthographic one.
    pub(super) fn scale(&self, aspect: f32) -> ([f32; 2], f32) {
        let View { width, height, radius, .. } = self.view;
        let whole = 1.8 / height.max(width / aspect).max(radius * 0.4);
        let distance = match self.projection {
            Projection::Orthographic => 0.,
            Projection::Perspective(angle) => {
                let half = 1. / whole * aspect.min(1.);
                (half / (angle.clamp(1., 120.).to_radians() / 2.).tan()).max(radius * 1.4)
            }
        };
        let scale = whole * self.zoom;
        ([scale / aspect, scale], distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px, size};

    fn camera() -> Camera {
        Camera::new(View { center: [0.; 3], radius: 2., width: 1., height: 3., yaw: 0., pitch: 0. })
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(400.), px(200.)));
        let at = place(point(px(400.), px(100.)), bounds);
        assert_eq!(at, [0.5, 0.5]);
        let mut camera = camera();
        camera.zoom_at(2., at);
        assert_eq!((camera.zoom, camera.pan), (2., [-0.5, -0.5]));
        camera.zoom_at(0.5, at);
        assert_eq!((camera.zoom, camera.pan), (1., [0., 0.]));
        camera.zoom_at(1e6, [0.; 2]);
        assert_eq!(camera.zoom, 30.);
    }

    #[test]
    fn a_camera_turns_the_shorter_way() {
        let (from, mut to) = (camera(), camera());
        to.view.yaw = std::f32::consts::TAU + 0.2;
        assert!((from.toward(&to, 0.5).view.yaw - 0.1).abs() < 1e-5);
    }

    #[test]
    fn a_wide_model_fits_a_narrow_element() {
        let mut camera = camera();
        camera.view.width = 6.;
        let ([x, y], distance) = camera.scale(0.5);
        assert!((x * 6. - 1.8).abs() < 1e-5 && (y / x - 0.5).abs() < 1e-5 && distance == 0.);
    }
}
