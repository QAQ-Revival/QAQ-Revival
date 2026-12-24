//! Small charts for statistics. Every one tells its values without colour: names and numbers
//! stand beside the marks or in the hint under the pointer.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, Div, ElementId, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseMoveEvent, ParentElement, PathBuilder, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, container_query, div, fill, point, prelude::FluentBuilder, px, relative,
    size,
};

use crate::{
    picture::Picture,
    surface::Surface,
    theme::{ThemeExt, Tokens, from_hex, radius, text},
};

/// Hues that can be told apart beside each other, also by people who see fewer colours. Their
/// order is part of that. Checked against the islands of both themes.
const DARK: [u32; 6] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23];
const LIGHT: [u32; 6] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17];

/// The colour of the series with this number. It belongs to the thing, not to its rank: give a
/// series the same number when others are hidden. Beyond the sixth everything is grey.
pub fn hue(index: usize, tokens: &Tokens) -> Hsla {
    let hues = if tokens.dark { &DARK } else { &LIGHT };
    hues.get(index).map_or(tokens.fg3, |hue| from_hex(*hue))
}

type Format = Rc<dyn Fn(f64) -> String>;

fn plain(value: f64) -> String {
    if value.fract().abs() < 1e-9 { format!("{value:.0}") } else { format!("{value:.1}") }
}

/// Round numbers from zero to at least `largest`, about four of them.
fn ticks(largest: f64) -> Vec<f64> {
    if !largest.is_finite() || largest <= 0. {
        return vec![0., 1.];
    }
    let rough = largest / 4.;
    let magnitude = 10f64.powf(rough.log10().floor());
    let step = [1., 2., 2.5, 5., 10.].into_iter().map(|part| part * magnitude).find(|step| *step >= rough);
    let step = step.unwrap_or(magnitude * 10.);
    // Things that are counted have no halves.
    let step = if largest >= 4. { step.ceil() } else { step };
    let count = (largest / step - 1e-9).ceil() as usize;
    (0..=count.max(1)).map(|index| index as f64 * step).collect()
}

fn named(id: &ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}

fn hovered(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Option<usize>> {
    window.use_keyed_state(named(id, "hovered"), cx, |_, _| None)
}

fn swatch(color: Hsla) -> Div {
    div().flex_none().size(px(8.)).rounded(px(2.)).bg(color)
}

/// Lines and names of the scale behind a plot, the marks above them, and names below.
struct Frame {
    ticks: Vec<f64>,
    format: Format,
    labels: Vec<SharedString>,
    /// Whether a name belongs to a point, or to a column around it.
    points: bool,
}

impl Frame {
    fn draw(self, plot: AnyElement, tokens: &Tokens) -> Div {
        let top = self.ticks.last().copied().unwrap_or(1.);
        let widest = self.ticks.iter().map(|tick| (self.format)(*tick).chars().count()).max().unwrap_or(1);
        let gutter = px(10. + widest as f32 * 7.);
        let at = |tick: f64| relative(1. - (tick / top) as f32);
        let count = self.labels.len();
        let wide = |letter: char| if letter.is_ascii() { 6.5 } else { 11.5 };
        let longest = self.labels.iter().map(|label| label.chars().map(wide).sum::<f32>()).fold(0., f32::max);
        let (points, labels) = (self.points, self.labels);
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(text::TINY)
            .line_height(px(14.))
            .text_color(tokens.fg3)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pt(px(8.))
                    .flex()
                    .child(div().relative().w(gutter).h_full().flex_none().children(self.ticks.iter().map(|tick| {
                        div().absolute().right(px(8.)).top(at(*tick)).mt(px(-7.)).child((self.format)(*tick))
                    })))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .children(self.ticks.iter().map(|tick| {
                                let base = *tick == 0.;
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(at(*tick))
                                    .h(px(1.))
                                    .bg(if base { tokens.line_strong } else { tokens.line })
                            }))
                            .child(plot),
                    ),
            )
            .child(div().h(px(22.)).flex_none().ml(gutter).child(container_query(move |room, _, _| {
                // As many names as fit side by side; the first is always one of them.
                let fitting = (f32::from(room.width) / (longest + 12.)).floor().max(1.) as usize;
                let every = count.div_ceil(fitting).max(1);
                div().relative().size_full().children(labels.into_iter().enumerate().step_by(every).map(
                    move |(index, label)| {
                        let part = if points && count > 1 {
                            index as f32 / (count - 1) as f32
                        } else {
                            (index as f32 + 0.5) / count.max(1) as f32
                        };
                        let width = px(longest + 12.);
                        div()
                            .absolute()
                            .top(px(7.))
                            .left(relative(part))
                            .ml(-width / 2.)
                            .w(width)
                            .flex()
                            .justify_center()
                            .child(label)
                    },
                ))
            })))
    }
}

