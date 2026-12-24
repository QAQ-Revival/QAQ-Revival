//! The lens from the side: how much it sees, what it focuses on and how the background blurs.

use qaqr_ui::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, IntoElement)]
pub struct Lens {
    /// The vertical field of view in degrees. Nothing for the game's own.
    pub fov: Option<f64>,
    /// Depth of field is on.
    pub blur: bool,
    /// The distance in metres. Nothing follows the character.
    pub focus: Option<f64>,
    /// 0 to 10.
    pub far: f64,
}

/// What stands for the game's own field of view.
const GAME_FOV: f64 = 45.;
const HEIGHT: f32 = 132.;
/// The character stands this many metres away.
const CHARACTER: f64 = 5.;
/// The farthest focus distance.
const FAR: f64 = 200.;

/// Metres to a place between the camera and the horizon. Near distances take most of the room.
fn depth(metres: f64) -> f32 {
    ((metres.max(0.1) / 0.5).ln() / (FAR / 0.5).ln()).clamp(0.04, 0.97) as f32
}

impl RenderOnce for Lens {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let fov = motion_of("fov", self.fov.unwrap_or(GAME_FOV), window, cx);
        let focus = motion_of("focus", depth(self.focus.unwrap_or(CHARACTER)) as f64, window, cx);
        let own = self.fov.is_some();
        let picture = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let middle = bounds.center().y;
                let eye = point(bounds.left() + px(46.), middle);
                let right = bounds.right() - px(8.);
                let room = right - eye.x;
                let place = |depth: f32| eye.x + room * depth;
                let ground = bounds.bottom() - px(20.);
                let spread = (fov.to_radians() / 2.).tan() as f32 * 0.32;
                // What is seen, cut off at the frame.
                let half = room * spread;
                let color = if own { tokens.accent } else { tokens.fg3 };
                window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| {
                    let mut cone = PathBuilder::fill();
                    cone.move_to(eye);
                    cone.line_to(point(right, middle - half));
                    cone.line_to(point(right, middle + half));
                    cone.close();
                    if let Ok(path) = cone.build() {
                        let gradient = linear_gradient(
                            90.,
                            linear_color_stop(color.opacity(0.34), 0.),
                            linear_color_stop(color.opacity(0.06), 1.),
                        );
                        window.paint_path(path, gradient);
                    }
                    for side in [-1., 1.] {
                        let mut edge = PathBuilder::stroke(px(1.));
                        edge.move_to(eye);
                        edge.line_to(point(right, middle + half * side));
                        if let Ok(path) = edge.build() {
                            window.paint_path(path, color.opacity(0.55));
                        }
                    }
                });
                // The ground and three things on it, farther ones softer when the background blurs.
                window.paint_quad(fill(
                    Bounds::new(point(eye.x, ground), size(room, px(1.))),
                    tokens.line_strong,
                ));
                for (metres, height) in [(CHARACTER, 44.), (24., 56.), (90., 40.)] {
                    let x = place(depth(metres));
                    let character = metres == CHARACTER;
                    let behind = self.blur && depth(metres) > focus as f32 + 0.02;
                    let soft = if behind { self.far as f32 / 10. } else { 0. };
                    let ink = if character { tokens.fg2 } else { tokens.fg3 };
                    // Blur drawn as widening, fading layers.
                    let layers = if soft > 0. { 5 } else { 1 };
                    for layer in 0..layers {
                        let grow = px(layer as f32 * soft * 3.6);
                        let width = px(if character { 13. } else { 22. });
                        let body = Bounds::new(
                            point(x - width / 2. - grow, ground - px(height) - grow),
                            size(width + grow * 2., px(height) + grow),
                        );
                        let alpha = if layers == 1 { 0.9 } else { 0.62 / layers as f32 * (1.2 - soft * 0.5) };
                        let corner = if character { px(6.5) } else { px(3.) };
                        window.paint_quad(fill(body, ink.opacity(alpha)).corner_radii(corner + grow));
                    }
                }
                if self.blur {
                    let x = place(focus as f32);
                    let mut line = PathBuilder::stroke(px(1.5)).dash_array(&[px(4.), px(3.)]);
                    line.move_to(point(x, bounds.top() + px(10.)));
                    line.line_to(point(x, ground));
                    if let Ok(path) = line.build() {
                        window.paint_path(path, tokens.accent);
                    }
                }
                // The camera itself.
                let case = Bounds::centered_at(eye - point(px(17.), px(0.)), size(px(24.), px(18.)));
                window.paint_quad(fill(case, tokens.fg2).corner_radii(px(4.)));
                let barrel = Bounds::centered_at(eye - point(px(3.), px(0.)), size(px(6.), px(11.)));
                window.paint_quad(fill(barrel, tokens.fg2).corner_radii(px(1.5)));
            },
        )
        .size_full();
        div().h(px(HEIGHT)).w_full().rounded(radius::CARD).overflow_hidden().bg(tokens.field).child(picture)
    }
}

fn motion_of(name: &'static str, value: f64, window: &mut Window, cx: &mut App) -> f64 {
    f64::from(animate(SharedString::from(format!("lens-{name}")), value as f32, qaqr_ui::motion::QUICK, window, cx))
}
