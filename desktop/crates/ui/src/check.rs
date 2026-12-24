//! Check boxes, radio lists, chips and a stepper: choosing among a few things.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, base::TestSupportExt, div,
    prelude::FluentBuilder, px,
};

use crate::{
    field::Handler,
    focus::{Focusable, focus_handle, focus_ring},
    icon::{Lucide, icon},
    menu::check_square,
    theme::{ThemeExt, height, radius, text},
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Yes or no, usually as part of a form. A setting that takes effect at once is a `Switch`.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    mixed: bool,
    label: Option<SharedString>,
    description: Option<SharedString>,
    disabled: bool,
    on_change: Option<Handler<bool>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self { id: id.into(), checked, mixed: false, label: None, description: None, disabled: false, on_change: None }
    }
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// A line of explanation below the label.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// Some of what the box stands for is checked. A click then checks all of it.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let next = self.mixed || !self.checked;
        let size = px(17.);
        let square = if self.mixed {
            div()
                .size(size)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(size * 0.3)
                .bg(tokens.accent)
                .child(icon(Lucide::Minus, size * 0.75, tokens.accent_fg))
                .into_any_element()
        } else {
            check_square(self.checked, size, &tokens).into_any_element()
        };
        let toggled = match (self.mixed, self.checked) {
            (true, _) => Toggled::Mixed,
            (_, true) => Toggled::True,
            _ => Toggled::False,
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::CheckBox)
            .aria_toggled(toggled)
            .when_some(self.label.clone(), |row, label| row.aria_label(label))
            .flex()
            .min_w_0()
            .items_start()
            .gap(px(9.))
            .child(
                div()
                    .h(px(20.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(div().relative().child(square).child(focus_ring(&focus, size * 0.3, &tokens))),
            )
            .when(self.label.is_some() || self.description.is_some(), |row| {
                row.child(words(self.label, self.description, &tokens))
            })
            .map(|row| {
                if self.disabled {
                    return row.opacity(0.45).cursor_default();
                }
                row.control(&focus).cursor_pointer().when_some(self.on_change, |row, handler| {
                    row.on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        handler(&next, window, cx)
                    })
                })
            })
    }
}

/// A name with its explanation below.
fn words(label: Option<SharedString>, description: Option<SharedString>, tokens: &crate::theme::Tokens) -> Div {
    div()
        .min_w_0()
        .flex_1()
        .line_height(px(20.))
        .text_size(text::BODY)
        .text_color(tokens.fg)
        .children(label)
        .when_some(description, |column, line| {
            column.child(div().line_height(px(18.)).text_size(text::SMALL).text_color(tokens.fg3).child(line))
        })
}

struct Radio<T> {
    value: T,
    label: SharedString,
    description: Option<SharedString>,
    disabled: bool,
}