/// What stands under the pointer: a title and lines of colour, name and value.
fn hint(title: SharedString, lines: Vec<(Option<Hsla>, SharedString, String)>, tokens: &Tokens) -> Div {
    div()
        .glass(tokens, radius::CONTROL)
        .px(px(10.))
        .py(px(7.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .text_size(text::SMALL)
        .line_height(px(17.))
        .whitespace_nowrap()
        .child(div().text_color(tokens.fg2).child(title))
        .children(lines.into_iter().map(|(color, name, value)| {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .children(color.map(swatch))
                .when(!name.is_empty(), |line| line.child(div().text_color(tokens.fg2).child(name)))
                .child(div().flex_1())
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(tokens.fg).child(value))
        }))
}

/// Puts a hint beside a place in a plot, on the side where there is more room.
fn beside(part: f32, hint: Div) -> Div {
    let place = div().absolute().top(px(6.));
    if part < 0.5 {
        place.left(relative(part)).ml(px(12.)).child(hint)
    } else {
        place.right(relative(1. - part)).mr(px(12.)).child(hint)
    }
}

/// Finds which of `count` places the pointer is over.
fn follow(state: Entity<Option<usize>>, count: usize, points: bool) -> gpui_kit::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let part = (event.position.x - bounds.left()) / bounds.size.width.max(px(1.));
                let inside = bounds.dilate(px(6.)).contains(&event.position) && count > 0;
                let index = inside.then(|| {
                    let place = if points { part * (count - 1) as f32 + 0.5 } else { part * count as f32 };
                    (place.max(0.) as usize).min(count - 1)
                });
                if *state.read(cx) != index {
                    state.update(cx, |state, cx| {
                        *state = index;
                        cx.notify();
                    });
                }
            });
        },
    )
}

struct Series {
    name: SharedString,
    values: Vec<f64>,
    color: Option<usize>,
}

/// How something changed: one line for each series over the same moments. It fills its parent.
///
/// ```ignore
/// LineChart::new("history", days).series("五星", counts)
/// ```
#[derive(IntoElement)]
pub struct LineChart {
    id: ElementId,
    labels: Vec<SharedString>,
    series: Vec<Series>,
    format: Format,
}

impl LineChart {
    /// `labels` name the moments, from left to right.
    pub fn new(id: impl Into<ElementId>, labels: Vec<SharedString>) -> Self {
        Self { id: id.into(), labels, series: Vec::new(), format: Rc::new(plain) }
    }
    /// Adds a line. A single one has the accent colour, several have [`hue`]s in this order.
    pub fn series(mut self, name: impl Into<SharedString>, values: Vec<f64>) -> Self {
        self.series.push(Series { name: name.into(), values, color: None });
        self
    }
    /// Gives the last added line the colour with this number.
    pub fn hue(mut self, index: usize) -> Self {
        if let Some(series) = self.series.last_mut() {
            series.color = Some(index);
        }
        self
    }
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}

