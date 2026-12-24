//! Rows of settings and what surrounds them.
//!
//! ```ignore
//! SettingGroup::new("下载").description("下载的文件先放在这里，再导入。").child(
//!     SettingRow::new("parallel", "同时下载").description("更多不一定更快。").control(
//!         NumberField::new("parallel", 3.).range(1., 8.).on_commit(cx.listener(Self::set_parallel)),
//!     ),
//! )
//! ```

use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, ElementId, FontWeight, Global, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt, canvas, div, point, prelude::FluentBuilder, px,
};
use qaqr_core::t;

use crate::{
    button::IconButton,
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::{Lucide, icon},
    label::{Tone, tooltip},
    menu::Menu,
    motion::{self, animate},
    overlay::popup::{Content, PopupTrigger},
    surface::hairline,
    theme::{FONT_DISPLAY, FONT_MONO, ThemeExt, Tokens, height, radius, text},
};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The head of a page: its title, a line about it, and what can be done with all of it.
#[derive(IntoElement)]
pub struct PageHead {
    title: SharedString,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl PageHead {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), description: None, actions: Vec::new() }
    }
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    /// Further actions behind a button with three dots.
    pub fn menu(self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.action(IconButton::new("page-menu", Lucide::Ellipsis, t!("common.actions.more")).menu(build).align_end())
    }
}

impl RenderOnce for PageHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .font_family(FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child(self.title),
                    )
                    .children(self.description.map(|line| explanation(line, tokens))),
            )
            .children(self.actions)
    }
}

/// A page title that opens a menu: which part of the library the page shows.
#[derive(IntoElement)]
pub struct TitleMenu {
    id: ElementId,
    title: SharedString,
    popup: Option<Content>,
}

impl TitleMenu {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self { id: id.into(), title: title.into(), popup: None }
    }
    pub fn menu(mut self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.popup = Some(Content::Menu(Rc::new(build)));
        self
    }
    /// Opens a panel with any content, such as a list to search in.
    /// [`close_popup`](crate::menu::close_popup) closes it.
    pub fn popover<E: IntoElement>(mut self, content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        let render = Rc::new(move |window: &mut Window, cx: &mut App| content(window, cx).into_any_element());
        self.popup = Some(Content::Panel { render, focus: None });
        self
    }
}

impl RenderOnce for TitleMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let trigger = PopupTrigger::of(&self.id, window, cx);
        if let Some(content) = self.popup {
            trigger.content(content);
        }
        let open = trigger.is_open();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(open)
            .relative()
            .control(&focus)
            // The fill is larger than the text, the text stays in line with what is below.
            .ml(px(-8.))
            .px(px(8.))
            .h(height::CONTROL)
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .hover(|style| style.bg(tokens.control))
            .when(open, |title| title.bg(tokens.control_hover))
            .font_family(FONT_DISPLAY)
            .text_size(text::TITLE)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens.fg)
            .child(div().min_w_0().truncate().child(self.title))
            .child(icon(Lucide::ChevronDown, px(16.), tokens.fg3))
            .child(trigger.measure())
            .child(focus_ring(&focus, radius::CONTROL, &tokens))
            .on_click(move |_, window, cx| trigger.toggle(window, cx))
    }
}

/// How long a sought row is marked, and how long the page may take to draw it.
const MARKED: Duration = Duration::from_millis(1800);
const PATIENCE: Duration = Duration::from_secs(6);

struct Sought {
    title: SharedString,
    scroll: ScrollHandle,
    asked: Instant,
    /// When it was drawn for the first time.
    found: Rc<Cell<Option<Instant>>>,
}

impl Global for Sought {}

/// Brings the row or group with this title into view and marks it for a moment. The page may still
/// be reading what it shows.
pub fn seek(title: impl Into<SharedString>, scroll: &ScrollHandle, cx: &mut App) {
    let (title, scroll) = (title.into(), scroll.clone());
    cx.set_global(Sought { title, scroll, asked: Instant::now(), found: Rc::default() });
    cx.refresh_windows();
}

