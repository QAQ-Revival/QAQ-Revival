//! What a page says about its state: progress, placeholders, notices, empty places.

use std::{rc::Rc, time::Duration};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, PathBuilder, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    canvas, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, relative,
};
use qaqr_core::t;

use crate::{
    button::Button,
    icon::{Lucide, icon},
    label::Tone,
    motion::{self, animate},
    theme::{ThemeExt, radius, text},
};

/// How much of something is done, as a line. Without a fraction it only shows that work goes on.
#[derive(IntoElement)]
pub struct ProgressBar {
    id: ElementId,
    fraction: Option<f32>,
    tone: Tone,
    height: Pixels,
}

impl ProgressBar {
    /// `fraction` goes from 0 to 1, `None` when it is not known.
    pub fn new(fraction: impl Into<Option<f32>>) -> Self {
        Self { id: "progress".into(), fraction: fraction.into(), tone: Tone::Accent, height: px(5.) }
    }
    /// Tells several bars below the same parent apart.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn thin(mut self) -> Self {
        self.height = px(3.);
        self
    }
}

fn fill_of(tone: Tone, cx: &App) -> Hsla {
    let tokens = cx.tokens();
    if tone == Tone::Accent { tokens.accent } else { tone.color(tokens) }
}

impl RenderOnce for ProgressBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = fill_of(self.tone, cx);
        let track = div()
            .id(self.id.clone())
            .role(Role::ProgressIndicator)
            .relative()
            .w_full()
            .h(self.height)
            .flex_none()
            .overflow_hidden()
            .rounded_full()
            .bg(cx.tokens().control_hover);
        match self.fraction {
            Some(fraction) => {
                let fraction = fraction.clamp(0., 1.);
                let shown = animate(crate::focus::part(&self.id, "fill"), fraction, motion::NORMAL, window, cx);
                track
                    .aria_numeric_value(f64::from(fraction))
                    .child(div().h_full().w(relative(shown)).rounded_full().bg(color))
            }
            None => track.child(
                div().absolute().top_0().h_full().w(relative(0.36)).rounded_full().bg(color).with_animation(
                    "run",
                    Animation::new(Duration::from_millis(1300)).repeat(),
                    |bar, progress| bar.left(relative(-0.36 + 1.36 * motion::ease_in_out(progress))),
                ),
            ),
        }
    }
}

/// Progress as a ring, for a small place.
#[derive(IntoElement)]
pub struct ProgressRing {
    fraction: f32,
    size: Pixels,
    tone: Tone,
}

impl ProgressRing {
    pub fn new(fraction: f32) -> Self {
        Self { fraction, size: px(18.), tone: Tone::Accent }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

impl RenderOnce for ProgressRing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (track, color) = (cx.tokens().control_press, fill_of(self.tone, cx));
        let fraction = self.fraction.clamp(0., 1.);
        let width = (self.size * 0.14).max(px(2.));
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let center = bounds.center();
                let radius = (bounds.size.width - width) / 2.;
                let mut arc = |part: f32, color: Hsla| {
                    if part <= 0. {
                        return;
                    }
                    let mut path = PathBuilder::stroke(width);
                    let steps = (part * 48.).ceil().max(2.) as usize;
                    for step in 0..=steps {
                        let angle = std::f32::consts::TAU * (part * step as f32 / steps as f32 - 0.25);
                        let at = point(center.x + radius * angle.cos(), center.y + radius * angle.sin());
                        if step == 0 { path.move_to(at) } else { path.line_to(at) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                };
                arc(1., track);
                arc(fraction, color);
            },
        )
        .size(self.size)
        .flex_none()
    }
}

/// Keeps the space of something that is still being loaded.
#[derive(IntoElement)]
pub struct Skeleton {
    width: Option<Pixels>,
    height: Pixels,
    fill: bool,
    corner: Pixels,
}

impl Default for Skeleton {
    fn default() -> Self {
        Self::new()
    }
}

impl Skeleton {
    /// A line of text. Without a width it fills what it is given.
    pub fn new() -> Self {
        Self { width: None, height: px(14.), fill: false, corner: radius::CHIP }
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }
    /// As high as what it is put into, such as the cell of a grid.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }
}

impl RenderOnce for Skeleton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        let (low, high) = (tokens.control, tokens.control_hover);
        let block = div()
            .map(|block| if self.fill { block.h_full() } else { block.h(self.height) })
            .rounded(self.corner)
            .flex_none()
            .map(|block| match self.width {
                Some(width) => block.w(width),
                None => block.w_full(),
            })
            .bg(linear_gradient(90., linear_color_stop(high, 0.), linear_color_stop(low, 1.)));
        if !tokens.effects {
            return block.into_any_element();
        }
        block
            .with_animation("breathe", Animation::new(Duration::from_millis(1600)).repeat(), |block, progress| {
                block.opacity(0.65 + 0.35 * (progress * std::f32::consts::TAU).cos())
            })
            .into_any_element()
    }
}

