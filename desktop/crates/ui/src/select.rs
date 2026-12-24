//! Choosing from a list that opens: `Select` for a few entries, `Combobox` for many, `SuggestField`
//! for free text with suggestions, and `FilterMenu` for several filters at once.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, AppContext, Axis, ClickEvent, Context, Div, ElementId, Entity, Focusable as _, Global,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, Role, ScrollStrategy,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window,
    base::TestSupportExt, component::spinner::Spinner, deferred, div, prelude::FluentBuilder, px, uniform_list,
};
use qaqr_core::t;

use crate::{
    button::Button,
    field::{Handler, InputState, TextField},
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::{Lucide, icon},
    menu::{Menu, MenuItem, close_popup},
    overlay::popup::{Content, PopupTrigger},
    scroll::scrollbar,
    surface::Surface,
    theme::{ThemeExt, Tokens, height, radius, text},
};

type Picture = Rc<dyn Fn() -> AnyElement>;

struct Choice<T> {
    value: T,
    label: SharedString,
    icon: Option<Lucide>,
    picture: Option<Picture>,
    description: Option<SharedString>,
    disabled: bool,
    group: Option<SharedString>,
}

impl<T> Choice<T> {
    fn new(value: T, label: SharedString) -> Self {
        Self { value, label, icon: None, picture: None, description: None, disabled: false, group: None }
    }
}

/// How the button of a select looks, shared with the combobox.
struct Face {
    id: ElementId,
    label: Option<SharedString>,
    placeholder: SharedString,
    icon: Option<Lucide>,
    picture: Option<AnyElement>,
    height: Pixels,
    width: Option<Pixels>,
    disabled: bool,
    busy: bool,
}

impl Face {
    fn render(self, trigger: PopupTrigger, window: &mut Window, cx: &mut App) -> AnyElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let open = trigger.is_open();
        let small = self.height <= height::SMALL;
        let corner = if small { px(8.) } else { radius::CONTROL };
        let known = self.label.is_some();
        let label = self.label.unwrap_or(self.placeholder);
        let inactive = self.disabled || self.busy;
        let place = trigger.measure();
        let by_key = trigger.clone();
        div()
            .id(self.id)
            .test_support()
            .role(Role::ComboBox)
            .aria_value(label.clone())
            .aria_expanded(open)
            .relative()
            .h(self.height)
            .min_w_0()
            .map(|face| match self.width {
                Some(width) => face.w(width).flex_none(),
                None => face.w_full(),
            })
            .pl(px(if small { 9. } else { 12. }))
            .pr(px(if small { 6. } else { 9. }))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(corner)
            .bg(if open { tokens.control_press } else { tokens.control })
            .text_size(if small { text::SMALL } else { text::BODY })
            .text_color(if known { tokens.fg } else { tokens.fg3 })
            .when(self.disabled, |face| face.opacity(0.45))
            .when(!inactive, |face| {
                face.control(&focus)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.control_hover))
                    .on_key_down(move |event, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "down" | "up") && !by_key.is_open() {
                            cx.stop_propagation();
                            by_key.toggle(window, cx);
                        }
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        trigger.toggle(window, cx);
                    })
            })
            .children(self.picture.map(|picture| div().size(px(18.)).flex_none().child(picture)))
            .children(self.icon.map(|name| icon(name, px(15.), tokens.fg2)))
            .child(div().min_w_0().flex_1().truncate().child(label))
            .child(if self.busy {
                Spinner::new().color(tokens.fg3).into_any_element()
            } else {
                icon(Lucide::ChevronsUpDown, px(14.), tokens.fg3).into_any_element()
            })
            .child(place)
            .child(focus_ring(&focus, corner, &tokens))
            .into_any_element()
    }
}