/// The mark behind a sought row, whose element is `relative`.
fn mark(title: &SharedString, window: &mut Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let sought = cx.try_global::<Sought>().filter(|sought| sought.title == *title)?;
    let found = sought.found.clone();
    let age = match found.get() {
        Some(since) => since.elapsed(),
        None if sought.asked.elapsed() > PATIENCE => return None,
        None => Duration::ZERO,
    };
    if age >= MARKED {
        return None;
    }
    window.request_animation_frame();
    let left = (MARKED - age).as_secs_f32();
    let scroll = sought.scroll.clone();
    let place = canvas(
        move |bounds, window, _| {
            if found.replace(found.get().or_else(|| Some(Instant::now()))).is_some() {
                return;
            }
            let (view, offset) = (scroll.bounds(), scroll.offset());
            let room = px(90.);
            if view.size.height > px(0.) && (bounds.top() < view.top() + room || bounds.bottom() > view.bottom() - room) {
                let down = offset.y - (bounds.top() - view.top()) + room + px(30.);
                scroll.set_offset(point(offset.x, down.min(px(0.))));
                window.request_animation_frame();
            }
        },
        |_, (), _, _| (),
    );
    Some(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-12.))
            .right(px(-12.))
            .rounded(radius::CONTROL)
            .bg(cx.tokens().accent_soft)
            .opacity((left / 0.5).min(1.))
            .child(place.absolute().inset_0()),
    )
}

fn explanation(line: SharedString, tokens: &Tokens) -> Div {
    div().line_height(px(18.)).text_size(text::SMALL).text_color(tokens.fg3).child(line)
}

/// Settings that belong together, with hairlines between them.
#[derive(IntoElement)]
pub struct SettingGroup {
    title: Option<SharedString>,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
    rows: Vec<AnyElement>,
}

impl SettingGroup {
    pub fn new(title: impl Into<SharedString>) -> Self {
        let title: SharedString = title.into();
        Self {
            title: (!title.is_empty()).then_some(title),
            description: None,
            actions: Vec::new(),
            rows: Vec::new(),
        }
    }
    /// One line about the whole group.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// Something at the right of the title that concerns the whole group.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for SettingGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for SettingGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let mark = self.title.as_ref().and_then(|title| mark(title, window, cx));
        let headed = self.title.is_some() || !self.actions.is_empty() || self.description.is_some();
        let first = !headed;
        div()
            .w_full()
            .flex()
            .flex_col()
            .when(headed, |group| {
                group.child(
                    div()
                        .relative()
                        .children(mark)
                        .min_h(px(28.))
                        .pb(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(self.title.map(|title| {
                                    div()
                                        .text_size(text::LARGE)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.fg)
                                        .child(title)
                                }))
                                .children(self.description.map(|line| explanation(line, &tokens))),
                        )
                        .children(self.actions),
                )
            })
            .children(self.rows.into_iter().enumerate().map(|(index, row)| {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(index > 0 || !first, |cell| cell.child(hairline(&tokens)))
                    .child(row)
            }))
    }
}

/// One setting: what it is at the left, its control at the right.
///
/// Where the control does not fit beside the text it moves below it.
#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    badge: Option<AnyElement>,
    description: Option<SharedString>,
    note: Option<(Tone, SharedString)>,
    control: Vec<AnyElement>,
    stacked: bool,
    disabled: bool,
    details: Vec<AnyElement>,
}

impl SettingRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            badge: None,
            description: None,
            note: None,
            control: Vec::new(),
            stacked: false,
            disabled: false,
            details: Vec::new(),
        }
    }
    /// A small mark after the title.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }
    /// One line of explanation, where the title is not enough.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// The present state, in the colour that says how it is.
    pub fn note(mut self, tone: Tone, text: impl Into<SharedString>) -> Self {
        self.note = Some((tone, text.into()));
        self
    }
    /// What changes the setting. Several are put side by side.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control.push(control.into_any_element());
        self
    }
    /// Puts the control below the text, as wide as the row.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }
    /// Dims the text. The control has its own `disabled`.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// What a setting opens up to, below the row.
impl ParentElement for SettingRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.details.extend(elements);
    }
}