impl RenderOnce for LineChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let state = hovered(&self.id, window, cx);
        let single = self.series.len() == 1;
        let colors: Vec<Hsla> = self
            .series
            .iter()
            .enumerate()
            .map(|(index, series)| match series.color {
                None if single => tokens.accent,
                color => hue(color.unwrap_or(index), &tokens),
            })
            .collect();
        let count = self.labels.len();
        let largest = self.series.iter().flat_map(|series| series.values.iter().copied()).fold(0., f64::max);
        let ticks = ticks(largest);
        let top = ticks.last().copied().unwrap_or(1.);
        let shown = state.read(cx).filter(|index| *index < count);
        let part = |index: usize| if count > 1 { index as f32 / (count - 1) as f32 } else { 0.5 };
        let heights: Vec<Vec<f32>> = self
            .series
            .iter()
            .map(|series| series.values.iter().map(|value| 1. - (value / top) as f32).collect())
            .collect();
        let (ring, inks) = (tokens.raised, colors.clone());
        let lines = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                for (heights, color) in heights.iter().zip(&inks) {
                    paint_line(bounds, heights, *color, single, shown, ring, window);
                }
            },
        );
        let format = self.format.clone();
        let details = shown.map(|index| {
            let lines = self.series.iter().zip(&colors).filter_map(|(series, color)| {
                let name = if single { SharedString::default() } else { series.name.clone() };
                Some((Some(*color).filter(|_| !single), name, format(*series.values.get(index)?)))
            });
            beside(part(index), hint(self.labels[index].clone(), lines.collect(), &tokens))
        });
        let plot = div()
            .absolute()
            .inset_0()
            .children(shown.map(|index| {
                div().absolute().top_0().bottom_0().left(relative(part(index))).w(px(1.)).bg(tokens.line_strong)
            }))
            .child(lines.absolute().inset_0())
            .child(follow(state, count, true).absolute().inset_0())
            .children(details);
        let legend = (!single).then(|| {
            div().flex().flex_none().flex_wrap().gap(px(14.)).pb(px(8.)).children(
                self.series.iter().zip(&colors).map(|(series, color)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(text::SMALL)
                        .text_color(tokens.fg2)
                        .child(swatch(*color))
                        .child(series.name.clone())
                }),
            )
        });
        let frame = Frame { ticks, format: self.format, labels: self.labels, points: true };
        div()
            .id(self.id)
            .size_full()
            .flex()
            .flex_col()
            .children(legend)
            .child(div().flex_1().min_h_0().child(frame.draw(plot.into_any_element(), &tokens)))
    }
}

fn paint_line(
    bounds: Bounds<Pixels>,
    heights: &[f32],
    color: Hsla,
    wash: bool,
    shown: Option<usize>,
    ring: Hsla,
    window: &mut Window,
) {
    let last = heights.len().saturating_sub(1).max(1) as f32;
    let place = |index: usize| {
        let across = if heights.len() > 1 { index as f32 / last } else { 0.5 };
        bounds.origin + point(bounds.size.width * across, bounds.size.height * heights[index])
    };
    if heights.len() > 1 {
        if wash {
            let mut area = PathBuilder::fill();
            area.move_to(point(bounds.left(), bounds.bottom()));
            (0..heights.len()).for_each(|index| area.line_to(place(index)));
            area.line_to(point(bounds.right(), bounds.bottom()));
            area.close();
            if let Ok(area) = area.build() {
                window.paint_path(area, color.opacity(0.1));
            }
        }
        let mut line = PathBuilder::stroke(px(2.));
        line.move_to(place(0));
        (1..heights.len()).for_each(|index| line.line_to(place(index)));
        if let Ok(line) = line.build() {
            window.paint_path(line, color);
        }
    }
    let marked = shown.or((heights.len() == 1).then_some(0)).filter(|index| *index < heights.len());
    if let Some(center) = marked.map(place) {
        for (length, color) in [(px(12.), ring), (px(8.), color)] {
            window.paint_quad(fill(Bounds::centered_at(center, size(length, length)), color).corner_radii(length / 2.));
        }
    }
}

/// Amounts beside each other, like the months of a year. It fills its parent.
#[derive(IntoElement)]
pub struct BarChart {
    id: ElementId,
    bars: Vec<(SharedString, f64)>,
    format: Format,
}

impl BarChart {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), bars: Vec::new(), format: Rc::new(plain) }
    }
    pub fn bar(mut self, label: impl Into<SharedString>, value: f64) -> Self {
        self.bars.push((label.into(), value));
        self
    }
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}