/// One of several entries, chosen from a menu. For two to four short ones use `Segmented`.
///
/// ```ignore
/// Select::new("backend", self.backend).option(Backend::Vulkan, "Vulkan").option(Backend::Dx11, "DX11")
///     .description("较旧的 Mod 需要").on_change(cx.listener(Self::choose))
/// ```
#[derive(IntoElement)]
pub struct Select<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: Option<T>,
    options: Vec<Choice<T>>,
    group: Option<SharedString>,
    placeholder: Option<SharedString>,
    height: Pixels,
    width: Option<Pixels>,
    locked: bool,
    busy: bool,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> Select<T> {
    pub fn new(id: impl Into<ElementId>, selected: impl Into<Option<T>>) -> Self {
        Self {
            id: id.into(),
            selected: selected.into(),
            options: Vec::new(),
            group: None,
            placeholder: None,
            height: height::CONTROL,
            width: Some(px(200.)),
            locked: false,
            busy: false,
            on_change: None,
        }
    }
    fn last(mut self, change: impl FnOnce(&mut Choice<T>)) -> Self {
        if let Some(option) = self.options.last_mut() {
            change(option);
        }
        self
    }
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        let mut option = Choice::new(value, label.into());
        option.group = self.group.take();
        self.options.push(option);
        self
    }
    /// The name of the entries that are added after it.
    pub fn group(mut self, name: impl Into<SharedString>) -> Self {
        self.group = Some(name.into());
        self
    }
    /// An icon for the last added entry.
    pub fn icon(self, icon: Lucide) -> Self {
        self.last(|option| option.icon = Some(icon))
    }
    /// A small picture for the last added entry, 18 pixels in size.
    pub fn picture<E: IntoElement>(self, picture: impl Fn() -> E + 'static) -> Self {
        self.last(|option| option.picture = Some(Rc::new(move || picture().into_any_element())))
    }
    /// Explains the last added entry.
    pub fn description(self, text: impl Into<SharedString>) -> Self {
        self.last(|option| option.description = Some(text.into()))
    }
    /// Turns the last added entry off.
    pub fn disabled(self, disabled: bool) -> Self {
        self.last(|option| option.disabled = disabled)
    }
    /// Turns the whole control off.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
    /// What stands there while nothing is chosen.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    pub fn small(mut self) -> Self {
        self.height = height::SMALL;
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// Fills the width it is given.
    pub fn wide(mut self) -> Self {
        self.width = None;
        self
    }
    /// Shows that the choice is being applied.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Select<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let chosen = self.options.iter().find(|option| Some(&option.value) == self.selected.as_ref());
        let face = Face {
            id: self.id.clone(),
            label: chosen.map(|option| option.label.clone()),
            placeholder: self.placeholder.unwrap_or_else(|| t!("common.actions.select").into()),
            icon: chosen.and_then(|option| option.icon),
            picture: chosen.and_then(|option| option.picture.as_ref()).map(|picture| picture()),
            height: self.height,
            width: self.width,
            disabled: self.locked,
            busy: self.busy,
        };
        let trigger = PopupTrigger::of(&self.id, window, cx).match_width();
        let (options, selected, handler) = (self.options, self.selected, self.on_change);
        trigger.content(Content::Menu(Rc::new(move |_, _| {
            let mut menu = Menu::new();
            for option in &options {
                if let Some(group) = &option.group {
                    menu = menu.heading(group.clone());
                }
                let chosen = Some(&option.value) == selected.as_ref();
                let mut item = MenuItem::choice(option.label.clone(), chosen).disabled(option.disabled);
                if let Some(icon) = option.icon {
                    item = item.icon(icon);
                }
                if let Some(picture) = option.picture.clone() {
                    item = item.picture(move || picture());
                }
                if let Some(description) = option.description.clone() {
                    item = item.description(description);
                }
                if let Some(handler) = handler.clone().filter(|_| !chosen) {
                    let value = option.value.clone();
                    item = item.on_click(move |_, window, cx| handler(&value, window, cx));
                }
                menu = menu.item(item);
            }
            menu
        })));
        face.render(trigger, window, cx)
    }
}

/// Whether an entry fits what was typed: `matches(query, label)`.
pub type Matcher = Rc<dyn Fn(&str, &str) -> bool>;

struct DefaultMatcher(Matcher);
impl Global for DefaultMatcher {}

/// Sets how lists are searched, once at the start: the program hands in its pinyin search.
pub fn set_matcher(cx: &mut App, matches: impl Fn(&str, &str) -> bool + 'static) {
    cx.set_global(DefaultMatcher(Rc::new(matches)));
}