impl RenderOnce for SettingRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let mark = mark(&self.title, window, cx);
        let stacked = self.stacked;
        let words = div()
            .flex_1()
            .min_w(px(if stacked { 0. } else { 180. }))
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(self.disabled, |words| words.opacity(0.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .line_height(px(20.))
                    .text_size(text::BODY)
                    .text_color(tokens.fg)
                    .child(div().min_w_0().child(self.title))
                    .children(self.badge),
            )
            .children(self.description.map(|line| explanation(line, &tokens)))
            .children(self.note.map(|(tone, line)| {
                let color = tone.color(&tokens);
                div()
                    .pt(px(2.))
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .line_height(px(18.))
                    .text_size(text::SMALL)
                    .text_color(color)
                    .child(
                        div()
                            .h(px(18.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .child(icon(crate::feedback::tone_icon(tone), px(13.), color)),
                    )
                    .child(div().min_w_0().child(line))
            }));
        let control = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .map(|control| if stacked { control.w_full() } else { control.flex_none().max_w_full() })
            .children(self.control);
        div()
            .id(self.id)
            .relative()
            .children(mark)
            .w_full()
            .min_h(px(52.))
            .py(px(10.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(10.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap_x(px(16.))
                    .gap_y(px(8.))
                    .map(|line| if stacked { line.flex_col() } else { line.flex_wrap().items_center() })
                    .child(words)
                    .child(control),
            )
            .children(self.details)
    }
}

/// A folder or file: where it is, and buttons to open, change or forget it.
#[derive(IntoElement)]
pub struct PathRow {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    note: Option<(Tone, SharedString)>,
    path: Option<SharedString>,
    placeholder: SharedString,
    busy: bool,
    on_open: Option<Handler>,
    on_choose: Option<Handler>,
    on_clear: Option<Handler>,
    actions: Vec<AnyElement>,
}

impl PathRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, path: Option<&Path>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            note: None,
            path: path.filter(|path| !path.as_os_str().is_empty()).map(|path| path.display().to_string().into()),
            placeholder: t!("common.status.unset").into(),
            busy: false,
            on_open: None,
            on_choose: None,
            on_clear: None,
            actions: Vec::new(),
        }
    }
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    pub fn note(mut self, tone: Tone, text: impl Into<SharedString>) -> Self {
        self.note = Some((tone, text.into()));
        self
    }
    /// What stands there without a path.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
    /// Shows that a new place is being looked at.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }
    pub fn on_choose(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }
    /// A further button at the end of the line.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

/// A path as a line in the monospaced font. A long one keeps its end, the full one is the tooltip.
#[derive(IntoElement)]
pub struct PathText {
    path: SharedString,
}

impl PathText {
    /// Paths put together from several sources may hold slashes, so they are written the Windows way.
    pub fn new(path: impl Into<SharedString>) -> Self {
        let path: SharedString = path.into();
        Self { path: if path.contains('/') { path.replace('/', "\\").into() } else { path } }
    }
}

impl RenderOnce for PathText {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("path")
            .min_w_0()
            .flex_1()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis_start()
            .font_family(FONT_MONO)
            .text_size(text::SMALL)
            .tooltip(tooltip(self.path.clone()))
            .child(self.path)
    }
}

impl RenderOnce for PathRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let known = self.path.is_some();
        let button = |id: &'static str, name: Lucide, label: String, handler: Option<Handler>, disabled: bool| {
            handler.map(|handler| {
                IconButton::new(id, name, label)
                    .size(px(26.))
                    .disabled(disabled)
                    .on_click(move |_, window, cx| handler(window, cx))
            })
        };
        let line = div()
            .w_full()
            .min_w_0()
            .h(height::CONTROL)
            .pl(px(11.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(radius::CONTROL)
            .bg(tokens.field)
            .border_1()
            .border_color(tokens.line)
            .text_color(if known { tokens.fg2 } else { tokens.fg3 })
            .child(match self.path {
                Some(path) => PathText::new(path).into_any_element(),
                None => div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text::SMALL)
                    .child(self.placeholder)
                    .into_any_element(),
            })
            .children(button("clear", Lucide::X, t!("common.actions.clear"), self.on_clear, self.busy).filter(|_| known))
            .children(
                button("open", Lucide::FolderOpen, t!("common.actions.open"), self.on_open, false).filter(|_| known),
            )
            .children(
                button("choose", Lucide::Pencil, t!("common.actions.select"), self.on_choose, false)
                    .map(|button| button.loading(self.busy)),
            );
        SettingRow::new(self.id, self.title)
            .stacked()
            .when_some(self.description, SettingRow::description)
            .when_some(self.note, |row, (tone, line)| row.note(tone, line))
            .control(div().w_full().min_w_0().flex().items_center().gap(px(8.)).child(line).children(self.actions))
    }
}