impl RenderOnce for BarChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let state = hovered(&self.id, window, cx);
        let count = self.bars.len();
        let shown = state.read(cx).filter(|index| *index < count);
        let ticks = ticks(self.bars.iter().map(|bar| bar.1).fold(0., f64::max));
        let top = ticks.last().copied().unwrap_or(1.);
        let columns = self.bars.iter().enumerate().map(|(index, (_, value))| {
            let quiet = shown.is_some_and(|shown| shown != index);
            div().flex_1().h_full().flex().items_end().justify_center().child(
                div()
                    .w(relative(0.62))
                    .max_w(px(24.))
                    .h(relative((value / top).clamp(0., 1.) as f32))
                    .rounded_t(px(4.))
                    .bg(tokens.accent.opacity(if quiet { 0.45 } else { 1. })),
            )
        });
        let columns = div().absolute().inset_0().flex().children(columns.collect::<Vec<_>>());
        let details = shown.map(|index| {
            let (label, value) = &self.bars[index];
            let line = (None, SharedString::default(), (self.format)(*value));
            beside((index as f32 + 0.5) / count as f32, hint(label.clone(), vec![line], &tokens))
        });
        let plot = div()
            .absolute()
            .inset_0()
            .child(columns)
            .child(follow(state, count, false).absolute().inset_0())
            .children(details);
        let labels = self.bars.iter().map(|bar| bar.0.clone()).collect();
        let frame = Frame { ticks, format: self.format, labels, points: false };
        div().id(self.id).size_full().child(frame.draw(plot.into_any_element(), &tokens))
    }
}

struct Rank {
    name: SharedString,
    value: f64,
    picture: Option<Picture>,
    details: Option<SharedString>,
}

/// Things compared by an amount, one below the other, the name before and the number after its
/// bar. It is as high as its rows.
#[derive(IntoElement)]
pub struct RankBars {
    id: ElementId,
    rows: Vec<Rank>,
    format: Format,
    largest: Option<f64>,
    name_width: Pixels,
    on_click: Option<Rc<dyn Fn(&usize, &mut Window, &mut App)>>,
}

impl RankBars {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            rows: Vec::new(),
            format: Rc::new(plain),
            largest: None,
            name_width: px(120.),
            on_click: None,
        }
    }
    pub fn row(mut self, name: impl Into<SharedString>, value: f64) -> Self {
        self.rows.push(Rank { name: name.into(), value, picture: None, details: None });
        self
    }
    /// A small picture before the name of the last added row.
    pub fn picture(mut self, picture: Picture) -> Self {
        if let Some(row) = self.rows.last_mut() {
            row.picture = Some(picture);
        }
        self
    }
    /// More about the last added row, shown while the pointer is over it.
    pub fn details(mut self, details: impl Into<SharedString>) -> Self {
        if let Some(row) = self.rows.last_mut() {
            row.details = Some(details.into());
        }
        self
    }
    /// What a full bar means. Otherwise the largest value fills it.
    pub fn largest(mut self, largest: f64) -> Self {
        self.largest = Some(largest);
        self
    }
    pub fn name_width(mut self, width: Pixels) -> Self {
        self.name_width = width;
        self
    }
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RankBars {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let largest = self.largest.unwrap_or_else(|| self.rows.iter().map(|row| row.value).fold(0., f64::max));
        let format = self.format;
        let on_click = self.on_click;
        let name_width = self.name_width;
        div().id(self.id).w_full().flex().flex_col().children(self.rows.into_iter().enumerate().map(
            move |(index, row)| {
                let part = if largest > 0. { (row.value / largest).clamp(0., 1.) as f32 } else { 0. };
                let hover = tokens.hover;
                div()
                    .id(index)
                    .h(px(34.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .hover(move |style| style.bg(hover))
                    .children(
                        row.picture.map(|picture| div().flex_none().size(px(24.)).child(picture.rounded(px(6.)))),
                    )
                    .child(div().w(name_width).flex_none().truncate().text_color(tokens.fg).child(row.name))
                    .child(
                        div().flex_1().min_w_0().h(px(10.)).child(
                            div()
                                .h_full()
                                .w(relative(part))
                                .when(row.value > 0., |bar| bar.min_w(px(3.)))
                                .rounded_r(px(4.))
                                .bg(tokens.accent),
                        ),
                    )
                    .child(
                        div()
                            .min_w(px(44.))
                            .flex()
                            .flex_none()
                            .justify_end()
                            .text_color(tokens.fg2)
                            .child(format(row.value)),
                    )
                    .when_some(row.details, |bar, details| bar.tooltip(crate::label::tooltip(details)))
                    .when_some(on_click.clone(), |bar, handler| {
                        bar.cursor_pointer().on_click(move |_, window, cx| handler(&index, window, cx))
                    })
            },
        ))
    }
}

/// One whole divided into parts, with their names and values below.
#[derive(IntoElement)]
pub struct ShareBar {
    id: ElementId,
    shares: Vec<(SharedString, f64, Option<usize>)>,
    format: Format,
}

impl ShareBar {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), shares: Vec::new(), format: Rc::new(plain) }
    }
    pub fn share(mut self, name: impl Into<SharedString>, value: f64) -> Self {
        self.shares.push((name.into(), value, None));
        self
    }
    /// Gives the last added part the colour with this number, see [`hue`].
    pub fn hue(mut self, index: usize) -> Self {
        if let Some(share) = self.shares.last_mut() {
            share.2 = Some(index);
        }
        self
    }
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Rc::new(format);
        self
    }
}

