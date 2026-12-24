//! The free camera's gamepad: the controller with what each button does beside it. A click on a button or on its
//! name changes it.

use std::rc::Rc;

use qaqr_core::{
    games::endfield::efmr_camera_pad::{CameraPad, PadField},
    view::efmr_keys::pad_button_name,
};
use qaqr_ui::{label::Key, prelude::*};

use super::controller::{self, Controller, Input, Look};

const ROW: f32 = 34.;
const GAP: f32 = 12.;
/// The names beside the controller, from the top, in groups that share a line to it.
const LEFT: [&[Input]; 4] = [
    &[Input::Button("lt")],
    &[Input::Button("lb")],
    &[Input::Stick("left"), Input::Button("l3")],
    &[Input::Button("up"), Input::Button("down"), Input::Button("left"), Input::Button("right")],
];
const RIGHT: [&[Input]; 4] = [
    &[Input::Button("rt")],
    &[Input::Button("rb")],
    &[Input::Button("y"), Input::Button("x"), Input::Button("b"), Input::Button("a")],
    &[Input::Stick("right"), Input::Button("r3")],
];
/// What stands between two groups. The two shoulder buttons belong together.
const GAPS: [f32; 4] = [0., 0., GAP, GAP];
const HEIGHT: f32 = 8. * ROW + 2. * GAP;

/// The action an input has.
pub fn action_of(pad: &CameraPad, input: Input) -> Option<PadField> {
    let (name, stick) = match input {
        Input::Button(name) => (name, false),
        Input::Stick(name) => (name, true),
    };
    PadField::ALL
        .into_iter()
        .find(|field| *field != PadField::PadChord && field.is_stick() == stick && pad.get(*field) == name)
}

/// What an action is called where the picture already says that this is the gamepad.
pub fn action_name(field: PadField) -> String {
    t!(format!("desktop.gamepad.actions.{}", field.name()))
}

pub fn input_name(input: Input) -> String {
    match input {
        Input::Button(button) => pad_button_name(button),
        Input::Stick(stick) => t!(format!("settings.efmrKeys.pad.{stick}")),
    }
}

type Pick = Rc<dyn Fn(Input, Point<Pixels>, &mut Window, &mut App)>;

/// The picture. `on_pick` is missing while nothing can be changed.
#[derive(IntoElement)]
pub struct Gamepad {
    pad: CameraPad,
    /// The chord switches the camera.
    chord: bool,
    on_pick: Option<Pick>,
}