fn default_matcher(cx: &App) -> Matcher {
    cx.try_global::<DefaultMatcher>()
        .map(|matcher| matcher.0.clone())
        .unwrap_or_else(|| Rc::new(|query, label| label.to_lowercase().contains(&query.to_lowercase())))
}

const ROW: Pixels = px(34.);
const VISIBLE_ROWS: usize = 9;

/// One of many entries, found by typing.
#[derive(IntoElement)]
pub struct Combobox<T: Clone + PartialEq + 'static> {
    id: ElementId,
    selected: Option<T>,
    options: Vec<Choice<T>>,
    matcher: Option<Matcher>,
    placeholder: Option<SharedString>,
    height: Pixels,
    width: Option<Pixels>,
    disabled: bool,
    on_change: Option<Handler<T>>,
}

impl<T: Clone + PartialEq + 'static> Combobox<T> {
    pub fn new(id: impl Into<ElementId>, selected: impl Into<Option<T>>) -> Self {
        Self {
            id: id.into(),
            selected: selected.into(),
            options: Vec::new(),
            matcher: None,
            placeholder: None,
            height: height::CONTROL,
            width: Some(px(220.)),
            disabled: false,
            on_change: None,
        }
    }
    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push(Choice::new(value, label.into()));
        self
    }
    pub fn options<L: Into<SharedString>>(mut self, options: impl IntoIterator<Item = (T, L)>) -> Self {
        self.options.extend(options.into_iter().map(|(value, label)| Choice::new(value, label.into())));
        self
    }
    /// A small picture for the last added entry, 18 pixels in size.
    pub fn picture<E: IntoElement>(mut self, picture: impl Fn() -> E + 'static) -> Self {
        if let Some(option) = self.options.last_mut() {
            option.picture = Some(Rc::new(move || picture().into_any_element()));
        }
        self
    }
    /// A quiet word at the right of the last added entry.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        if let Some(option) = self.options.last_mut() {
            option.description = Some(text.into());
        }
        self
    }
    /// Searches in its own way; otherwise as set with [`set_matcher`].
    pub fn matcher(mut self, matches: impl Fn(&str, &str) -> bool + 'static) -> Self {
        self.matcher = Some(Rc::new(matches));
        self
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    pub fn small(mut self) -> Self {
        self.height = height::SMALL;
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// Fills the width it is given.
    pub fn wide(mut self) -> Self {
        self.width = None;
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

/// The open list of a combobox.
struct Finder<T: Clone + PartialEq + 'static> {
    query: Entity<InputState>,
    options: Rc<Vec<Choice<T>>>,
    selected: Option<T>,
    matcher: Matcher,
    found: Vec<usize>,
    active: usize,
    scroll: UniformListScrollHandle,
    on_change: Option<Handler<T>>,
    _typing: Subscription,
}

impl<T: Clone + PartialEq + 'static> Finder<T> {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        let typing = cx.observe(&query, |this: &mut Self, _, cx| this.search(cx));
        Self {
            query,
            options: Rc::default(),
            selected: None,
            matcher: Rc::new(|_, _| true),
            found: Vec::new(),
            active: 0,
            scroll: UniformListScrollHandle::new(),
            on_change: None,
            _typing: typing,
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value();
        let query = query.trim();
        let found: Vec<usize> = (0..self.options.len())
            .filter(|index| query.is_empty() || (self.matcher)(query, &self.options[*index].label))
            .collect();
        if found != self.found {
            self.found = found;
            self.active = 0;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        }
    }

    /// Begins with an empty query and the chosen entry in view.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.read(cx).text().len() > 0 {
            self.query.update(cx, |query, cx| query.set_value("", window, cx));
        }
        self.found = (0..self.options.len()).collect();
        self.active = self.options.iter().position(|option| Some(&option.value) == self.selected.as_ref()).unwrap_or(0);
        self.scroll.scroll_to_item(self.active, ScrollStrategy::Center);
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.found.len();
        if count > 0 {
            self.active = if down { (self.active + 1) % count } else { (self.active + count - 1) % count };
            self.scroll.scroll_to_item(self.active, ScrollStrategy::Nearest);
            cx.notify();
        }
    }
}

