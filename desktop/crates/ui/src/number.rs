//! Numbers: a slider, a field with step buttons, and both together.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt, black, canvas, div, prelude::FluentBuilder, px, relative, white,
};

use crate::{
    field::{Handler, SETTLE, TextField},
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::{Lucide, icon},
    theme::{ThemeExt, height, text},
};

type Format = Rc<dyn Fn(f64) -> SharedString>;

/// What a number may be and how it is written.
#[derive(Clone)]
struct Scale {
    min: f64,
    max: f64,
    step: f64,
    decimals: Option<usize>,
}

impl Default for Scale {
    fn default() -> Self {
        Self { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 1., decimals: None }
    }
}

impl Scale {
    fn decimals(&self) -> usize {
        self.decimals.unwrap_or_else(|| {
            (0..6).find(|digits| (self.step * 10f64.powi(*digits)).fract().abs() < 1e-6).unwrap_or(6) as usize
        })
    }
    /// The nearest allowed number, counted in steps from the lower end.
    fn snap(&self, value: f64) -> f64 {
        let base = if self.min.is_finite() { self.min } else { 0. };
        let stepped = if self.step > 0. { base + ((value - base) / self.step).round() * self.step } else { value };
        self.clamp(stepped)
    }
    /// Within the range and without the noise of binary fractions.
    fn clamp(&self, value: f64) -> f64 {
        let digits = 10f64.powi(self.decimals().max(4) as i32);
        ((value.clamp(self.min, self.max)) * digits).round() / digits
    }
    fn fraction(&self, value: f64) -> f32 {
        if self.max > self.min { ((value - self.min) / (self.max - self.min)).clamp(0., 1.) as f32 } else { 0. }
    }
    fn write(&self, value: f64) -> SharedString {
        let text = format!("{value:.*}", self.decimals());
        // A typed value may be finer than the step.
        if (text.parse::<f64>().unwrap_or(value) - value).abs() > 1e-6 { value.to_string().into() } else { text.into() }
    }
    fn read(&self, text: &str) -> Option<f64> {
        let text = text.trim().replace(',', ".");
        text.parse::<f64>().ok().filter(|value| value.is_finite()).map(|value| self.clamp(value))
    }
}

/// How wide a field has to be for every number of its range, with unit and buttons.
fn fitting_width(scale: &Scale, value: f64, unit: Option<&SharedString>) -> Pixels {
    let digits = [scale.min, scale.max, value]
        .into_iter()
        .filter(|value| value.is_finite())
        .map(|value| scale.write(value).chars().count())
        .max()
        .unwrap_or(4);
    let unit = unit.map_or(0., |unit| 4. + unit.chars().map(|c| if c.is_ascii() { 7. } else { 12.5 }).sum::<f32>());
    px(56. + digits as f32 * 8. + unit).max(px(92.))
}

/// A number to type, with buttons and arrow keys that change it by a step.
#[derive(IntoElement)]
pub struct NumberField {
    id: ElementId,
    value: f64,
    scale: Scale,
    unit: Option<SharedString>,
    width: Option<Pixels>,
    disabled: bool,
    error: Option<SharedString>,
    on_change: Option<Handler<f64>>,
    on_commit: Option<Handler<f64>>,
}

