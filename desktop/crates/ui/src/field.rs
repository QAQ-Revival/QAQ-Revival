//! Fields to type into.
//!
//! A field either keeps its editing state itself, by its id, or uses an [`InputState`] the view
//! holds. `TextField::new(id, value)` is the short way: it shows `value`, reports changes and takes
//! over a new `value` when the view hands one in.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, ElementId, Entity, FocusHandle, Focusable as _, Global, InteractiveElement,
    IntoElement, KeyBinding, ParentElement, Pixels, RenderOnce, SharedString, Stateful, Styled, Subscription,
    WeakFocusHandle, Window, WindowId, actions, canvas,
    component::{
        Sizable, Size,
        input::{Input, InputEvent, Textarea},
        spinner::Spinner,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use qaqr_core::t;

use crate::{
    button::IconButton,
    focus::{paint_ring, part},
    icon::{Lucide, icon},
    theme::{FONT_MONO, ThemeExt, Tokens, height, radius, text},
};

/// The editing state of a one-line field.
pub use gpui_kit::component::input::InputState;
/// The editing state of a field with several lines.
pub use gpui_kit::component::input::TextareaState;

pub(crate) type Handler<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;
type Normalize = Rc<dyn Fn(&str) -> Option<SharedString>>;

/// How long a control goes on showing what the user chose while the view still hands in an older
/// value.
pub(crate) const SETTLE: Duration = Duration::from_millis(1500);

actions!(qaqr_field, [FocusSearch]);

/// The search fields of all windows, in the order they appeared.
#[derive(Default)]
struct SearchFields(Vec<(WindowId, WeakFocusHandle)>);

impl Global for SearchFields {}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(SearchFields::default());
    cx.bind_keys([KeyBinding::new("ctrl-f", FocusSearch, None)]);
    cx.on_action(|_: &FocusSearch, cx| {
        let Some(window) = cx.active_window() else { return };
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| focus_search(window, cx));
        });
    });
}

/// Puts the cursor into the search field on the page, as Ctrl+F does. Of several fields the one
/// that appeared last wins, so a dialog's field comes before the page's.
pub fn focus_search(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let fields = &cx.global::<SearchFields>().0;
    let found = fields
        .iter()
        .rev()
        .filter(|(other, _)| *other == id)
        .find_map(|(_, field)| field.upgrade().filter(|field| field.is_rendered(window)));
    if let Some(field) = found {
        window.focus(&field, cx);
    }
}

fn register_search(focus: &FocusHandle, window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let known = |fields: &SearchFields| fields.0.iter().any(|(_, field)| field.upgrade().as_ref() == Some(focus));
    if !known(cx.global::<SearchFields>()) {
        let fields = &mut cx.global_mut::<SearchFields>().0;
        fields.retain(|(_, field)| field.upgrade().is_some());
        fields.push((id, focus.downgrade()));
    }
}

/// How a field is drawn, shared by every field.
#[derive(Clone, Copy, Default)]
pub(crate) struct Frame {
    pub focused: bool,
    pub invalid: bool,
    pub disabled: bool,
}

/// The box of a field: fill, edge, and a soft ring in the accent while it is being edited.
pub(crate) fn frame(id: ElementId, state: Frame, corner: Pixels, tokens: &Tokens) -> Stateful<Div> {
    let ring = if state.invalid { tokens.danger } else { tokens.accent };
    let edge = match state {
        Frame { invalid: true, .. } => tokens.danger,
        Frame { focused: true, .. } => tokens.accent,
        _ => tokens.line_strong,
    };
    let halo = state.focused.then(|| {
        let color = ring.opacity(if tokens.dark { 0.26 } else { 0.2 });
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| paint_ring(bounds.dilate(px(1.)), corner, px(3.), color, window),
        )
        .absolute()
        .inset_0()
    });
    div()
        .id(id)
        .relative()
        .flex()
        .rounded(corner)
        .bg(tokens.field)
        .border_1()
        .border_color(edge)
        .text_color(tokens.fg)
        .when(state.disabled, |field| field.opacity(0.75))
        .when(!state.focused && !state.invalid && !state.disabled, |field| {
            field.hover(|style| style.border_color(tokens.fg3.opacity(0.55)))
        })
        .children(halo)
}