fn pick<T: Clone + PartialEq + 'static>(
    finder: &Entity<Finder<T>>,
    index: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let picked = {
        let finder = finder.read(cx);
        let option = finder.found.get(index).and_then(|index| finder.options.get(*index));
        option.filter(|option| !option.disabled).map(|option| (option.value.clone(), finder.on_change.clone()))
    };
    if let Some((value, handler)) = picked {
        close_popup(window, cx);
        if let Some(handler) = handler {
            handler(&value, window, cx);
        }
    }
}

impl<T: Clone + PartialEq + 'static> Render for Finder<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let this = cx.entity();
        let (options, found, active, selected) =
            (self.options.clone(), Rc::new(self.found.clone()), self.active, self.selected.clone());
        let count = found.len();
        let by_key = this.clone();
        let row_tokens = tokens.clone();
        let list = uniform_list("choices", count, move |range, _, _| {
            range
                .map(|index| {
                    let option = &options[found[index]];
                    let chosen = Some(&option.value) == selected.as_ref();
                    let (clicked, hovered) = (this.clone(), this.clone());
                    entry_row(index, option, chosen, index == active, &row_tokens)
                        .on_mouse_move(move |_, _, cx| {
                            hovered.update(cx, |finder, cx| {
                                if finder.active != index {
                                    finder.active = index;
                                    cx.notify();
                                }
                            });
                        })
                        .on_click(move |_, window, cx| pick(&clicked, index, window, cx))
                })
                .collect::<Vec<_>>()
        })
        .size_full()
        .track_scroll(&self.scroll);
        div()
            .p(px(6.))
            .min_w(px(220.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .capture_key_down(move |event, window, cx| {
                match event.keystroke.key.as_str() {
                    "down" => by_key.update(cx, |finder, cx| finder.step(true, cx)),
                    "up" => by_key.update(cx, |finder, cx| finder.step(false, cx)),
                    "enter" => {
                        let active = by_key.read(cx).active;
                        pick(&by_key, active, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            })
            .child(TextField::of(&self.query).small().icon(Lucide::Search).placeholder(t!("common.actions.search")))
            .child(if count == 0 {
                div()
                    .h(ROW * 2.)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(text::SMALL)
                    .text_color(tokens.fg3)
                    .child(t!("desktop.lists.nothingFound"))
                    .into_any_element()
            } else {
                div()
                    .relative()
                    .h(ROW * count.min(VISIBLE_ROWS) as f32)
                    .child(list)
                    .child(scrollbar("bar", &self.scroll, Axis::Vertical, cx))
                    .into_any_element()
            })
    }
}

fn entry_row<T>(index: usize, option: &Choice<T>, chosen: bool, active: bool, tokens: &Tokens) -> Stateful<Div> {
    div()
        .id(index)
        .role(Role::ListBoxOption)
        .aria_label(option.label.clone())
        .h(ROW)
        .w_full()
        .px(px(9.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(8.))
        .text_size(text::BODY)
        .text_color(if chosen { tokens.accent_text } else { tokens.fg })
        .when(active, |row| row.bg(tokens.control_hover))
        .map(|row| if option.disabled { row.opacity(0.42) } else { row.cursor_pointer() })
        .children(option.picture.as_ref().map(|picture| div().size(px(18.)).flex_none().child(picture())))
        .children(option.icon.map(|name| icon(name, px(15.), tokens.fg2)))
        .child(div().min_w_0().flex_1().truncate().child(option.label.clone()))
        .children(option.description.clone().map(|detail| {
            div().flex_none().max_w(px(160.)).truncate().text_size(text::SMALL).text_color(tokens.fg3).child(detail)
        }))
        .when(chosen, |row| row.child(icon(Lucide::Check, px(15.), tokens.accent_text)))
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Combobox<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let chosen = self.options.iter().find(|option| Some(&option.value) == self.selected.as_ref());
        let face = Face {
            id: self.id.clone(),
            label: chosen.map(|option| option.label.clone()),
            placeholder: self.placeholder.unwrap_or_else(|| t!("common.actions.select").into()),
            icon: None,
            picture: chosen.and_then(|option| option.picture.as_ref()).map(|picture| picture()),
            height: self.height,
            width: self.width,
            disabled: self.disabled,
            busy: false,
        };
        let finder = window.use_keyed_state(part(&self.id, "finder"), cx, Finder::<T>::new);
        let trigger = PopupTrigger::of(&self.id, window, cx).match_width();
        let open = trigger.is_open();
        let matches = self.matcher.unwrap_or_else(|| default_matcher(cx));
        let focus = finder.update(cx, |finder, cx| {
            finder.options = Rc::new(self.options);
            finder.selected = self.selected;
            finder.matcher = matches;
            finder.on_change = self.on_change;
            if !open {
                finder.reset(window, cx);
            }
            finder.found.retain(|index| *index < finder.options.len());
            finder.query.read(cx).focus_handle(cx)
        });
        trigger.content(Content::Panel {
            render: Rc::new(move |_, _| finder.clone().into_any_element()),
            focus: Some(focus),
        });
        face.render(trigger, window, cx)
    }
}

/// An entry a [`SuggestField`] offers.
#[derive(Clone)]
pub struct Suggestion {
    value: SharedString,
    detail: Option<SharedString>,
}

impl Suggestion {
    pub fn new(value: impl Into<SharedString>) -> Self {
        Self { value: value.into(), detail: None }
    }
    /// A quiet second text, such as how often it was used.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }
}

/// A field that takes any text and offers what was entered before.
#[derive(IntoElement)]
pub struct SuggestField {
    id: ElementId,
    value: SharedString,
    placeholder: Option<SharedString>,
    suggestions: Vec<Suggestion>,
    suffix: Option<AnyElement>,
    disabled: bool,
    error: Option<SharedString>,
    hint: Option<SharedString>,
    on_change: Option<Handler<SharedString>>,
    on_commit: Option<Handler<SharedString>>,
}

impl SuggestField {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            placeholder: None,
            suggestions: Vec::new(),
            suffix: None,
            disabled: false,
            error: None,
            hint: None,
            on_change: None,
            on_commit: None,
        }
    }
    pub fn suggestions(mut self, suggestions: Vec<Suggestion>) -> Self {
        self.suggestions = suggestions;
        self
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    /// Something after the text, inside the field, such as a button that browses.
    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_any_element());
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
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Called with the text the user settled on: after taking a suggestion, Enter, or leaving the
    /// field.
    pub fn on_commit(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }
}

/// The most suggestions shown at a time.
const SUGGESTIONS: usize = 6;

#[derive(Default)]
struct Offer {
    /// The entry chosen with the arrow keys.
    active: Option<usize>,
    /// Hidden with Escape or by taking an entry, until something else is typed.
    dismissed: Option<SharedString>,
}

impl RenderOnce for SuggestField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let kept = TextField::kept(&self.id, &self.value, window, cx);
        let state = kept.read(cx).state.clone();
        let (typed, focused) = {
            let state = state.read(cx);
            (state.value(), state.focus_handle(cx).is_focused(window))
        };
        let offer = window.use_keyed_state(part(&self.id, "offer"), cx, |_, _| Offer::default());
        let matches = default_matcher(cx);
        let query = typed.trim().to_owned();
        let found: Vec<Suggestion> = self
            .suggestions
            .into_iter()
            .filter(|entry| entry.value != typed && (query.is_empty() || matches(&query, &entry.value)))
            .take(SUGGESTIONS)
            .collect();
        let hidden = offer.read(cx).dismissed.as_ref() == Some(&typed);
        let open = focused && !hidden && !found.is_empty() && !self.disabled;
        let active = offer.read(cx).active.filter(|index| *index < found.len());
        let take = {
            let (offer, change, commit) = (offer.clone(), self.on_change.clone(), self.on_commit.clone());
            Rc::new(move |value: &SharedString, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| kept.put(value.clone(), window, cx));
                offer.update(cx, |offer, cx| {
                    offer.active = None;
                    offer.dismissed = Some(value.clone());
                    cx.notify();
                });
                for handler in [&change, &commit].into_iter().flatten() {
                    handler(value, window, cx);
                }
            })
        };
        let field = TextField::new(self.id.clone(), self.value)
            .disabled(self.disabled)
            .error(self.error)
            .when_some(self.placeholder, TextField::placeholder)
            .when_some(self.hint, TextField::hint)
            .when_some(self.suffix, TextField::suffix)
            .when_some(self.on_change, |field, handler| {
                field.on_change(move |text, window, cx| handler(text, window, cx))
            })
            .when_some(self.on_commit, |field, handler| {
                field.on_commit(move |text, window, cx| handler(text, window, cx))
            });
        let (keys, taking) = (found.clone(), take.clone());
        let list = open.then(|| {
            let rows = found.into_iter().enumerate().map(|(index, entry)| {
                let take = take.clone();
                let value = entry.value.clone();
                let mut choice = Choice::new((), entry.value);
                choice.description = entry.detail;
                entry_row(index, &choice, false, active == Some(index), &tokens)
                    .hover(|style| style.bg(tokens.control_hover))
                    // Taken on the press, before the field loses the focus.
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        take(&value, window, cx);
                    })
            });
            let panel = div()
                .glass(&tokens, px(12.))
                .id("suggestions")
                .occlude()
                .absolute()
                .top(height::CONTROL + px(5.))
                .left_0()
                .right_0()
                .p(px(5.))
                .children(rows);
            deferred(panel).with_priority(60)
        });
        div()
            .id(part(&self.id, "suggest"))
            .relative()
            .w_full()
            .min_w_0()
            .capture_key_down(move |event, window, cx| {
                if !open {
                    return;
                }
                let count = keys.len();
                match event.keystroke.key.as_str() {
                    key @ ("down" | "up") => offer.update(cx, |offer, cx| {
                        offer.active = Some(match (active, key == "down") {
                            (None, true) => 0,
                            (None, false) => count - 1,
                            (Some(index), true) => (index + 1) % count,
                            (Some(index), false) => (index + count - 1) % count,
                        });
                        cx.notify();
                    }),
                    "enter" => match active.and_then(|index| keys.get(index)) {
                        Some(entry) => taking(&entry.value, window, cx),
                        None => return,
                    },
                    "escape" => offer.update(cx, |offer, cx| {
                        offer.dismissed = Some(typed.clone());
                        offer.active = None;
                        cx.notify();
                    }),
                    _ => return,
                }
                cx.stop_propagation();
            })
            .child(field)
            .children(list)
    }
}