impl NumberField {
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            scale: Scale::default(),
            unit: None,
            width: None,
            disabled: false,
            error: None,
            on_change: None,
            on_commit: None,
        }
    }
    pub fn range(mut self, min: f64, max: f64) -> Self {
        (self.scale.min, self.scale.max) = (min, max);
        self
    }
    /// How far a button or an arrow key goes. A typed number need not be a multiple of it.
    pub fn step(mut self, step: f64) -> Self {
        self.scale.step = step;
        self
    }
    /// How many digits stand after the point, otherwise as many as the step has.
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.scale.decimals = Some(decimals);
        self
    }
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }
    /// Without a width the field has room for the longest number of its range and the unit.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }
    /// Called with every sensible number while it is typed or stepped.
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Called with the number the user settled on: after a step, Enter, or leaving the field.
    pub fn on_commit(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NumberField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let scale = self.scale;
        let written = scale.write(self.value);
        let width = self.width.unwrap_or_else(|| fitting_width(&scale, self.value, self.unit.as_ref()));
        let kept = TextField::kept(&self.id, &written, window, cx);
        let state = kept.read(cx).state.clone();
        let present = scale.read(&state.read(cx).value()).unwrap_or(self.value);
        let (change, commit) = (self.on_change, self.on_commit);
        let step: Rc<dyn Fn(f64, &mut Window, &mut App)> = {
            let (scale, state, change, commit) = (scale.clone(), state.clone(), change.clone(), commit.clone());
            let kept = kept.clone();
            Rc::new(move |steps, window, cx| {
                let current = scale.read(&state.read(cx).value()).unwrap_or(0.);
                let next = scale.clamp(current + steps * scale.step);
                if next == current {
                    return;
                }
                kept.update(cx, |kept, cx| kept.put(scale.write(next), window, cx));
                for handler in [&change, &commit].into_iter().flatten() {
                    handler(&next, window, cx);
                }
            })
        };
        let arrow = |id: &'static str, name: Lucide, steps: f64, possible: bool| {
            let step = step.clone();
            div()
                .id(id)
                .w(px(22.))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, px(12.), if possible { tokens.fg2 } else { tokens.fg3.opacity(0.4) }))
                .when(possible && !self.disabled, |arrow| {
                    arrow
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.control_hover))
                        .active(|style| style.bg(tokens.control_press))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| step(steps, window, cx))
                })
        };
        let arrows = div()
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .overflow_hidden()
            .rounded(px(6.))
            .child(arrow("more", Lucide::ChevronUp, 1., present < scale.max))
            .child(arrow("less", Lucide::ChevronDown, -1., present > scale.min));
        let by_key = step.clone();
        let normalize = scale.clone();
        let typed = scale.clone();
        let settled = scale.clone();
        div()
            .id(part(&self.id, "number"))
            .flex_none()
            .w(width)
            .on_key_down(move |event, window, cx| {
                let steps = match event.keystroke.key.as_str() {
                    "up" => 1.,
                    "down" => -1.,
                    "pageup" => 10.,
                    "pagedown" => -10.,
                    _ => return,
                };
                cx.stop_propagation();
                by_key(steps, window, cx);
            })
            .child(
                TextField::new(self.id, written)
                    .on(&kept)
                    .disabled(self.disabled)
                    .error(self.error)
                    .normalize(move |text| normalize.read(text).map(|value| normalize.write(value)))
                    .when_some(change, |field, handler| {
                        field.on_change(move |text, window, cx| {
                            if let Some(value) = typed.read(text) {
                                handler(&value, window, cx);
                            }
                        })
                    })
                    .when_some(commit, |field, handler| {
                        field.on_commit(move |text, window, cx| {
                            if let Some(value) = settled.read(text) {
                                handler(&value, window, cx);
                            }
                        })
                    })
                    .suffix(
                        div()
                            .h_full()
                            .py(px(3.))
                            .mr(px(-8.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(4.))
                            .children(self.unit.map(|unit| {
                                div().text_size(text::SMALL).text_color(tokens.fg3).whitespace_nowrap().child(unit)
                            }))
                            .child(arrows),
                    ),
            )
    }
}

#[derive(Default)]
struct Grip {
    bounds: Cell<Bounds<Pixels>>,
    dragging: Cell<bool>,
    /// What the user chose and the view has not handed back yet.
    chosen: Cell<Option<(f64, Instant)>>,
}

#[derive(Clone)]
struct SliderHandlers {
    change: Option<Handler<f64>>,
    commit: Option<Handler<f64>>,
}

struct SliderState {
    grip: Rc<Grip>,
    handlers: Rc<RefCell<Option<SliderHandlers>>>,
}

