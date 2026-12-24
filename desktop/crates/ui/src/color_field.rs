//! Choosing a colour: a swatch that opens a picker, beside the colour as text.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use gpui_kit::{
    App, Bounds, DispatchPhase, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement,
    Styled, Window, base::TestSupportExt, black, canvas, div, linear_color_stop, linear_gradient,
    prelude::FluentBuilder, px, relative, white,
};
use qaqr_core::t;

use crate::{
    button::IconButton,
    field::{Handler, SETTLE, TextField},
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::Lucide,
    label::tooltip,
    overlay::popup::{Content, PopupTrigger},
    theme::{ThemeExt, contrast, height, parse_hex, radius, to_hex},
};

/// Hue, saturation and value, all from 0 to 1. The picker works in these, so that a colour keeps
/// its hue while it passes through grey or black.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

impl From<Hsla> for Hsv {
    fn from(color: Hsla) -> Self {
        let Rgba { r, g, b, .. } = color.into();
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let range = high - low;
        let h = if range <= f32::EPSILON {
            0.
        } else if high == r {
            ((g - b) / range).rem_euclid(6.) / 6.
        } else if high == g {
            ((b - r) / range + 2.) / 6.
        } else {
            ((r - g) / range + 4.) / 6.
        };
        Self { h, s: if high > 0. { range / high } else { 0. }, v: high }
    }
}

impl From<Hsv> for Hsla {
    fn from(Hsv { h, s, v }: Hsv) -> Self {
        let part = |shift: f32| {
            let place = (shift + h * 6.).rem_euclid(6.);
            v - v * s * place.min(4. - place).clamp(0., 1.)
        };
        Rgba { r: part(5.), g: part(3.), b: part(1.), a: 1. }.into()
    }
}