/// A few choices below each other, one of them chosen, each with room for an explanation.
#[derive(IntoElement)]
pub struct RadioList<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: Option<T>,
    options: Vec<Radio<T>>,
    disabled: bool,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> RadioList<T> {
    pub fn new(id: impl Into<ElementId>, selected: impl Into<Option<T>>) -> Self {
        Self { id: id.into(), selected: selected.into(), options: Vec::new(), disabled: false, on_change: None }
    }
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push(Radio { value, label: label.into(), description: None, disabled: false });
        self
    }
    /// Explains the last added choice.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        if let Some(option) = self.options.last_mut() {
            option.description = Some(text.into());
        }
        self
    }
    /// Turns the last added choice off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Some(option) = self.options.last_mut() {
            option.disabled = disabled;
        }
        self
    }
    /// Turns the whole list off.
    pub fn locked(mut self, locked: bool) -> Self {
        self.disabled = locked;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for RadioList<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let current = self.options.iter().position(|option| Some(&option.value) == self.selected.as_ref());
        let handler = self.on_change.filter(|_| !self.disabled);
        let values: Vec<T> =
            self.options.iter().filter(|option| !option.disabled).map(|option| option.value.clone()).collect();
        let selected = self.selected.clone();
        let by_key = handler.clone();
        let ringed = current.unwrap_or(0);
        let locked = self.disabled;
        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(!locked, |list| list.control(&focus))
            .on_key_down(move |event, window, cx| {
                let step = match event.keystroke.key.as_str() {
                    "up" | "left" => values.len().saturating_sub(1),
                    "down" | "right" => 1,
                    _ => return,
                };
                let Some(handler) = &by_key else { return };
                let index = values.iter().position(|value| Some(value) == selected.as_ref());
                let next = index.map_or(0, |index| (index + step) % values.len().max(1));
                if let Some(value) = values.get(next) {
                    cx.stop_propagation();
                    handler(value, window, cx);
                }
            })
            .children(self.options.into_iter().enumerate().map(|(index, option)| {
                let chosen = current == Some(index);
                let disabled = locked || option.disabled;
                let handler = handler.clone().filter(|_| !disabled && !chosen);
                let dot = div()
                    .relative()
                    .size(px(17.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .map(|dot| {
                        if chosen {
                            dot.bg(tokens.accent).child(div().size(px(7.)).rounded_full().bg(tokens.accent_fg))
                        } else {
                            dot.bg(tokens.field).border_1().border_color(tokens.fg3.opacity(0.55))
                        }
                    })
                    .when(index == ringed, |dot| dot.child(focus_ring(&focus, px(99.), &tokens)));
                div()
                    .id(index)
                    .test_support()
                    .role(Role::RadioButton)
                    .aria_label(option.label.clone())
                    .aria_selected(chosen)
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(radius::CONTROL)
                    .map(|row| match (disabled, chosen) {
                        (true, _) => row.opacity(0.45),
                        (_, true) => row.bg(tokens.accent_soft),
                        _ => row.cursor_pointer().hover(|style| style.bg(tokens.hover)),
                    })
                    .child(div().h(px(20.)).flex().flex_none().items_center().child(dot))
                    .child(words(Some(option.label), option.description, &tokens))
                    .when_some(handler, |row, handler| {
                        let value = option.value.clone();
                        row.on_click(move |_, window, cx| handler(&value, window, cx))
                    })
            }))
    }
}

/// A short word that can be turned on, taken away, or both: a tag, a filter that is set.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    label: SharedString,
    icon: Option<Lucide>,
    count: Option<SharedString>,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
    on_remove: Option<ClickHandler>,
}

impl Chip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            count: None,
            selected: false,
            disabled: false,
            on_click: None,
            on_remove: None,
        }
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
    /// Shows a small cross that takes the chip away.
    pub fn on_remove(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let color = if self.selected { tokens.accent_text } else { tokens.fg2 };
        let removable = self.on_remove.is_some();
        let clickable = self.on_click.is_some() && !self.disabled;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .relative()
            .h(px(28.))
            .max_w_full()
            .pl(px(11.))
            .pr(px(if removable { 4. } else { 11. }))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .rounded_full()
            .text_size(text::SMALL)
            .text_color(color)
            .bg(if self.selected { tokens.accent_soft } else { tokens.control })
            .when(self.disabled, |chip| chip.opacity(0.45))
            .when(clickable, |chip| {
                let hover = if self.selected { tokens.accent_soft2 } else { tokens.control_hover };
                chip.control(&focus).cursor_pointer().hover(|style| style.bg(hover))
            })
            .children(self.icon.map(|name| icon(name, px(14.), color)))
            .child(div().min_w_0().truncate().child(self.label))
            .when_some(self.count, |chip, count| {
                chip.child(div().flex_none().text_size(text::TINY).text_color(tokens.fg3).child(count))
            })
            .when_some(self.on_remove.filter(|_| !self.disabled), |chip, handler| {
                chip.child(
                    div()
                        .id("remove")
                        .size(px(20.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.control_press))
                        .child(icon(Lucide::X, px(12.), color))
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx)
                        }),
                )
            })
            .when_some(self.on_click.filter(|_| clickable), |chip, handler| {
                chip.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event, window, cx)
                })
            })
            .child(focus_ring(&focus, px(99.), &tokens))
    }
}