/// The line below a field: why the entry is wrong, or what belongs there.
pub(crate) fn remark(error: Option<SharedString>, hint: Option<SharedString>, tokens: &Tokens) -> Option<Div> {
    let line = |color| div().pt(px(5.)).px(px(2.)).text_size(text::SMALL).text_color(color);
    match (error, hint) {
        (Some(error), _) => Some(line(tokens.danger).child(error)),
        (None, Some(hint)) => Some(line(tokens.fg3).child(hint)),
        (None, None) => None,
    }
}

#[derive(Clone, Default)]
struct Handlers {
    change: Option<Handler<SharedString>>,
    commit: Option<Handler<SharedString>>,
    submit: Option<Handler<SharedString>>,
    /// How a finished entry is written, `None` for one that makes no sense and is taken back.
    normalize: Option<Normalize>,
    /// Keeps the user's entry for a moment when the view hands in another value.
    holds: bool,
}

/// The editing state behind `TextField::new(id, value)`.
pub(crate) struct Kept {
    pub state: Entity<InputState>,
    /// The value the view handed in last.
    given: SharedString,
    /// The value reported last with `on_commit`.
    committed: SharedString,
    settled: Option<Instant>,
    handlers: Rc<RefCell<Handlers>>,
    _events: Subscription,
}

enum Source {
    Own { id: ElementId, value: SharedString },
    View(Entity<InputState>),
}

/// A field for one line of text.
#[derive(IntoElement)]
pub struct TextField {
    source: Source,
    /// The state of a control that wraps the field. Inside the wrapper the same id means another
    /// element, so the state has to be handed down.
    kept: Option<Entity<Kept>>,
    placeholder: Option<SharedString>,
    leading: Option<Lucide>,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    height: Pixels,
    corner: Pixels,
    width: Option<Pixels>,
    clearable: bool,
    escape_clears: bool,
    autofocus: bool,
    password: bool,
    mono: bool,
    search: bool,
    disabled: bool,
    readonly: bool,
    busy: bool,
    max_length: Option<usize>,
    error: Option<SharedString>,
    hint: Option<SharedString>,
    handlers: Handlers,
}