impl Gamepad {
    pub fn new(pad: CameraPad) -> Self {
        Self { pad, chord: true, on_pick: None }
    }
    pub fn chord(mut self, on: bool) -> Self {
        self.chord = on;
        self
    }
    pub fn on_pick(mut self, handler: impl Fn(Input, Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// The middle of each group of a side, from the top.
fn middles(side: [&'static [Input]; 4]) -> impl Iterator<Item = (Input, f32)> {
    let mut top = 0.;
    side.into_iter().zip(GAPS).map(move |(group, gap)| {
        let start = top + gap;
        top = start + group.len() as f32 * ROW;
        // The line of the directions meets the cross, that of the letters the outermost one.
        let target = match group.len() {
            4 if matches!(group[0], Input::Button("up")) => Input::Button("left"),
            4 => Input::Button("b"),
            _ => group[0],
        };
        (target, (start + top) / 2.)
    })
}

impl RenderOnce for Gamepad {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        // Between the controller and the names.
        let (scale, margin) = if window.viewport_size().width >= px(1180.) { (1., 40.) } else { (0.74, 18.) };
        let pointed = window.use_keyed_state("gamepad-pointed", cx, |_, _| None::<Input>);
        let current = *pointed.read(cx);
        let chord: Vec<String> = if self.chord {
            self.pad.get(PadField::PadChord).split('+').map(str::to_owned).collect()
        } else {
            Vec::new()
        };
        let look = {
            let pad = self.pad.clone();
            move |input| Look {
                bound: action_of(&pad, input).is_some(),
                pointed: current == Some(input),
                chord: matches!(input, Input::Button(button) if chord.iter().any(|part| part == button)),
            }
        };
        let point_at = {
            let pointed = pointed.clone();
            move |input: Option<Input>, _: &mut Window, cx: &mut App| {
                pointed.update(cx, |pointed, cx| {
                    if *pointed != input {
                        *pointed = input;
                        cx.notify();
                    }
                })
            }
        };
        let point_at: Rc<dyn Fn(Option<Input>, &mut Window, &mut App)> = Rc::new(point_at);
        let mut picture = Controller::new(look).scale(scale).on_point({
            let point_at = point_at.clone();
            move |input, window, cx| point_at(input, window, cx)
        });
        if let Some(pick) = self.on_pick.clone() {
            picture = picture.on_pick(move |input, event, window, cx| pick(input, event.position(), window, cx));
        }

        let (line, strong) = (tokens.line_strong, tokens.accent);
        let lines = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let half = bounds.size.width / 2.;
                let width = px(controller::WIDTH * scale);
                let top = bounds.top() + (bounds.size.height - px(controller::HEIGHT * scale)) / 2.;
                for (side, groups) in [(-1., LEFT), (1., RIGHT)] {
                    let edge = bounds.left() + half + (width / 2. + px(margin)) * side;
                    for (target, y) in middles(groups) {
                        let (x, height) = controller::anchor(target);
                        let end = point(bounds.left() + half - width / 2. + px(x * scale), top + px(height * scale));
                        let start = point(edge, bounds.top() + px(y));
                        // Level at first, then straight to the button.
                        let level = (end.y - start.y).abs().min((end.x - start.x).abs());
                        let turn = point(end.x + level * side, start.y);
                        let lit = groups.iter().any(|group| {
                            current.is_some_and(|input| group.contains(&input))
                                && group.iter().any(|input| *input == target)
                        });
                        let color = if lit { strong } else { line };
                        let mut path = PathBuilder::stroke(px(1.));
                        path.move_to(start);
                        path.line_to(turn);
                        path.line_to(end);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                        let dot = Bounds::centered_at(end, size(px(5.), px(5.)));
                        window.paint_quad(fill(dot, color).corner_radii(px(2.5)));
                    }
                }
            },
        )
        .absolute()
        .size_full();

        let names = |side: [&'static [Input]; 4], left: bool| {
            let rows = side.into_iter().zip(GAPS).map(|(group, gap)| {
                div().pt(px(gap)).flex().flex_col().children(group.iter().map(|input| {
                    let input = *input;
                    let action = action_of(&self.pad, input);
                    let lit = current == Some(input);
                    let color = if lit {
                        tokens.accent_text
                    } else if action.is_some() {
                        tokens.fg
                    } else {
                        tokens.fg3
                    };
                    let name = action.map_or_else(|| t!("desktop.gamepad.unbound"), action_name);
                    let (pick, point_at) = (self.on_pick.clone(), point_at.clone());
                    div().h(px(ROW)).flex().items_center().when(left, |row| row.justify_end()).child(
                        div()
                            .id(SharedString::from(format!("{input:?}")))
                            .h(px(ROW - 4.))
                            .min_w_0()
                            .px(px(6.))
                            .flex()
                            .when(left, |name| name.flex_row_reverse())
                            .items_center()
                            .gap(px(8.))
                            .rounded(radius::CONTROL)
                            .text_size(text::BODY)
                            .text_color(color)
                            .when(lit, |name| name.bg(tokens.accent_soft))
                            .child(Key::new(match input {
                                Input::Button(button) => pad_button_name(button).replace("D-Pad ", ""),
                                Input::Stick(_) => input_name(input),
                            }))
                            .child(div().min_w_0().truncate().child(name))
                            .on_hover(move |inside, window, cx| point_at(inside.then_some(input), window, cx))
                            .when_some(pick, |name, pick| {
                                name.cursor_pointer()
                                    .on_click(move |event, window, cx| pick(input, event.position(), window, cx))
                            }),
                    )
                }))
            });
            div().flex_1().min_w_0().flex().flex_col().children(rows)
        };
        div()
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .child(names(LEFT, true))
            .child(div().flex_none().mx(px(margin)).child(picture))
            .child(names(RIGHT, false))
            .child(lines)
    }
}