/// Further filters behind one button at the end of the filter row. The button says how many are on.
///
/// ```ignore
/// FilterMenu::new("filters", view_menu(cx, |this, _, cx| this.filters(cx))).active(this.active_filters())
///     .on_clear(cx.listener(Self::clear_filters))
/// ```
#[derive(IntoElement)]
pub struct FilterMenu {
    id: ElementId,
    label: SharedString,
    active: usize,
    small: bool,
    build: Rc<dyn Fn(&mut Window, &mut App) -> Menu>,
    on_clear: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl FilterMenu {
    /// The menu has headings and `MenuItem::check` entries; it stays open while they are clicked.
    pub fn new(id: impl Into<ElementId>, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        Self {
            id: id.into(),
            label: t!("desktop.lists.filter").into(),
            active: 0,
            small: false,
            build: Rc::new(build),
            on_clear: None,
        }
    }
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }
    /// How many filters are on.
    pub fn active(mut self, count: usize) -> Self {
        self.active = count;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    /// Adds an entry that turns every filter off.
    pub fn on_clear(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for FilterMenu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (active, build, clear) = (self.active, self.build, self.on_clear);
        let label: SharedString = if active > 0 { format!("{} {active}", self.label).into() } else { self.label };
        let button = Button::new(self.id, label).icon(Lucide::ListFilter).selected(active > 0).align_end();
        let button = if self.small { button.small() } else { button };
        button.menu(move |window, cx| {
            let menu = build(window, cx);
            match clear.clone() {
                Some(clear) => menu.separator().item(
                    MenuItem::new(t!("desktop.lists.clearFilters"))
                        .icon(Lucide::RotateCcw)
                        .disabled(active == 0)
                        .on_click(move |event, window, cx| clear(event, window, cx)),
                ),
                None => menu,
            }
        })
    }
}