impl TextField {
    fn build(source: Source) -> Self {
        Self {
            source,
            kept: None,
            placeholder: None,
            leading: None,
            prefix: None,
            suffix: None,
            height: height::CONTROL,
            corner: radius::CONTROL,
            width: None,
            clearable: false,
            escape_clears: false,
            autofocus: false,
            password: false,
            mono: false,
            search: false,
            disabled: false,
            readonly: false,
            busy: false,
            max_length: None,
            error: None,
            hint: None,
            handlers: Handlers::default(),
        }
    }
    /// A field that keeps what is being typed under its id and shows `value` whenever that changes.
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self::build(Source::Own { id: id.into(), value: value.into() })
    }
    /// A field on a state the view holds: `cx.new(|cx| InputState::new(window, cx))`. Its changes
    /// come from a subscription to the state; `on_change` and `on_commit` belong to `new`.
    pub fn of(state: &Entity<InputState>) -> Self {
        Self::build(Source::View(state.clone()))
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.leading = Some(icon);
        self
    }
    /// Something before the text, inside the field.
    pub fn prefix(mut self, element: impl IntoElement) -> Self {
        self.prefix = Some(element.into_any_element());
        self
    }
    /// Something after the text, inside the field, such as a unit or a small button.
    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_any_element());
        self
    }
    pub fn small(mut self) -> Self {
        self.height = height::SMALL;
        self.corner = px(8.);
        self
    }
    pub fn large(mut self) -> Self {
        self.height = height::LARGE;
        self
    }
    /// Without a width the field fills what it is given.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// Shows a button that empties the field.
    pub fn clearable(mut self) -> Self {
        self.clearable = true;
        self
    }
    /// Escape empties the field first and only then closes what the field is in.
    pub fn escape_clears(mut self) -> Self {
        self.escape_clears = true;
        self
    }
    /// Has the keyboard when it first appears.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }
    /// Hides what is typed, with a button to show it.
    pub fn password(mut self) -> Self {
        self.password = true;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn max_length(mut self, characters: usize) -> Self {
        self.max_length = Some(characters);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The text can be selected and copied but not changed.
    pub fn readonly(mut self) -> Self {
        self.readonly = true;
        self
    }
    /// Shows that the entry is being worked on.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    /// Why the entry is wrong. Replaces the hint.
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error;
        self
    }
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    /// Called with every change.
    pub fn on_change(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.handlers.change = Some(Rc::new(handler));
        self
    }
    /// Called when the text was changed and the user presses Enter or leaves the field.
    pub fn on_commit(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.handlers.commit = Some(Rc::new(handler));
        self
    }
    /// Rewrites a finished entry, for numbers and colours. `None` takes the entry back.
    pub(crate) fn normalize(mut self, normalize: impl Fn(&str) -> Option<SharedString> + 'static) -> Self {
        self.handlers.normalize = Some(Rc::new(normalize));
        self.handlers.holds = true;
        self
    }
    /// Uses the state a wrapping control got from [`kept`](Self::kept).
    pub(crate) fn on(mut self, kept: &Entity<Kept>) -> Self {
        self.kept = Some(kept.clone());
        self
    }
    /// The editing state of a control that wraps a field, to write to it.
    pub(crate) fn kept(id: &ElementId, value: &SharedString, window: &mut Window, cx: &mut App) -> Entity<Kept> {
        window.use_keyed_state(part(id, "text"), cx, |window, cx| Kept::new(value, window, cx))
    }
    /// Called on every Enter, changed or not.
    pub fn on_submit(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.handlers.submit = Some(Rc::new(handler));
        self
    }
}