impl RenderOnce for ShareBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let state = hovered(&self.id, window, cx);
        let shown = *state.read(cx);
        let whole: f64 = self.shares.iter().map(|share| share.1.max(0.)).sum();
        let strength = |index: usize| if shown.is_some_and(|shown| shown != index) { 0.35 } else { 1. };
        let over = |index: usize| {
            let state = state.clone();
            move |over: &bool, _: &mut Window, cx: &mut App| {
                let next = over.then_some(index);
                state.update(cx, |state, cx| {
                    if *over || *state == Some(index) {
                        *state = next;
                        cx.notify();
                    }
                })
            }
        };
        let color = |index: usize, own: Option<usize>| hue(own.unwrap_or(index), &tokens);
        let drawn = |share: &(SharedString, f64, Option<usize>)| share.1 > 0.;
        let (first, last) = (self.shares.iter().position(drawn), self.shares.iter().rposition(drawn));
        let segments = self.shares.iter().enumerate().filter(|(_, share)| drawn(share)).map(|(index, share)| {
            div()
                .id(("part", index))
                .h_full()
                .flex_grow(share.1 as f32)
                .flex_shrink(1.)
                .flex_basis(px(0.))
                .min_w(px(3.))
                .when(first == Some(index), |part| part.rounded_l(px(5.)))
                .when(last == Some(index), |part| part.rounded_r(px(5.)))
                .bg(color(index, share.2).opacity(strength(index)))
                .on_hover(over(index))
        });
        let segments: Vec<_> = segments.collect();
        let names = self.shares.iter().enumerate().map(|(index, (name, value, own))| {
            let percent = if whole > 0. { value / whole * 100. } else { 0. };
            div()
                .id(("name", index))
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(text::SMALL)
                .on_hover(over(index))
                .child(swatch(color(index, *own)))
                .child(div().text_color(tokens.fg2).child(name.clone()))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(tokens.fg).child((self.format)(*value)))
                .child(div().text_color(tokens.fg3).child(format!("{percent:.1}%")))
        });
        let names: Vec<_> = names.collect();
        div()
            .id(self.id.clone())
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .h(px(10.))
                    .w_full()
                    .flex()
                    .gap(px(2.))
                    .when(whole <= 0., |bar| bar.rounded_full().bg(tokens.control))
                    .children(segments),
            )
            .child(div().flex().flex_wrap().gap_x(px(18.)).gap_y(px(6.)).children(names))
    }
}

#[cfg(test)]
mod tests {
    use super::ticks;

    #[test]
    fn scales_end_on_round_numbers() {
        assert_eq!(ticks(0.), [0., 1.]);
        assert_eq!(ticks(7.), [0., 2., 4., 6., 8.]);
        assert_eq!(ticks(90.), [0., 25., 50., 75., 100.]);
        assert_eq!(ticks(1000.), [0., 250., 500., 750., 1000.]);
        assert_eq!(ticks(0.3), [0., 0.1, 0.2, 0.30000000000000004]);
    }
}
