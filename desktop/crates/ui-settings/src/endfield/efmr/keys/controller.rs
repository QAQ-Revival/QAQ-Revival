//! A controller, drawn. Buttons keep the place they have on an Xbox controller.

use qaqr_ui::{prelude::*, theme::mix};

/// The size of the drawing. Everything below is in its coordinates.
pub const WIDTH: f32 = 400.;
pub const HEIGHT: f32 = 268.;

/// Something on the controller that can be bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    /// By the name in `efmr-camera.ini`.
    Button(&'static str),
    Stick(&'static str),
}

#[derive(Clone, Copy)]
enum Shape {
    Disc(f32),
    /// Width, height and corner of a part of the cross, a shoulder button or a trigger.
    Plate(f32, f32, [f32; 4]),
}

struct Part {
    input: Input,
    /// The middle.
    at: (f32, f32),
    shape: Shape,
    mark: &'static str,
}

const fn part(input: Input, x: f32, y: f32, shape: Shape, mark: &'static str) -> Part {
    Part { input, at: (x, y), shape, mark }
}

const ARM: f32 = 21.;
const REACH: f32 = 20.;

/// The sticks come before their buttons: a press on the cap is the button, the ring around it the stick.
const PARTS: [Part; 16] = {
    use Input::*;
    use Shape::*;
    [
        part(Button("lt"), 98., 20., Plate(54., 28., [18., 12., 4., 6.]), "LT"),
        part(Button("rt"), 302., 20., Plate(54., 28., [12., 18., 6., 4.]), "RT"),
        part(Button("lb"), 96., 48., Plate(76., 18., [12., 6., 4., 8.]), "LB"),
        part(Button("rb"), 304., 48., Plate(76., 18., [6., 12., 8., 4.]), "RB"),
        part(Stick("left"), 112., 108., Disc(27.), ""),
        part(Button("l3"), 112., 108., Disc(17.), "LS"),
        part(Stick("right"), 244., 168., Disc(27.), ""),
        part(Button("r3"), 244., 168., Disc(17.), "RS"),
        part(Button("up"), 156., 168. - REACH, Plate(ARM, ARM + 1., [5., 5., 0., 0.]), "↑"),
        part(Button("down"), 156., 168. + REACH, Plate(ARM, ARM + 1., [0., 0., 5., 5.]), "↓"),
        part(Button("left"), 156. - REACH, 168., Plate(ARM + 1., ARM, [5., 0., 0., 5.]), "←"),
        part(Button("right"), 156. + REACH, 168., Plate(ARM + 1., ARM, [0., 5., 5., 0.]), "→"),
        part(Button("y"), 290., 82., Disc(12.5), "Y"),
        part(Button("x"), 264., 108., Disc(12.5), "X"),
        part(Button("b"), 316., 108., Disc(12.5), "B"),
        part(Button("a"), 290., 134., Disc(12.5), "A"),
    ]
};

/// How a button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub bound: bool,
    /// Its name beside the drawing is under the pointer.
    pub pointed: bool,
    /// Part of the chord that switches the camera.
    pub chord: bool,
}

type Pick = std::rc::Rc<dyn Fn(Input, &ClickEvent, &mut Window, &mut App)>;
type Point2 = std::rc::Rc<dyn Fn(Option<Input>, &mut Window, &mut App)>;

/// The drawing with its buttons.
#[derive(IntoElement)]
pub struct Controller {
    look: Box<dyn Fn(Input) -> Look>,
    scale: f32,
    on_pick: Option<Pick>,
    on_point: Option<Point2>,
}