/// A name and its value, only to read.
#[derive(IntoElement)]
pub struct InfoRow {
    title: SharedString,
    value: SharedString,
    tone: Tone,
    mono: bool,
    copyable: bool,
}

impl InfoRow {
    pub fn new(title: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self { title: title.into(), value: value.into(), tone: Tone::Neutral, mono: false, copyable: false }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Shows a button that copies the value.
    pub fn copyable(mut self) -> Self {
        self.copyable = true;
        self
    }
}

impl RenderOnce for InfoRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        let value = self.value.clone();
        div()
            .id(ElementId::Name(self.title.clone()))
            .w_full()
            .min_h(px(36.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(16.))
            .text_size(text::BODY)
            .child(div().flex_none().text_color(tokens.fg2).child(self.title))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .text_right()
                    .text_color(if self.tone == Tone::Neutral { tokens.fg } else { self.tone.color(tokens) })
                    .when(self.mono, |value| value.font_family(FONT_MONO).text_size(text::SMALL))
                    .child(self.value),
            )
            .when(self.copyable, |row| {
                row.child(
                    IconButton::new("copy", Lucide::Copy, t!("common.actions.copy")).small().on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
                    }),
                )
            })
    }
}

/// A line that opens more below it. It remembers by its id whether it is open, unless `open` says.
#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    title: SharedString,
    detail: Option<SharedString>,
    trailing: Option<AnyElement>,
    open: Option<bool>,
    initially: bool,
    on_toggle: Option<Rc<dyn Fn(&bool, &mut Window, &mut App)>>,
    children: Vec<AnyElement>,
}

impl Disclosure {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            trailing: None,
            open: None,
            initially: false,
            on_toggle: None,
            children: Vec::new(),
        }
    }
    /// A quiet word after the title, such as a count.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
    /// The view decides whether it is open; `on_toggle` asks it to change that.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
    pub fn initially_open(mut self) -> Self {
        self.initially = true;
        self
    }
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Disclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let initially = self.initially;
        let kept = window.use_keyed_state(part(&self.id, "open"), cx, |_, _| initially);
        let open = self.open.unwrap_or(*kept.read(cx));
        let turned = animate(part(&self.id, "turn"), if open { 1. } else { 0. }, motion::NORMAL, window, cx);
        let on_toggle = self.on_toggle;
        div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("head")
                    .test_support()
                    .role(Role::Button)
                    .aria_label(self.title.clone())
                    .aria_expanded(open)
                    .relative()
                    .control(&focus)
                    .min_h(px(36.))
                    .mx(px(-8.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(radius::CONTROL)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.hover))
                    .text_size(text::BODY)
                    .text_color(tokens.fg)
                    .child(
                        gpui_kit::svg()
                            .path(Lucide::ChevronRight.path())
                            .flex_none()
                            .size(px(15.))
                            .text_color(tokens.fg3)
                            .with_transformation(gpui_kit::Transformation::rotate(gpui_kit::radians(
                                std::f32::consts::FRAC_PI_2 * turned,
                            ))),
                    )
                    .child(div().min_w_0().truncate().child(self.title))
                    .children(self.detail.map(|detail| {
                        div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(detail)
                    }))
                    .child(div().flex_1())
                    .children(self.trailing)
                    .child(focus_ring(&focus, radius::CONTROL, &tokens))
                    .on_click(move |_, window, cx| {
                        kept.update(cx, |kept, cx| {
                            *kept = !open;
                            cx.notify();
                        });
                        if let Some(handler) = &on_toggle {
                            handler(&!open, window, cx);
                        }
                    }),
            )
            .when(open, |section| {
                section.child(
                    div().w_full().pt(px(4.)).opacity(turned).children(self.children),
                )
            })
    }
}