impl Kept {
    fn new(value: &SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
        let events = cx.subscribe_in(&state, window, |this, state, event: &InputEvent, window, cx| {
            let text = state.read(cx).value();
            let handlers = this.handlers.borrow().clone();
            let mut calls: Vec<Handler<SharedString>> = Vec::new();
            match event {
                InputEvent::Change => calls.extend(handlers.change),
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    if text != this.committed {
                        let text = match &handlers.normalize {
                            Some(normalize) => normalize(&text).unwrap_or_else(|| this.committed.clone()),
                            None => text.clone(),
                        };
                        if text != state.read(cx).value() {
                            state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                        }
                        if text != this.committed {
                            this.settle(text, cx);
                            calls.extend(handlers.commit);
                        }
                    }
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        calls.extend(handlers.submit);
                    }
                }
                InputEvent::Focus => this.committed = text.clone(),
            }
            let text = state.read(cx).value();
            if !calls.is_empty() {
                window.defer(cx, move |window, cx| calls.iter().for_each(|call| call(&text, window, cx)));
            }
        });
        Self {
            state,
            given: value.clone(),
            committed: value.clone(),
            settled: None,
            handlers: Rc::default(),
            _events: events,
        }
    }

    /// Notes what the user settled on, and looks at the view's value again a while later.
    fn settle(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.committed = text;
        if self.handlers.borrow().holds {
            self.settled = Some(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// Writes a value as if the user had typed and confirmed it.
    pub(crate) fn put(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
        self.settle(text, cx);
        cx.notify();
    }
}

/// The kept state of the field `id`, brought up to date with what the view hands in.
fn update_kept(
    kept: &Entity<Kept>,
    value: SharedString,
    handlers: Handlers,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let holds = handlers.holds;
    let (state, stale, settled) = {
        let kept = kept.read(cx);
        *kept.handlers.borrow_mut() = handlers;
        (kept.state.clone(), kept.given != value, kept.settled)
    };
    let differs = state.read(cx).value() != value;
    let held = holds && differs && settled.is_some_and(|since| since.elapsed() < SETTLE);
    if (stale || (holds && differs && settled.is_some())) && !held {
        if differs {
            state.update(cx, |state, cx| state.set_value(value.clone(), window, cx));
        }
        kept.update(cx, |kept, _| {
            kept.given = value.clone();
            kept.committed = value;
            kept.settled = None;
        });
    }
    state
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let (id, state) = match self.source {
            Source::Own { id, value } => {
                let kept = self.kept.unwrap_or_else(|| Self::kept(&id, &value, window, cx));
                let state = update_kept(&kept, value, self.handlers, window, cx);
                (id, state)
            }
            Source::View(state) => (ElementId::from(("field", state.entity_id())), state),
        };
        let ready = window.use_keyed_state(part(&id, "setup"), cx, |_, _| false);
        if !*ready.read(cx) {
            ready.update(cx, |ready, _| *ready = true);
            state.update(cx, |state, cx| {
                if self.password {
                    state.set_masked(true, window, cx);
                }
                state.set_clean_on_escape(self.escape_clears);
                if let Some(limit) = self.max_length {
                    state.set_validator(move |text, _| text.chars().count() <= limit, cx);
                }
            });
            if self.autofocus {
                // It is in the window only after this frame.
                let state = state.clone();
                window.on_next_frame(move |window, cx| state.update(cx, |state, cx| state.focus(window, cx)));
            }
        }
        if let Some(placeholder) = self.placeholder
            && *state.read(cx).presentation().placeholder() != placeholder
        {
            state.update(cx, |state, cx| state.set_placeholder(placeholder, window, cx));
        }
        let (focus, masked, filled) = {
            let state = state.read(cx);
            (state.focus_handle(cx), state.presentation().is_masked(), state.text().len() > 0)
        };
        if self.search {
            register_search(&focus, window, cx);
        }
        let look = Frame {
            focused: focus.is_focused(window) && !self.disabled,
            invalid: self.error.is_some(),
            disabled: self.disabled,
        };
        let small = self.height <= height::SMALL;
        let inner = self.height - px(2.);
        let button = inner - px(if small { 4. } else { 8. });
        let edge = px(if small { 9. } else { 11. });
        let icon_size = px(if small { 14. } else { 15. });
        let clears = self.clearable && filled && !self.disabled && !self.readonly;
        let ends_with_button = clears || self.password || self.busy;
        let input = Input::new(&state)
            .appearance(false)
            .disabled(self.disabled)
            .readonly(self.readonly)
            .with_size(Size::Small)
            .when(self.mono, |input| input.font_family(FONT_MONO));
        let input =
            Styled::h(input, inner).px(px(0.)).py(px(0.)).text_size(if small { text::SMALL } else { text::BODY });
        let mut field = frame(id, look, self.corner, &tokens)
            .h(self.height)
            .w_full()
            .items_center()
            .gap(px(7.))
            .pl(edge)
            .pr(if ends_with_button { px(4.) } else { edge })
            .children(self.leading.map(|name| icon(name, icon_size, tokens.fg3)))
            .children(self.prefix)
            .child(div().flex_1().min_w_0().h_full().child(input))
            .children(self.suffix);
        if self.busy {
            field = field.child(div().px(px(5.)).child(Spinner::new().color(tokens.fg3)));
        }
        if clears {
            let state = state.clone();
            let label = t!("common.actions.clear");
            field = field.child(IconButton::new("clear", Lucide::X, label).size(button).on_click(move |_, window, cx| {
                state.update(cx, |state, cx| {
                    state.clean(window, cx);
                    state.focus(window, cx);
                });
            }));
        }
        if self.password {
            let state = state.clone();
            let (name, label) = if masked {
                (Lucide::Eye, t!("desktop.fields.show"))
            } else {
                (Lucide::EyeOff, t!("desktop.fields.hide"))
            };
            field = field.child(IconButton::new("reveal", name, label).size(button).on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.set_masked(!masked, window, cx));
            }));
        }
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .map(|column| match self.width {
                Some(width) => column.w(width).flex_none(),
                None => column.w_full(),
            })
            .child(field)
            .children(remark(self.error, self.hint, &tokens))
    }
}

/// A field that filters what is on the page. Ctrl+F goes there, Escape empties it.
///
/// It is a [`TextField`], so its methods apply.
pub struct SearchField;

