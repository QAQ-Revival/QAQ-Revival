//! The squad as four figures with the outlines they are going to have.

use std::rc::Rc;

use qaqr_ui::{label::tooltip, prelude::*, theme::from_hex};

/// The outline of one place in the squad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub color: Hsla,
    /// The value of the file, 0 to 1.
    pub width: f64,
    /// It differs from the one of the whole squad.
    pub own: bool,
}

const HEIGHT: f32 = 176.;
const FIGURE: f32 = 92.;
/// The width of the outline on a 1440p screen, which is what the stage stands for.
const PIXELS: f64 = 50.;

fn figure(origin: Point<Pixels>, mut path: PathBuilder) -> PathBuilder {
    let at = |x: f32, y: f32| origin + point(px(46. + (x - 46.) * 0.82), px(y));
    // Head and shoulders to the knees in one line, so that the outline runs around all of it.
    path.move_to(at(46., 12.));
    path.cubic_bezier_to(at(60., 28.), at(55., 12.), at(60., 19.));
    path.cubic_bezier_to(at(53., 43.), at(60., 35.), at(57., 40.));
    path.cubic_bezier_to(at(72., 58.), at(55., 50.), at(70., 48.));
    path.cubic_bezier_to(at(76., 104.), at(75., 72.), at(78., 90.));
    path.cubic_bezier_to(at(68., 104.), at(75., 109.), at(69., 109.));
    path.cubic_bezier_to(at(63., 76.), at(67., 92.), at(66., 84.));
    path.cubic_bezier_to(at(62., 168.), at(63., 100.), at(66., 136.));
    path.line_to(at(49., 168.));
    path.cubic_bezier_to(at(46., 118.), at(50., 146.), at(49., 130.));
    path.cubic_bezier_to(at(43., 168.), at(43., 130.), at(42., 146.));
    path.line_to(at(30., 168.));
    path.cubic_bezier_to(at(29., 76.), at(26., 136.), at(29., 100.));
    path.cubic_bezier_to(at(24., 104.), at(26., 84.), at(25., 92.));
    path.cubic_bezier_to(at(16., 104.), at(23., 109.), at(17., 109.));
    path.cubic_bezier_to(at(20., 58.), at(14., 90.), at(17., 72.));
    path.cubic_bezier_to(at(39., 43.), at(22., 48.), at(37., 50.));
    path.cubic_bezier_to(at(32., 28.), at(35., 40.), at(32., 35.));
    path.cubic_bezier_to(at(46., 12.), at(32., 19.), at(37., 12.));
    path.close();
    path
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The stage. Clicking a figure chooses its place, 1 to 4.
#[derive(IntoElement)]
pub struct Squad {
    outlines: [Option<Outline>; 4],
    selected: Option<usize>,
    on_pick: Option<Pick>,
}

impl Squad {
    /// No outline while the feature is off.
    pub fn new(outlines: [Option<Outline>; 4]) -> Self {
        Self { outlines, selected: None, on_pick: None }
    }
    pub fn selected(mut self, slot: Option<usize>) -> Self {
        self.selected = slot;
        self
    }
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Squad {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        // The scene is dark in both themes: most outlines are light.
        let (sky, ground) = (from_hex(0x39414d), from_hex(0x1a1e25));
        let cloth = from_hex(0x4d5664);
        div()
            .h(px(HEIGHT))
            .w_full()
            .px(px(12.))
            .flex()
            .justify_center()
            .gap(px(6.))
            .rounded(radius::CARD)
            .overflow_hidden()
            .bg(linear_gradient(180., linear_color_stop(sky, 0.), linear_color_stop(ground, 1.)))
            .children(self.outlines.into_iter().enumerate().map(|(index, outline)| {
                let slot = index + 1;
                let selected = self.selected == Some(slot);
                let pick = self.on_pick.clone();
                div()
                    .id(("slot", slot))
                    .relative()
                    .flex_1()
                    .max_w(px(150.))
                    .h_full()
                    .flex()
                    .justify_center()
                    .when(selected, |place| {
                        place.bg(linear_gradient(
                            0.,
                            linear_color_stop(tokens.accent.opacity(0.42), 0.),
                            linear_color_stop(tokens.accent.opacity(0.), 0.8),
                        ))
                    })
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                if let Some(outline) = outline {
                                    // Half of the line lies beneath the figure.
                                    let width = (outline.width * PIXELS).clamp(0.6, 44.) as f32 * 2.;
                                    let style = PathStyle::Stroke(
                                        StrokeOptions { line_width: width, line_join: LineJoin::Round, ..Default::default() },
                                    );
                                    if let Ok(path) = figure(bounds.origin, PathBuilder::default().with_style(style)).build() {
                                        window.paint_path(path, outline.color);
                                    }
                                }
                                if let Ok(path) = figure(bounds.origin, PathBuilder::fill()).build() {
                                    window.paint_path(path, cloth);
                                }
                            },
                        )
                        .w(px(FIGURE))
                        .h_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(8.))
                            .left(px(8.))
                            .child(Badge::new(slot.to_string()).on_image().tone(if outline.is_some_and(|outline| outline.own) {
                                Tone::Accent
                            } else {
                                Tone::Neutral
                            })),
                    )
                    .when_some(pick, |place, pick| {
                        place
                            .cursor_pointer()
                            .hover(|style| style.bg(gpui_kit::white().opacity(0.06)))
                            .tooltip(tooltip(t!("settings.efmr.options.slot", slot = slot)))
                            .on_click(move |_, window, cx| pick(slot, window, cx))
                    })
            }))
    }
}
