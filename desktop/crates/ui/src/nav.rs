//! Moving between the parts of a sheet or a page.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    App, Bounds, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt, canvas, div,
    prelude::FluentBuilder, px,
};

use crate::{
    field::Handler,
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::{Lucide, icon},
    motion::{self, animate},
    theme::{ThemeExt, radius, text},
};

struct Tab<T> {
    value: T,
    label: SharedString,
    icon: Option<Lucide>,
    count: Option<SharedString>,
    disabled: bool,
}

/// Tabs with a line below the chosen one, for the parts of a sheet or a details panel. The choice
/// of what a list shows is a `Segmented`.
#[derive(IntoElement)]
pub struct Tabs<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: T,
    tabs: Vec<Tab<T>>,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> Tabs<T> {
    pub fn new(id: impl Into<ElementId>, selected: T) -> Self {
        Self { id: id.into(), selected, tabs: Vec::new(), on_change: None }
    }
    pub fn tab(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.tabs.push(Tab { value, label: label.into(), icon: None, count: None, disabled: false });
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        if let Some(tab) = self.tabs.last_mut() {
            tab.icon = Some(icon);
        }
        self
    }
    /// A number after the last added tab.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        if let Some(tab) = self.tabs.last_mut() {
            tab.count = Some(count.into());
        }
        self
    }
    /// Turns the last added tab off.
    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Some(tab) = self.tabs.last_mut() {
            tab.disabled = disabled;
        }
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Tabs<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let places = window
            .use_keyed_state(part(&self.id, "places"), cx, |_, _| Rc::new(RefCell::new(Vec::<Bounds<Pixels>>::new())))
            .read(cx)
            .clone();
        let current = self.tabs.iter().position(|tab| tab.value == self.selected);
        // The line glides between the places the tabs had in the last frame.
        let line = {
            let places = places.borrow();
            let origin = places.first().map(|first| first.left());
            current.and_then(|index| places.get(index)).zip(origin).map(|(tab, origin)| (tab.left() - origin, tab.size.width))
        };
        let line = line.map(|(left, width)| {
            let left = animate(part(&self.id, "left"), left.into(), motion::NORMAL, window, cx);
            let width = animate(part(&self.id, "width"), width.into(), motion::NORMAL, window, cx);
            (px(left), px(width))
        });
        if line.is_none() && current.is_some() {
            window.request_animation_frame();
        }
        let values: Vec<T> = self.tabs.iter().filter(|tab| !tab.disabled).map(|tab| tab.value.clone()).collect();
        let (by_key, selected) = (self.on_change.clone(), self.selected.clone());
        let count = self.tabs.len();
        div()
            .id(self.id)
            .role(Role::TabList)
            .relative()
            .control(&focus)
            .w_full()
            .h(px(38.))
            .flex()
            .flex_none()
            .gap(px(20.))
            .border_b_1()
            .border_color(tokens.line)
            .on_key_down(move |event, window, cx| {
                let step = match event.keystroke.key.as_str() {
                    "left" => values.len().saturating_sub(1),
                    "right" => 1,
                    _ => return,
                };
                let index = values.iter().position(|value| *value == selected).unwrap_or(0);
                if let (Some(handler), Some(value)) = (&by_key, values.get((index + step) % values.len().max(1))) {
                    cx.stop_propagation();
                    handler(value, window, cx);
                }
            })
            .children(self.tabs.into_iter().enumerate().map(|(index, tab)| {
                let active = current == Some(index);
                let color = if active { tokens.fg } else { tokens.fg2 };
                let places = places.clone();
                let handler = self.on_change.clone().filter(|_| !active && !tab.disabled);
                div()
                    .id(index)
                    .test_support()
                    .role(Role::Tab)
                    .aria_label(tab.label.clone())
                    .aria_selected(active)
                    .relative()
                    .h_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .text_size(text::BODY)
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(color)
                    .when(tab.disabled, |tab| tab.opacity(0.45))
                    .children(tab.icon.map(|name| icon(name, px(15.), color)))
                    .child(tab.label)
                    .children(tab.count.map(|count| {
                        div()
                            .text_size(text::TINY)
                            .font_weight(FontWeight::NORMAL)
                            .text_color(tokens.fg3)
                            .child(count)
                    }))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                let mut places = places.borrow_mut();
                                places.resize(count, Bounds::default());
                                places[index] = bounds;
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(active, |item| item.child(focus_ring(&focus, radius::CHIP, &tokens)))
                    .when_some(handler, |item, handler| {
                        let value = tab.value.clone();
                        item.cursor_pointer()
                            .hover(|style| style.text_color(tokens.fg))
                            .on_click(move |_, window, cx| handler(&value, window, cx))
                    })
            }))
            .children(line.map(|(left, width)| {
                div()
                    .absolute()
                    .bottom(px(-1.))
                    .left(left)
                    .w(width)
                    .h(px(2.))
                    .rounded_full()
                    .bg(tokens.accent)
            }))
    }
}

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// The way to where the page is; every step but the last can be clicked.
#[derive(IntoElement)]
pub struct Breadcrumb {
    id: ElementId,
    steps: Vec<(SharedString, Option<Action>)>,
}

impl Breadcrumb {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), steps: Vec::new() }
    }
    pub fn step(mut self, label: impl Into<SharedString>, on_click: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.steps.push((label.into(), Some(Rc::new(on_click))));
        self
    }
    /// Where the page is.
    pub fn here(mut self, label: impl Into<SharedString>) -> Self {
        self.steps.push((label.into(), None));
        self
    }
}

impl RenderOnce for Breadcrumb {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let count = self.steps.len();
        // The fill of a hovered step is wider than its text, which starts where other text does.
        div().id(self.id).min_w_0().ml(px(-6.)).flex().items_center().gap(px(2.)).text_size(text::BODY).children(
            self.steps.into_iter().enumerate().map(|(index, (label, action))| {
                let last = index + 1 == count;
                div()
                    .min_w_0()
                    .when(!last, |step| step.flex_none())
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id(index)
                            .test_support()
                            .min_w_0()
                            .truncate()
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(radius::CHIP)
                            .text_color(if last { tokens.fg } else { tokens.fg2 })
                            .when(last, |step| step.font_weight(FontWeight::SEMIBOLD))
                            .child(label)
                            .when_some(action, |step, action| {
                                step.cursor_pointer()
                                    .hover(|style| style.bg(tokens.control).text_color(tokens.fg))
                                    .on_click(move |_, window, cx| action(window, cx))
                            }),
                    )
                    .when(!last, |step| step.child(icon(Lucide::ChevronRight, px(13.), tokens.fg3)))
            }),
        )
    }
}