impl SearchField {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> TextField {
        Self::search(TextField::new(id, value))
    }
    pub fn of(state: &Entity<InputState>) -> TextField {
        Self::search(TextField::of(state))
    }
    fn search(field: TextField) -> TextField {
        let mut field = field.icon(Lucide::Search).placeholder(t!("common.actions.search")).clearable().escape_clears();
        field.search = true;
        field
    }
}

/// A field for several lines of text.
#[derive(IntoElement)]
pub struct TextArea {
    state: Entity<TextareaState>,
    rows: usize,
    limit: Option<usize>,
    mono: bool,
    disabled: bool,
    readonly: bool,
    error: Option<SharedString>,
    hint: Option<SharedString>,
}

impl TextArea {
    /// The view holds the state: `cx.new(|cx| TextareaState::new(window, cx).default_value(text))`.
    pub fn new(state: &Entity<TextareaState>) -> Self {
        Self {
            state: state.clone(),
            rows: 4,
            limit: None,
            mono: false,
            disabled: false,
            readonly: false,
            error: None,
            hint: None,
        }
    }
    /// How many lines are visible.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }
    /// Allows this many characters and shows how many there are.
    pub fn limit(mut self, characters: usize) -> Self {
        self.limit = Some(characters);
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn readonly(mut self) -> Self {
        self.readonly = true;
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
}

/// Takes away what was typed or pasted beyond the limit, before the cursor, so that the end of the
/// text stays.
fn cut(state: &mut TextareaState, limit: usize, window: &mut Window, cx: &mut Context<TextareaState>) {
    let text = state.value();
    let excess = text.chars().count().saturating_sub(limit);
    if excess == 0 {
        return;
    }
    let (before, after) = text.split_at(state.cursor().min(text.len()));
    let keep = before.char_indices().rev().nth(excess - 1).map_or(0, |(index, _)| index);
    let shortened: String = format!("{}{after}", &before[..keep]).chars().take(limit).collect();
    state.set_value(shortened, window, cx);
    state.set_selected_range(keep..keep, cx);
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let id = ElementId::from(("area", self.state.entity_id()));
        let (rows, limit, state) = (self.rows, self.limit, self.state.clone());
        window.use_keyed_state(part(&id, "setup"), cx, |window, cx| {
            state.update(cx, |state, cx| state.set_rows(rows, cx));
            limit.map(|limit| {
                window.subscribe(&state, cx, move |state, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        state.update(cx, |state, cx| cut(state, limit, window, cx));
                    }
                })
            })
        });
        let (focus, count) = {
            let state = self.state.read(cx);
            (state.focus_handle(cx), self.limit.map(|_| state.text().chars().count()))
        };
        let look = Frame {
            focused: focus.is_focused(window) && !self.disabled,
            invalid: self.error.is_some(),
            disabled: self.disabled,
        };
        let height = px(20.) * self.rows as f32 + px(16.);
        let area = Textarea::new(&self.state)
            .appearance(false)
            .disabled(self.disabled)
            .readonly(self.readonly)
            .h(height - px(2.))
            .text_size(text::BODY)
            .when(self.mono, |area| area.font_family(FONT_MONO));
        let counter = self.limit.zip(count).map(|(limit, count)| {
            div()
                .pt(px(5.))
                .px(px(2.))
                .flex_none()
                .text_size(text::TINY)
                .text_color(if count >= limit { tokens.warning } else { tokens.fg3 })
                .child(format!("{count}/{limit}"))
        });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(frame(id, look, radius::CONTROL, &tokens).w_full().h(height).child(area))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().flex_1().children(remark(self.error, self.hint, &tokens)))
                    .children(counter),
            )
    }
}

/// A label above a control, for forms.
#[derive(IntoElement)]
pub struct Labeled {
    label: SharedString,
    control: AnyElement,
}

impl Labeled {
    pub fn new(label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self { label: label.into(), control: control.into_any_element() }
    }
}

impl RenderOnce for Labeled {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(text::SMALL).text_color(cx.tokens().fg2).child(self.label))
            .child(self.control)
    }
}