/// A place with nothing in it yet: what would be here, and the action that fills it.
#[derive(IntoElement)]
pub struct EmptyState {
    icon: Lucide,
    tone: Tone,
    text: SharedString,
    detail: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl EmptyState {
    pub fn new(icon: Lucide, text: impl Into<SharedString>) -> Self {
        Self { icon, tone: Tone::Neutral, text: text.into(), detail: None, actions: Vec::new() }
    }
    /// `Tone::Danger` for a place that could not be loaded.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(
                div()
                    .size(px(56.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(18.))
                    .bg(self.tone.fill(&tokens))
                    .child(icon(
                        self.icon,
                        px(24.),
                        if self.tone == Tone::Neutral { tokens.fg3 } else { self.tone.color(&tokens) },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .max_w(px(360.))
                    .text_center()
                    .child(div().text_size(text::BODY).text_color(tokens.fg2).child(self.text))
                    .when_some(self.detail, |column, detail| {
                        column.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(detail))
                    }),
            )
            .when(!self.actions.is_empty(), |state| {
                state.child(div().mt(px(4.)).flex().flex_wrap().justify_center().gap(px(8.)).children(self.actions))
            })
    }
}

/// Something could not be loaded, with a button to try again.
#[derive(IntoElement)]
pub struct InlineError {
    text: SharedString,
    retry: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    busy: bool,
}

impl InlineError {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), retry: None, busy: false }
    }
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.retry = Some(Rc::new(handler));
        self
    }
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
}

impl RenderOnce for InlineError {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Notice::new(Tone::Danger, self.text).when_some(self.retry, |notice, retry| {
            notice.action(
                Button::new("retry", t!("common.actions.retry"))
                    .small()
                    .loading(self.busy)
                    .on_click(move |_, window, cx| retry(window, cx)),
            )
        })
    }
}

/// A message that belongs to a place in the page: a warning, a result, a remark.
#[derive(IntoElement)]
pub struct Notice {
    tone: Tone,
    icon: Option<Lucide>,
    title: Option<SharedString>,
    text: SharedString,
    actions: Vec<AnyElement>,
    on_dismiss: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

/// The icon that goes with a tone.
pub(crate) fn tone_icon(tone: Tone) -> Lucide {
    match tone {
        Tone::Success => Lucide::CircleCheck,
        Tone::Warning => Lucide::TriangleAlert,
        Tone::Danger => Lucide::CircleAlert,
        Tone::Neutral | Tone::Accent | Tone::Info => Lucide::Info,
    }
}

impl Notice {
    pub fn new(tone: Tone, text: impl Into<SharedString>) -> Self {
        Self { tone, icon: None, title: None, text: text.into(), actions: Vec::new(), on_dismiss: None }
    }
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// Shows a cross that takes the message away.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let color = self.tone.color(&tokens);
        let titled = self.title.is_some();
        div()
            .id("notice")
            .w_full()
            .min_w_0()
            .pl(px(12.))
            .pr(px(8.))
            .py(px(8.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.))
            .gap_y(px(8.))
            .rounded(radius::CARD)
            .bg(self.tone.fill(&tokens))
            .child(
                div()
                    .min_w(px(180.))
                    .flex_1()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .py(px(2.))
                    .child(
                        div().h(px(20.)).flex().flex_none().items_center().child(icon(
                            self.icon.unwrap_or(tone_icon(self.tone)),
                            px(16.),
                            color,
                        )),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .line_height(px(20.))
                            .text_size(text::BODY)
                            .children(self.title.map(|title| {
                                div().font_weight(FontWeight::SEMIBOLD).text_color(tokens.fg).child(title)
                            }))
                            .child(div().text_color(if titled { tokens.fg2 } else { tokens.fg }).child(self.text)),
                    ),
            )
            .children(self.actions)
            .when_some(self.on_dismiss, |notice, dismiss| {
                notice.child(
                    crate::button::IconButton::new("dismiss", Lucide::X, t!("common.actions.dismissNotice"))
                        .small()
                        .on_click(move |_, window, cx| dismiss(window, cx)),
                )
            })
    }
}

/// A coloured dot before a word that says a state.
#[derive(IntoElement)]
pub struct StatusDot {
    tone: Tone,
    label: Option<SharedString>,
}

impl StatusDot {
    pub fn new(tone: Tone) -> Self {
        Self { tone, label: None }
    }
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for StatusDot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        let color = if self.tone == Tone::Neutral { tokens.fg3 } else { self.tone.color(tokens) };
        let dot = div().size(px(8.)).flex_none().rounded_full().bg(color);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .text_size(text::SMALL)
            .text_color(tokens.fg2)
            .child(dot)
            .children(self.label)
    }
}