impl SliderState {
    fn wake_later(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

/// A number chosen by dragging. It fills the width it is given.
///
/// `on_change` reports every step while dragging, `on_commit` the value the user let go of. The
/// slider goes on showing that value until the view hands it in, so an older answer that arrives
/// late does not make it jump.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    scale: Scale,
    unit: Option<SharedString>,
    format: Option<Format>,
    marks: Vec<f64>,
    field: bool,
    plain: bool,
    disabled: bool,
    invalid: Option<SharedString>,
    on_change: Option<Handler<f64>>,
    on_commit: Option<Handler<f64>>,
}

impl Slider {
    /// The range is 0 to 1 unless [`range`](Self::range) says otherwise.
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            scale: Scale { min: 0., max: 1., step: 0.01, decimals: None },
            unit: None,
            format: None,
            marks: Vec::new(),
            field: false,
            plain: false,
            disabled: false,
            invalid: None,
            on_change: None,
            on_commit: None,
        }
    }
    pub fn range(mut self, min: f64, max: f64) -> Self {
        (self.scale.min, self.scale.max) = (min, max);
        self
    }
    pub fn step(mut self, step: f64) -> Self {
        self.scale.step = step;
        self
    }
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.scale.decimals = Some(decimals);
        self
    }
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }
    /// Writes the value in its own way, such as `0.5` as `50 %`.
    pub fn format<S: Into<SharedString>>(mut self, format: impl Fn(f64) -> S + 'static) -> Self {
        self.format = Some(Rc::new(move |value| format(value).into()));
        self
    }
    /// Values worth finding again, such as the default. The slider holds on to them a little.
    pub fn marks(mut self, marks: impl IntoIterator<Item = f64>) -> Self {
        self.marks = marks.into_iter().collect();
        self
    }
    /// Puts a field beside the slider, to type the value.
    pub fn field(mut self) -> Self {
        self.field = true;
        self
    }
    /// Leaves out the value at the right.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Why the present value does not work.
    pub fn invalid(mut self, text: Option<SharedString>) -> Self {
        self.invalid = text;
        self
    }
    /// Called while dragging, with every step.
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Called once the user let go, pressed a key, or finished typing.
    pub fn on_commit(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }
}