impl Controller {
    pub fn new(look: impl Fn(Input) -> Look + 'static) -> Self {
        Self { look: Box::new(look), scale: 1., on_pick: None, on_point: None }
    }
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
    pub fn on_pick(mut self, handler: impl Fn(Input, &ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(std::rc::Rc::new(handler));
        self
    }
    /// The button under the pointer changed.
    pub fn on_point(mut self, handler: impl Fn(Option<Input>, &mut Window, &mut App) + 'static) -> Self {
        self.on_point = Some(std::rc::Rc::new(handler));
        self
    }
}

/// Curves of the left half from the top to the bottom, with their two control points; the right half mirrors them.
const OUTLINE: [[(f32, f32); 3]; 4] = [
    [(116., 50.), (92., 48.), (74., 60.)],
    [(50., 78.), (34., 134.), (24., 192.)],
    [(16., 238.), (40., 262.), (68., 244.)],
    [(96., 226.), (104., 206.), (138., 204.)],
];
const TOP: (f32, f32) = (150., 54.);

fn body(origin: Point<Pixels>, scale: f32, mut path: PathBuilder) -> PathBuilder {
    let at = |(x, y): (f32, f32)| origin + point(px(x * scale), px(y * scale));
    let mirrored = |(x, y): (f32, f32)| at((WIDTH - x, y));
    path.move_to(at(TOP));
    for [first, second, end] in OUTLINE {
        path.cubic_bezier_to(at(end), at(first), at(second));
    }
    let bottom = OUTLINE[OUTLINE.len() - 1][2];
    path.line_to(mirrored(bottom));
    // Back up the other side: the control points swap places.
    for index in (0..OUTLINE.len()).rev() {
        let [first, second, _] = OUTLINE[index];
        let end = if index == 0 { TOP } else { OUTLINE[index - 1][2] };
        path.cubic_bezier_to(mirrored(end), mirrored(second), mirrored(first));
    }
    path.close();
    path
}

/// Where a leader line meets an input, seen from the side its name stands on.
pub fn anchor(input: Input) -> (f32, f32) {
    let Some(part) = PARTS.iter().find(|part| part.input == input) else { return (WIDTH / 2., HEIGHT / 2.) };
    let half = match part.shape {
        Shape::Disc(radius) => radius,
        Shape::Plate(width, ..) => width / 2.,
    };
    let outward = if part.at.0 < WIDTH / 2. { -1. } else { 1. };
    (part.at.0 + outward * half, part.at.1)
}

impl RenderOnce for Controller {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let scale = self.scale;
        let long = move |length: f32| px(length * scale);
        let (fill, edge) = (tokens.surface3, tokens.line_strong);
        let well = tokens.sunken;
        let shade = mix(tokens.surface3, tokens.sunken, 0.45);
        let backdrop = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if let Ok(path) = body(bounds.origin, scale, PathBuilder::fill()).build() {
                    window.paint_path(
                        path,
                        linear_gradient(180., linear_color_stop(fill, 0.), linear_color_stop(shade, 1.)),
                    );
                }
                if let Ok(path) = body(bounds.origin, scale, PathBuilder::stroke(px(1.))).build() {
                    window.paint_path(path, edge);
                }
            },
        )
        .absolute()
        .size_full();
        let deco = |x: f32, y: f32, width: f32, height: f32, corner: f32| {
            div()
                .absolute()
                .left(long(x - width / 2.))
                .top(long(y - height / 2.))
                .w(long(width))
                .h(long(height))
                .rounded(long(corner))
                .bg(well.opacity(0.55))
        };
        let (on_pick, on_point) = (self.on_pick, self.on_point);
        let look = self.look;
        let parts = PARTS.iter().enumerate().map(|(index, part)| {
            let Look { bound, pointed, chord } = look(part.input);
            let stick = matches!(part.input, Input::Stick(_));
            let (width, height) = match part.shape {
                Shape::Disc(radius) => (radius * 2., radius * 2.),
                Shape::Plate(width, height, _) => (width, height),
            };
            let color = if pointed {
                tokens.accent_fg
            } else if bound {
                tokens.fg
            } else {
                tokens.fg3
            };
            let rest = if stick {
                well
            } else if bound {
                mix(tokens.surface3, tokens.fg, if tokens.dark { 0.16 } else { 0.1 })
            } else {
                tokens.surface2
            };
            let (pick, enter) = (on_pick.clone(), on_point.clone());
            let input = part.input;
            div()
                .id(("part", index))
                .absolute()
                .left(long(part.at.0 - width / 2.))
                .top(long(part.at.1 - height / 2.))
                .w(long(width))
                .h(long(height))
                .flex()
                .items_center()
                .justify_center()
                .map(|item| match part.shape {
                    Shape::Disc(_) => item.rounded_full(),
                    Shape::Plate(_, _, [top_left, top_right, bottom_right, bottom_left]) => item
                        .rounded_tl(long(top_left))
                        .rounded_tr(long(top_right))
                        .rounded_br(long(bottom_right))
                        .rounded_bl(long(bottom_left)),
                })
                .bg(if pointed { tokens.accent } else { rest })
                .border_1()
                .border_color(if chord {
                    tokens.accent
                } else if stick {
                    tokens.line_strong
                } else {
                    tokens.line
                })
                .text_size(text::TINY * scale.max(0.85))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(part.mark)
                .when(pick.is_some() || enter.is_some(), |item| item.occlude())
                .when_some(pick, |item, pick| {
                    item.cursor_pointer().on_click(move |event, window, cx| pick(input, event, window, cx))
                })
                .when_some(enter, |item, enter| {
                    item.on_hover(move |inside, window, cx| enter(inside.then_some(input), window, cx))
                })
        });
        div()
            .relative()
            .flex_none()
            .w(long(WIDTH))
            .h(long(HEIGHT))
            .child(backdrop)
            .child(deco(200., 78., 26., 26., 13.))
            .child(deco(178., 110., 14., 10., 5.))
            .child(deco(222., 110., 14., 10., 5.))
            .child(deco(156., 168., 66., 66., 33.))
            .child(deco(156., 168., ARM, ARM, 0.))
            .children(parts)
    }
}