/// A row of chips that wraps.
pub fn chips() -> Div {
    div().w_full().flex().flex_wrap().gap(px(6.))
}

/// One of a few values in an order, changed one step at a time: ‹ 100 % ›.
#[derive(IntoElement)]
pub struct Stepper<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: T,
    options: Vec<(T, SharedString)>,
    disabled: bool,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> Stepper<T> {
    pub fn new(id: impl Into<ElementId>, selected: T) -> Self {
        Self { id: id.into(), selected, options: Vec::new(), disabled: false, on_change: None }
    }
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push((value, label.into()));
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Stepper<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let index = self.options.iter().position(|(value, _)| *value == self.selected);
        let label = index.map(|index| self.options[index].1.clone()).unwrap_or_default();
        let value =
            |index: Option<usize>| index.and_then(|index| self.options.get(index)).map(|(value, _)| value.clone());
        let lower = value(index.and_then(|index| index.checked_sub(1)));
        let higher = value(index.map(|index| index + 1));
        let handler = self.on_change.filter(|_| !self.disabled);
        let keys = (lower.clone(), higher.clone(), handler.clone());
        let arrow = |id: &'static str, name: Lucide, target: Option<T>| {
            let handler = handler.clone().zip(target);
            div()
                .id(id)
                .size(height::SMALL)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .child(icon(name, px(15.), if handler.is_some() { tokens.fg2 } else { tokens.fg3.opacity(0.5) }))
                .when_some(handler, |arrow, (handler, target)| {
                    arrow
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.control_hover))
                        .active(|style| style.bg(tokens.control_press))
                        .on_click(move |_, window, cx| handler(&target, window, cx))
                })
        };
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::SpinButton)
            .aria_value(label.clone())
            .relative()
            .h(height::CONTROL)
            .p(px(3.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(radius::CONTROL)
            .bg(tokens.control)
            .when(self.disabled, |stepper| stepper.opacity(0.45))
            .when(!self.disabled, |stepper| stepper.control(&focus))
            .on_key_down(move |event, window, cx| {
                let target = match event.keystroke.key.as_str() {
                    "left" | "down" => &keys.0,
                    "right" | "up" => &keys.1,
                    _ => return,
                };
                if let (Some(target), Some(handler)) = (target, &keys.2) {
                    cx.stop_propagation();
                    handler(target, window, cx);
                }
            })
            .child(arrow("lower", Lucide::ChevronLeft, lower))
            .child(
                div()
                    .min_w(px(52.))
                    .px(px(4.))
                    .text_center()
                    .text_size(text::BODY)
                    .text_color(tokens.fg)
                    .whitespace_nowrap()
                    .child(label),
            )
            .child(arrow("higher", Lucide::ChevronRight, higher))
            .child(focus_ring(&focus, radius::CONTROL, &tokens))
    }
}

/// What is there and what is missing, each in words.
#[derive(IntoElement, Default)]
pub struct CheckList {
    items: Vec<(bool, SharedString, Option<AnyElement>)>,
}

impl CheckList {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn item(mut self, ok: bool, text: impl Into<SharedString>) -> Self {
        self.items.push((ok, text.into(), None));
        self
    }
    /// A button behind the last item, such as the one that gets what is missing.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.2 = Some(action.into_any_element());
        }
        self
    }
}

impl RenderOnce for CheckList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div().w_full().flex().flex_col().gap(px(6.)).children(self.items.into_iter().map(|(ok, words, action)| {
            let (name, color) = if ok { (Lucide::Check, tokens.success) } else { (Lucide::X, tokens.danger) };
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(text::BODY)
                .text_color(if ok { tokens.fg2 } else { tokens.fg })
                .child(icon(name, px(15.), color))
                .child(div().min_w_0().flex_1().child(words))
                .children(action)
        }))
    }
}