const THUMB: Pixels = px(16.);

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let state = window.use_keyed_state(part(&self.id, "grip"), cx, |_, _| SliderState {
            grip: Rc::default(),
            handlers: Rc::default(),
        });
        let grip = state.read(cx).grip.clone();
        let handlers = SliderHandlers { change: self.on_change.clone(), commit: self.on_commit.clone() };
        *state.read(cx).handlers.borrow_mut() = Some(handlers.clone());
        let scale = self.scale.clone();
        let value = match grip.chosen.get() {
            Some((chosen, _)) if grip.dragging.get() => chosen,
            Some((chosen, since)) if chosen != self.value && since.elapsed() < SETTLE => chosen,
            _ => {
                grip.chosen.set(None);
                self.value
            }
        };
        let fraction = scale.fraction(value);
        let marks = self.marks.clone();

        // The value under the pointer, drawn to a mark that is close.
        let at = {
            let (grip, scale) = (grip.clone(), scale.clone());
            move |x: Pixels| {
                let bounds = grip.bounds.get();
                let room = (bounds.size.width - THUMB).max(px(1.));
                let fraction = f64::from(((x - bounds.left() - THUMB / 2.) / room).clamp(0., 1.));
                let raw = scale.min + fraction * (scale.max - scale.min);
                let near = (scale.max - scale.min) * 0.015;
                match marks.iter().find(|mark| (raw - **mark).abs() <= near) {
                    Some(mark) => *mark,
                    None => scale.snap(raw),
                }
            }
        };
        let choose = {
            let (grip, state) = (grip.clone(), state.clone());
            Rc::new(move |next: f64, last: bool, window: &mut Window, cx: &mut App| {
                let before = grip.chosen.replace(Some((next, Instant::now()))).map(|(value, _)| value);
                let handlers = state.read(cx).handlers.borrow().clone();
                let Some(handlers) = handlers else { return };
                if before != Some(next)
                    && let Some(handler) = &handlers.change
                {
                    handler(&next, window, cx);
                }
                if last {
                    if let Some(handler) = &handlers.commit {
                        handler(&next, window, cx);
                    }
                    state.update(cx, |state, cx| state.wake_later(cx));
                }
                state.update(cx, |_, cx| cx.notify());
            })
        };
        let pressed = {
            let (at, choose, grip) = (at.clone(), choose.clone(), grip.clone());
            move |x: Pixels, window: &mut Window, cx: &mut App| {
                grip.dragging.set(true);
                grip.chosen.set(None);
                choose(at(x), false, window, cx);
            }
        };
        let follow = {
            let (at, choose, grip) = (at, choose.clone(), grip.clone());
            canvas(
                {
                    let grip = grip.clone();
                    move |bounds, _, _| grip.bounds.set(bounds)
                },
                move |_, _, window, _| {
                    window.on_mouse_event({
                        let (at, choose, grip) = (at.clone(), choose.clone(), grip.clone());
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && grip.dragging.get() {
                                cx.stop_propagation();
                                choose(at(event.position.x), false, window, cx);
                            }
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && grip.dragging.get() {
                            grip.dragging.set(false);
                            choose(at(event.position.x), true, window, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        };
        let by_key = {
            let (scale, choose) = (scale.clone(), choose.clone());
            move |key: &str, window: &mut Window, cx: &mut App| {
                let next = match key {
                    "left" | "down" => value - scale.step,
                    "right" | "up" => value + scale.step,
                    "pagedown" => value - scale.step * 10.,
                    "pageup" => value + scale.step * 10.,
                    "home" => scale.min,
                    "end" => scale.max,
                    _ => return false,
                };
                choose(scale.snap(next), true, window, cx);
                true
            }
        };
        let invalid = self.invalid.is_some();
        let color = match (self.disabled, invalid) {
            (true, _) => tokens.fg3,
            (_, true) => tokens.danger,
            _ => tokens.accent,
        };
        let rail = |from: f32, to: f32, color| {
            div()
                .absolute()
                .top(px(12.))
                .h(px(4.))
                .left(relative(from))
                .w(relative(to - from))
                .rounded_full()
                .bg(color)
        };
        let track = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Slider)
            .aria_numeric_value(value)
            .aria_min_numeric_value(scale.min)
            .aria_max_numeric_value(scale.max)
            .relative()
            .min_w(px(80.))
            .flex_1()
            .h(px(28.))
            .when(!self.disabled, |track| {
                track
                    .control(&focus)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| pressed(event.position.x, window, cx))
                    .on_key_down(move |event, window, cx| {
                        if by_key(&event.keystroke.key, window, cx) {
                            cx.stop_propagation();
                        }
                    })
            })
            .child(rail(0., 1., tokens.control_press))
            .child(rail(0., fraction, color))
            .child(
                // Moves the thumb so that it stays inside the track at both ends.
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right(THUMB)
                    .children(self.marks.iter().map(|mark| {
                        let place = scale.fraction(*mark);
                        div()
                            .absolute()
                            .top(px(11.))
                            .left(relative(place))
                            .ml(THUMB / 2. - px(1.))
                            .w(px(2.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(if place <= fraction { white().opacity(0.8) } else { tokens.fg3 })
                    }))
                    .child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .left(relative(fraction))
                            .size(THUMB)
                            .rounded_full()
                            .bg(if self.disabled { tokens.surface3 } else { white() })
                            .border_2()
                            .border_color(color)
                            .shadow(vec![
                                gpui_kit::BoxShadow::new(px(0.), px(1.), black().opacity(0.3)).blur_radius(px(4.)),
                            ])
                            // Around the border, which has the colour of the ring.
                            .child(
                                div().absolute().inset(px(-4.)).child(focus_ring(&focus, px(99.), &tokens)),
                            ),
                    ),
            )
            .child(follow);
        let shown = match (&self.format, &self.unit) {
            (Some(format), _) => format(value),
            (None, Some(unit)) => format!("{} {unit}", scale.write(value)).into(),
            (None, None) => scale.write(value),
        };
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .min_h(if self.field { height::CONTROL } else { px(28.) })
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(track)
                    .map(|line| {
                        if self.field {
                            let choose = choose.clone();
                            line.child(
                                NumberField { scale: scale.clone(), unit: self.unit, ..NumberField::new(part(&self.id, "typed"), value) }
                                    .disabled(self.disabled)
                                    .on_commit(move |value, window, cx| choose(*value, true, window, cx)),
                            )
                        } else if self.plain {
                            line
                        } else {
                            line.child(
                                div()
                                    .flex_none()
                                    .min_w(px(44.))
                                    .text_right()
                                    .text_size(text::SMALL)
                                    .text_color(if self.disabled { tokens.fg3 } else { tokens.fg2 })
                                    .whitespace_nowrap()
                                    .child(shown),
                            )
                        }
                    }),
            )
            .children(crate::field::remark(self.invalid, None, &tokens))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_count_from_the_lower_end_without_binary_noise() {
        let scale = Scale { min: 0.1, max: 1., step: 0.2, decimals: None };
        assert_eq!(scale.snap(0.38), 0.3);
        assert_eq!(scale.snap(5.), 1.);
        assert_eq!(scale.write(0.3), "0.3");
        assert_eq!(scale.write(0.35), "0.35");
        assert_eq!(scale.read(" 0,5 "), Some(0.5));
        assert_eq!(scale.read("abc"), None);
        assert_eq!(Scale::default().decimals(), 0);
        assert_eq!(Scale { step: 0.05, ..Default::default() }.decimals(), 2);
    }
}