/// A colour. The swatch opens a picker, the field takes `#RRGGBB`.
#[derive(IntoElement)]
pub struct ColorField {
    id: ElementId,
    color: Option<Hsla>,
    swatches: Vec<Hsla>,
    plain: bool,
    disabled: bool,
    on_change: Option<Handler<Hsla>>,
    on_commit: Option<Handler<Hsla>>,
    on_clear: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl ColorField {
    pub fn new(id: impl Into<ElementId>, color: impl Into<Option<Hsla>>) -> Self {
        Self {
            id: id.into(),
            color: color.into(),
            swatches: Vec::new(),
            plain: false,
            disabled: false,
            on_change: None,
            on_commit: None,
            on_clear: None,
        }
    }
    /// Colours to choose with one click, above the picker.
    pub fn swatches(mut self, colors: impl IntoIterator<Item = Hsla>) -> Self {
        self.swatches = colors.into_iter().collect();
        self
    }
    /// Only the swatch, without the text beside it.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Called with every colour while dragging in the picker.
    pub fn on_change(mut self, handler: impl Fn(&Hsla, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Called once the user let go, clicked a swatch or finished typing.
    pub fn on_commit(mut self, handler: impl Fn(&Hsla, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }
    /// Shows a button that goes back to no colour of one's own.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Saturation to the right, value upwards.
    Plane,
    Hue,
}

#[derive(Default)]
struct Picker {
    /// The colour in the picker's own terms, with the hex text it was made from.
    present: Cell<Option<(Hsv, u32)>>,
    /// When the user last changed it.
    touched: Cell<Option<Instant>>,
    dragging: Cell<Option<Part>>,
    plane: Cell<Bounds<Pixels>>,
    hue: Cell<Bounds<Pixels>>,
    handlers: RefCell<(Option<Handler<Hsla>>, Option<Handler<Hsla>>)>,
}

fn number(color: Hsla) -> u32 {
    u32::from_str_radix(&to_hex(color)[1..], 16).unwrap_or(0)
}

impl Picker {
    /// The colour to show: the user's while the view still hands in an older one.
    fn show(&self, color: Hsla) -> Hsv {
        let given = number(color);
        let recent = |since: Instant| since.elapsed() < SETTLE;
        match self.present.get() {
            Some((present, made)) if made == given || self.touched.get().is_some_and(recent) => present,
            _ => {
                let mut present = Hsv::from(color);
                if present.s == 0.
                    && let Some((before, _)) = self.present.get()
                {
                    present.h = before.h;
                }
                self.present.set(Some((present, given)));
                present
            }
        }
    }

    fn choose(&self, present: Hsv, last: bool, window: &mut Window, cx: &mut App) {
        let color = Hsla::from(present);
        self.present.set(Some((present, number(color))));
        self.touched.set(Some(Instant::now()));
        let (change, commit) = self.handlers.borrow().clone();
        if let Some(handler) = change {
            handler(&color, window, cx);
        }
        if let Some(handler) = commit.filter(|_| last) {
            handler(&color, window, cx);
        }
        window.refresh();
    }

    fn drag(&self, at: Point<Pixels>, last: bool, window: &mut Window, cx: &mut App) {
        let (Some(part), Some((mut present, _))) = (self.dragging.get(), self.present.get()) else { return };
        let share = |at: Pixels, from: Pixels, length: Pixels| ((at - from) / length.max(px(1.))).clamp(0., 1.);
        match part {
            Part::Plane => {
                let bounds = self.plane.get();
                present.s = share(at.x, bounds.left(), bounds.size.width);
                present.v = 1. - share(at.y, bounds.top(), bounds.size.height);
            }
            Part::Hue => {
                let bounds = self.hue.get();
                // The end is red again; stopping short of it keeps the thumb where it was let go.
                present.h = share(at.x, bounds.left(), bounds.size.width).min(0.9999);
            }
        }
        self.choose(present, last, window, cx);
    }
}

/// A round thumb with the colour under it.
fn thumb(color: Hsla) -> gpui_kit::Div {
    div()
        .absolute()
        .size(px(16.))
        .ml(px(-8.))
        .mt(px(-8.))
        .rounded_full()
        .bg(color)
        .border_2()
        .border_color(white())
        .shadow(vec![gpui_kit::BoxShadow::new(px(0.), px(1.), black().opacity(0.4)).blur_radius(px(4.))])
}

fn draw(picker: &Rc<Picker>, id: &ElementId, color: Hsla, swatches: &[Hsla], window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let tokens = cx.tokens().clone();
    let present = picker.show(color);
    let shown = Hsla::from(present);
    let focus = focus_handle(&part(id, "plane"), window, cx);
    let measure = |target: fn(&Picker) -> &Cell<Bounds<Pixels>>| {
        let picker = picker.clone();
        canvas(move |bounds, _, _| target(&picker).set(bounds), |_, _, _, _| {}).absolute().inset_0()
    };
    let press = |part: Part| {
        let picker = picker.clone();
        move |event: &gpui_kit::MouseDownEvent, window: &mut Window, cx: &mut App| {
            picker.dragging.set(Some(part));
            picker.drag(event.position, false, window, cx);
        }
    };
    let follow = {
        let picker = picker.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moving = picker.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && moving.dragging.get().is_some() {
                        cx.stop_propagation();
                        moving.drag(event.position, false, window, cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && picker.dragging.get().is_some() {
                        picker.drag(event.position, true, window, cx);
                        picker.dragging.set(None);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    };
    let by_key = picker.clone();
    let pure = Hsla::from(Hsv { h: present.h, s: 1., v: 1. });
    let plane = div()
        .id("plane")
        .relative()
        .h(px(150.))
        .w_full()
        .rounded(radius::CONTROL)
        .cursor_crosshair()
        .control(&focus)
        .bg(linear_gradient(90., linear_color_stop(white(), 0.), linear_color_stop(pure, 1.)))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius::CONTROL)
                .bg(linear_gradient(180., linear_color_stop(black().opacity(0.), 0.), linear_color_stop(black(), 1.))),
        )
        .child(measure(|picker| &picker.plane))
        .child(thumb(shown).left(relative(present.s)).top(relative(1. - present.v)))
        .child(focus_ring(&focus, radius::CONTROL, &tokens))
        .on_mouse_down(MouseButton::Left, press(Part::Plane))
        .on_key_down(move |event, window, cx| {
            let mut next = present;
            let step = if event.keystroke.modifiers.shift { 0.1 } else { 0.02 };
            match event.keystroke.key.as_str() {
                "left" => next.s -= step,
                "right" => next.s += step,
                "up" => next.v += step,
                "down" => next.v -= step,
                _ => return,
            }
            (next.s, next.v) = (next.s.clamp(0., 1.), next.v.clamp(0., 1.));
            cx.stop_propagation();
            by_key.choose(next, true, window, cx);
        });
    let hue = div()
        .id("hue")
        .relative()
        .h(px(12.))
        .mx(px(8.))
        .cursor_pointer()
        .child(div().absolute().inset_0().flex().children((0..6).map(|index| {
            let at = |step: usize| Hsla::from(Hsv { h: step as f32 / 6., s: 1., v: 1. });
            div()
                .flex_1()
                .h_full()
                .when(index == 0, |part| part.rounded_l(px(6.)).ml(px(-6.)))
                .when(index == 5, |part| part.rounded_r(px(6.)).mr(px(-6.)))
                .bg(linear_gradient(90., linear_color_stop(at(index), 0.), linear_color_stop(at(index + 1), 1.)))
        })))
        .child(measure(|picker| &picker.hue))
        .child(thumb(pure).left(relative(present.h)).top(px(6.)))
        .on_mouse_down(MouseButton::Left, press(Part::Hue));
    let choices = (!swatches.is_empty()).then(|| {
        div().flex().flex_wrap().gap(px(7.)).children(swatches.iter().enumerate().map(|(index, swatch)| {
            let (picker, swatch) = (picker.clone(), *swatch);
            let chosen = number(swatch) == number(shown);
            div()
                .id(("swatch", index))
                .size(px(24.))
                .rounded_full()
                .cursor_pointer()
                .border_2()
                .border_color(if chosen { tokens.fg } else { gpui_kit::transparent_black() })
                .p(px(2.))
                .child(div().size_full().rounded_full().bg(swatch))
                .on_click(move |_, window, cx| picker.choose(swatch.into(), true, window, cx))
        }))
    });
    let typed = picker.clone();
    div()
        .w(px(248.))
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(choices)
        .child(plane)
        .child(hue)
        .child(hex_field(part(id, "typed"), shown).on_commit(move |text, window, cx| {
            if let Some(color) = parse_hex(text) {
                typed.choose(color.into(), true, window, cx);
            }
        }))
        .child(follow)
}

fn hex_field(id: ElementId, color: Hsla) -> TextField {
    TextField::new(id, to_hex(color).to_uppercase()).mono().normalize(|text| {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        parse_hex(&format!("#{digits}")).map(|color| to_hex(color).to_uppercase().into())
    })
}

impl RenderOnce for ColorField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let picker = window
            .use_keyed_state(part(&self.id, "picker"), cx, |_, _| Rc::<Picker>::default())
            .read(cx)
            .clone();
        *picker.handlers.borrow_mut() = (self.on_change, self.on_commit);
        let own = self.color.is_some();
        let color = self.color.unwrap_or(tokens.accent);
        let shown = Hsla::from(picker.show(color));
        let trigger = PopupTrigger::of(&self.id, window, cx);
        let (drawing, id, swatches) = (picker.clone(), self.id.clone(), self.swatches);
        trigger.content(Content::Panel {
            render: Rc::new(move |window, cx| draw(&drawing, &id, color, &swatches, window, cx).into_any_element()),
            focus: None,
        });
        let open = trigger.is_open();
        let place = trigger.measure();
        let label: SharedString = t!("desktop.colors.custom").into();
        // Against a surface of nearly the same colour the swatch needs a stronger edge.
        let edge = if contrast(shown, tokens.surface) < 1.4 { tokens.line_strong } else { tokens.line };
        let swatch = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(label.clone())
            .relative()
            .size(height::CONTROL)
            .flex_none()
            .p(px(4.))
            .rounded(radius::CONTROL)
            .bg(if open { tokens.control_press } else { tokens.control })
            .child(div().size_full().rounded(px(6.)).bg(shown).border_1().border_color(edge))
            .child(place)
            .child(focus_ring(&focus, radius::CONTROL, &tokens))
            .when(!self.disabled, |swatch| {
                swatch
                    .control(&focus)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.control_hover))
                    .when(!open, |swatch| swatch.tooltip(tooltip(label)))
                    .on_click(move |_, window, cx| trigger.toggle(window, cx))
            });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .when(self.disabled, |line| line.opacity(0.5))
            .child(swatch)
            .when(!self.plain, |line| {
                let picker = picker.clone();
                line.child(
                    hex_field(part(&self.id, "hex"), shown).width(px(104.)).disabled(self.disabled).on_commit(
                        move |text, window, cx| {
                            if let Some(color) = parse_hex(text) {
                                picker.choose(color.into(), true, window, cx);
                            }
                        },
                    ),
                )
            })
            .when_some(self.on_clear.filter(|_| own && !self.disabled), |line, clear| {
                line.child(
                    IconButton::new(part(&self.id, "clear"), Lucide::RotateCcw, t!("common.actions.restoreDefault"))
                        .small()
                        .on_click(move |_, window, cx| {
                            picker.touched.set(None);
                            clear(window, cx)
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_way_through_the_picker() {
        for text in ["#ff5d8f", "#4cb0ff", "#000000", "#ffffff", "#808080", "#12804f", "#ffff00", "#7f00ff"] {
            let color = parse_hex(text).unwrap();
            assert_eq!(to_hex(Hsv::from(color).into()), text);
        }
    }
}
