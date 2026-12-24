//! Menus and panels that hang from a control or open at the pointer. Submenus lie above the
//! menu they belong to in the same stack, and so do the menus of controls inside a panel.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, ElementId, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyBinding, MouseButton, MouseDownEvent, ParentElement, Pixels, PlatformInput, Point, ScrollHandle,
    Styled, Window, actions,
    base::{Align, FocusTrapElement, Placement, Positioner},
    canvas, div, point,
    prelude::FluentBuilder,
    px,
};

use super::Overlay;
use crate::{
    focus::part,
    menu::{Menu, MenuItem},
    motion,
    theme::ThemeExt,
    viewer::tell_pointer,
};

actions!(qaqr_popup, [Up, Down, Left, Right, First, Last, Accept, Dismiss]);

const CONTEXT: &str = "QaqrPopup";
/// How long the pointer rests on an entry before its submenu opens, so that moving diagonally into
/// a submenu does not close it.
const SUBMENU_DELAY: Duration = Duration::from_millis(140);
pub(crate) const WINDOW_MARGIN: Pixels = px(8.);

pub(crate) type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;
pub(crate) type PanelBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

#[derive(Clone)]
pub(crate) enum Content {
    Menu(MenuBuilder),
    Panel { render: PanelBuilder, focus: Option<FocusHandle> },
}

pub(super) fn init(cx: &mut App) {
    // The second set wins over the bindings of a text field inside a panel.
    for context in [CONTEXT.to_owned(), format!("{CONTEXT} > Input")] {
        let context = Some(context.as_str());
        cx.bind_keys([
            KeyBinding::new("up", Up, context),
            KeyBinding::new("down", Down, context),
            KeyBinding::new("enter", Accept, context),
            KeyBinding::new("escape", Dismiss, context),
        ]);
    }
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("home", First, context),
        KeyBinding::new("end", Last, context),
        KeyBinding::new("space", Accept, context),
    ]);
    let control = format!("{CONTEXT} > {}", crate::focus::CONTROL);
    cx.bind_keys([
        KeyBinding::new("enter", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("space", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("up", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("down", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("left", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("right", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("home", gpui_kit::NoAction, Some(control.as_str())),
        KeyBinding::new("end", gpui_kit::NoAction, Some(control.as_str())),
    ]);
}

#[derive(Default)]
struct TriggerState {
    bounds: Cell<Bounds<Pixels>>,
    popup: Cell<Option<u64>>,
    content: RefCell<Option<Content>>,
}

/// What a control remembers about the menu or panel it opens. The control hands over the content
/// in every frame, so an open menu always shows the present state.
#[derive(Clone, Default)]
pub struct PopupTrigger {
    state: Rc<TriggerState>,
    align_end: bool,
    match_width: bool,
}

impl PopupTrigger {
    pub(crate) fn of(id: &ElementId, window: &mut Window, cx: &mut App) -> Self {
        let state = window.use_keyed_state(part(id, "popup"), cx, |_, _| Rc::<TriggerState>::default());
        Self { state: state.read(cx).clone(), align_end: false, match_width: false }
    }

    /// Lines the popup up with the right edge of the control.
    pub(crate) fn align_end(mut self, end: bool) -> Self {
        self.align_end = end;
        self
    }

    /// Makes the popup at least as wide as the control.
    pub(crate) fn match_width(mut self) -> Self {
        self.match_width = true;
        self
    }

    pub(crate) fn content(&self, content: Content) {
        *self.state.content.borrow_mut() = Some(content);
    }

    pub(crate) fn is_open(&self) -> bool {
        self.state.popup.get().is_some()
    }

    /// Goes into the control, which must be `relative`, and notes where it is.
    pub(crate) fn measure(&self) -> impl IntoElement + use<> {
        let state = self.state.clone();
        canvas(move |bounds, _, _| state.bounds.set(bounds), |_, _, _, _| {}).absolute().inset_0()
    }

    pub(crate) fn toggle(&self, window: &mut Window, cx: &mut App) {
        let Some(overlay) = Overlay::of(window, cx) else { return };
        if let Some(id) = self.state.popup.get() {
            overlay.update(cx, |overlay, cx| {
                let level = overlay.popups.iter().position(|popup| popup.id == id).unwrap_or_default();
                overlay.close_popups(level, window, cx);
            });
            return;
        }
        let Some(content) = self.state.content.borrow().clone() else { return };
        let origin = Origin::Trigger(self.clone());
        overlay.update(cx, |overlay, cx| overlay.open_popup(origin, content, window, cx));
    }
}

enum Origin {
    Trigger(PopupTrigger),
    Point(Point<Pixels>),
    /// The entry a submenu belongs to.
    Entry(Rc<Cell<Bounds<Pixels>>>),
}

pub(crate) struct Popup {
    id: u64,
    origin: Origin,
    content: Content,
    focus: FocusHandle,
    /// Has the focus again once the popup is closed.
    previous: Option<FocusHandle>,
    pub(super) selected: Option<usize>,
    /// The entry of this menu whose submenu is open.
    expanded: Option<usize>,
    opened: Instant,
    /// Where the entry with the open submenu is.
    entry: Rc<Cell<Bounds<Pixels>>>,
    /// Where it was drawn itself.
    place: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    typed: (String, Instant),
    /// Where the pointer was when the menu opened. An entry that appears beneath it is not chosen
    /// before the pointer moves.
    rest: Point<Pixels>,
}

impl Popup {
    fn content(&self) -> Content {
        match &self.origin {
            Origin::Trigger(trigger) => trigger.state.content.borrow().clone().unwrap_or_else(|| self.content.clone()),
            _ => self.content.clone(),
        }
    }

    fn is_panel(&self) -> bool {
        matches!(self.content, Content::Panel { .. })
    }
}

/// Opens a menu at a place in the window, usually where the pointer is.
pub fn open_menu_at(
    position: Point<Pixels>,
    build: impl Fn(&mut Window, &mut App) -> Menu + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(overlay) = Overlay::of(window, cx) else { return };
    let content = Content::Menu(Rc::new(build));
    overlay.update(cx, |overlay, cx| overlay.open_popup(Origin::Point(position), content, window, cx));
}

/// Closes the open menu or panel, for a panel whose content decides when it is done.
pub fn close_popup(window: &mut Window, cx: &mut App) {
    if let Some(overlay) = Overlay::of(window, cx) {
        overlay.update(cx, |overlay, cx| overlay.close_popups(0, window, cx));
    }
}

impl Overlay {
    /// The topmost popup is a menu, not a panel, whose controls have hints of their own.
    pub(crate) fn is_menu_open(window: &Window, cx: &App) -> bool {
        let overlay = Self::of(window, cx);
        overlay.is_some_and(|overlay| matches!(overlay.read(cx).popups.last().map(Popup::content), Some(Content::Menu(_))))
    }

    /// The level above the panel that is open below `level`, or the lowest one.
    fn above_panel(&self, level: usize) -> usize {
        self.popups[..level].iter().rposition(Popup::is_panel).map_or(0, |panel| panel + 1)
    }

    /// While a panel is open only its own controls can be reached, so what they open lies above it.
    fn open_popup(&mut self, origin: Origin, content: Content, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popups(self.above_panel(self.popups.len()), window, cx);
        let id = self.next_id();
        // The whole stack has one focus.
        let focus = self.popups.first().map_or_else(|| cx.focus_handle(), |lowest| lowest.focus.clone());
        let previous = window.focused(cx);
        match &content {
            Content::Panel { focus: Some(inner), .. } => {
                // The panel is in the window only after the next frame.
                let inner = inner.clone();
                window.focus(&focus, cx);
                window.on_next_frame(move |window, cx| window.focus(&inner, cx));
            }
            _ => window.focus(&focus, cx),
        }
        if let Origin::Trigger(trigger) = &origin {
            trigger.state.popup.set(Some(id));
        }
        self.popups.push(Popup {
            id,
            origin,
            content,
            focus,
            previous,
            selected: None,
            expanded: None,
            opened: Instant::now(),
            entry: Rc::default(),
            place: Rc::default(),
            scroll: ScrollHandle::new(),
            typed: (String::new(), Instant::now()),
            rest: window.mouse_position(),
        });
        cx.notify();
        tell_pointer(window);
    }

    fn open_submenu(&mut self, level: usize, index: usize, build: MenuBuilder, selected: Option<usize>, cx: &mut Context<Self>) {
        if self.popups.get(level).is_some_and(|popup| popup.expanded == Some(index)) {
            if selected.is_some() {
                self.select(level + 1, selected, cx);
            }
            return;
        }
        self.popups.truncate(level + 1);
        let id = self.next_id();
        let Some(parent) = self.popups.get_mut(level) else { return };
        parent.expanded = Some(index);
        let popup = Popup {
            id,
            origin: Origin::Entry(parent.entry.clone()),
            content: Content::Menu(build),
            focus: parent.focus.clone(),
            previous: None,
            selected,
            expanded: None,
            opened: Instant::now(),
            entry: Rc::default(),
            place: Rc::default(),
            scroll: ScrollHandle::new(),
            typed: (String::new(), Instant::now()),
            // It opens beside the pointer, which is moving.
            rest: Point::default(),
        };
        self.popups.push(popup);
        cx.notify();
    }

    /// Closes the popups from `level` upwards.
    pub(crate) fn close_popups(&mut self, level: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.popups.len() <= level {
            return;
        }
        self.hover = None;
        if let Some(parent) = level.checked_sub(1).and_then(|parent| self.popups.get_mut(parent)) {
            parent.expanded = None;
        }
        let focused = self.popups[level].focus.contains_focused(window, cx);
        let mut previous = None;
        for popup in self.popups.drain(level..) {
            if let Origin::Trigger(trigger) = &popup.origin {
                trigger.state.popup.set(None);
            }
            previous = previous.or(popup.previous);
        }
        if focused && let Some(previous) = previous {
            window.focus(&previous, cx);
        }
        cx.notify();
    }

    fn select(&mut self, level: usize, index: Option<usize>, cx: &mut Context<Self>) {
        if let Some(popup) = self.popups.get_mut(level)
            && popup.selected != index
        {
            popup.selected = index;
            if let Some(index) = index {
                popup.scroll.scroll_to_item(index);
            }
            cx.notify();
        }
    }

    fn hovered(
        &mut self,
        level: usize,
        index: usize,
        submenu: Option<MenuBuilder>,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(popup) = self.popups.get_mut(level) else { return };
        if popup.selected == Some(index) || popup.rest == pointer {
            return;
        }
        popup.selected = Some(index);
        for deeper in &mut self.popups[level + 1..] {
            deeper.selected = None;
        }
        cx.notify();
        let id = self.popups[level].id;
        self.hover = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SUBMENU_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                let still = this.popups.get(level).is_some_and(|popup| popup.id == id && popup.selected == Some(index));
                if !still {
                    return;
                }
                match submenu {
                    Some(build) => this.open_submenu(level, index, build, None, cx),
                    None if this.popups.len() > level + 1 => {
                        this.popups.truncate(level + 1);
                        this.popups[level].expanded = None;
                        cx.notify();
                    }
                    None => {}
                }
            });
        }));
    }

    /// The menu the keyboard acts on: the deepest one with a chosen entry.
    fn active_level(&self) -> usize {
        self.popups.iter().rposition(|popup| popup.selected.is_some()).unwrap_or(self.popups.len().saturating_sub(1))
    }

    pub(super) fn render_popups(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let focus = self.popups.first()?.focus.clone();
        let this = cx.entity();
        let count = self.popups.len();
        let mut surfaces = Vec::with_capacity(count);
        for level in 0..count {
            surfaces.push(self.render_popup(level, window, cx));
        }
        let on = |act: fn(&Entity<Overlay>, &mut Window, &mut App)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| act(&this, window, cx)
        };
        let (up, down, first, last) = (on(up), on(down), on(first), on(last));
        let (left, right, accept, dismiss) = (on(left), on(right), on(accept), on(dismiss));
        let typing = this.clone();
        // A menu above a panel lies on a sheet of its own, so that a press on the panel closes the menu alone.
        let mut stack = Vec::with_capacity(count + 1);
        for (level, surface) in surfaces.into_iter().enumerate() {
            if level == 0 || self.popups[level - 1].is_panel() {
                let outside = this.clone();
                let sheet = div().id(("popup-outside", level)).absolute().inset_0().occlude();
                stack.push(
                    sheet
                        .on_any_mouse_down(move |event, window, cx| {
                            cx.stop_propagation();
                            outside.update(cx, |overlay, cx| {
                                let lower = &overlay.popups[..level.min(overlay.popups.len())];
                                let hit = lower.iter().rposition(|popup| popup.place.get().contains(&event.position));
                                overlay.close_popups(hit.map_or(0, |hit| hit + 1), window, cx);
                            });
                            if event.button == MouseButton::Right {
                                press_again(event.clone(), window);
                            }
                        })
                        .into_any_element(),
                );
            }
            stack.push(surface);
        }
        Some(
            div()
                .id("popups")
                .absolute()
                .inset_0()
                .key_context(CONTEXT)
                .on_action(move |_: &Up, window, cx| up(window, cx))
                .on_action(move |_: &Down, window, cx| down(window, cx))
                .on_action(move |_: &First, window, cx| first(window, cx))
                .on_action(move |_: &Last, window, cx| last(window, cx))
                .on_action(move |_: &Left, window, cx| left(window, cx))
                .on_action(move |_: &Right, window, cx| right(window, cx))
                .on_action(move |_: &Accept, window, cx| accept(window, cx))
                .on_action(move |_: &Dismiss, window, cx| dismiss(window, cx))
                .on_key_down(move |event, window, cx| {
                    if let Some(text) = event.keystroke.key_char.as_deref().filter(|_| !event.keystroke.modifiers.modified())
                    {
                        type_ahead(&typing, text, window, cx);
                    }
                })
                .children(stack)
                .focus_trap("popups", &focus)
                .into_any_element(),
        )
    }

    fn render_popup(&mut self, level: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let popup = &self.popups[level];
        let content = popup.content();
        let id = popup.id;
        let place = popup.place.clone();
        let progress = motion::progress(popup.opened, motion::QUICK, cx);
        if progress < 1. {
            window.request_animation_frame();
        }
        let shown = motion::ease_out(progress);
        let (positioner, min_width) = match &popup.origin {
            Origin::Trigger(trigger) => {
                let bounds = trigger.state.bounds.get();
                (
                    Positioner::side(bounds)
                        .placement(Placement::Bottom)
                        .align(if trigger.align_end { Align::End } else { Align::Start })
                        .offset(px(5.)),
                    trigger.match_width.then_some(bounds.size.width),
                )
            }
            Origin::Point(position) => (Positioner::corner(Anchor::TopLeft, *position + point(px(1.), px(1.))), None),
            Origin::Entry(entry) => {
                // The first entry of the submenu lines up with the entry it belongs to.
                let mut bounds = entry.get();
                bounds.origin.y -= Menu::PADDING + px(1.);
                (
                    Positioner::side(bounds).placement(Placement::Right).align(Align::Start).offset(Menu::PADDING + px(2.)),
                    None,
                )
            }
        };
        let inner = match content {
            Content::Menu(build) => {
                let menu = build(window, cx);
                let popup = &self.popups[level];
                menu.render(
                    crate::menu::Shown {
                        overlay: this,
                        level,
                        selected: popup.selected,
                        expanded: popup.expanded,
                        entry: popup.entry.clone(),
                        scroll: popup.scroll.clone(),
                        min_width,
                    },
                    window,
                    cx,
                )
            }
            Content::Panel { render, .. } => {
                let tokens = cx.tokens().clone();
                let panel = render(window, cx);
                crate::surface::Surface::glass(div(), &tokens, px(14.))
                    .when_some(min_width, |panel, width| panel.min_w(width))
                    .child(panel)
                    .into_any_element()
            }
        };
        positioner
            .margin(WINDOW_MARGIN)
            .child(
                div()
                    .id(("popup", id))
                    .occlude()
                    .opacity(shown)
                    .pt(px(-4.) * (1. - shown) + px(4.))
                    .mt(px(-4.))
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0())
                    .child(inner),
            )
            .into_any_element()
    }
}

/// Sends the press that closed a menu to what lies beneath it, so that a right click opens the
/// menu there at once.
fn press_again(event: MouseDownEvent, window: &mut Window) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            window.dispatch_event(PlatformInput::MouseDown(event), cx);
        });
        window.refresh();
    });
}

fn menu_at(overlay: &Entity<Overlay>, level: usize, window: &mut Window, cx: &mut App) -> Option<Menu> {
    match overlay.read(cx).popups.get(level)?.content() {
        Content::Menu(build) => Some(build(window, cx)),
        Content::Panel { .. } => None,
    }
}

fn step(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App, find: impl Fn(&Menu, Option<usize>) -> Option<usize>) {
    let level = overlay.read(cx).active_level();
    let Some(menu) = menu_at(overlay, level, window, cx) else { return cx.propagate() };
    let selected = overlay.read(cx).popups.get(level).and_then(|popup| popup.selected);
    if let Some(index) = find(&menu, selected) {
        overlay.update(cx, |overlay, cx| {
            overlay.popups.truncate(level + 1);
            overlay.popups[level].expanded = None;
            overlay.select(level, Some(index), cx);
        });
    }
}

fn up(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    step(overlay, window, cx, |menu, selected| menu.previous(selected));
}

fn down(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    step(overlay, window, cx, |menu, selected| menu.next(selected));
}

fn first(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    step(overlay, window, cx, |menu, _| menu.next(None));
}

fn last(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    step(overlay, window, cx, |menu, _| menu.previous(None));
}

fn left(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    let level = overlay.read(cx).active_level();
    if menu_at(overlay, level, window, cx).is_none() {
        cx.propagate();
    } else if level > 0 {
        overlay.update(cx, |overlay, cx| overlay.close_popups(level, window, cx));
    }
}

fn right(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    let level = overlay.read(cx).active_level();
    let Some(menu) = menu_at(overlay, level, window, cx) else { return cx.propagate() };
    let Some(index) = overlay.read(cx).popups[level].selected else { return };
    if let Some(build) = menu.item_at(index).and_then(|item| item.submenu_builder()) {
        let first = build(window, cx).next(None);
        overlay.update(cx, |overlay, cx| overlay.open_submenu(level, index, build, first, cx));
    }
}

fn accept(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    let level = overlay.read(cx).active_level();
    let Some(menu) = menu_at(overlay, level, window, cx) else { return cx.propagate() };
    let Some(index) = overlay.read(cx).popups[level].selected else { return };
    if let Some(item) = menu.into_item(index) {
        choose(overlay, level, index, item, true, &ClickEvent::default(), window, cx);
    }
}

fn dismiss(overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) {
    let level = overlay.read(cx).popups.len().saturating_sub(1);
    overlay.update(cx, |overlay, cx| overlay.close_popups(level, window, cx));
}

fn type_ahead(overlay: &Entity<Overlay>, text: &str, window: &mut Window, cx: &mut App) {
    let level = overlay.read(cx).active_level();
    let Some(menu) = menu_at(overlay, level, window, cx) else { return };
    let text = text.to_lowercase();
    overlay.update(cx, |overlay, cx| {
        let popup = &mut overlay.popups[level];
        if popup.typed.1.elapsed() > Duration::from_millis(900) {
            popup.typed.0.clear();
        }
        popup.typed.0.push_str(&text);
        popup.typed.1 = Instant::now();
        if let Some(index) = menu.starting_with(&popup.typed.0, popup.selected) {
            overlay.select(level, Some(index), cx);
        }
    });
}

/// Carries out an entry. The menu is closed first, so the action may open something itself. A panel below it stays.
#[allow(clippy::too_many_arguments)]
pub(crate) fn choose(
    overlay: &Entity<Overlay>,
    level: usize,
    index: usize,
    item: MenuItem,
    keyboard: bool,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut App,
) {
    if item.is_disabled() {
        return;
    }
    if let Some(build) = item.submenu_builder() {
        let first = if keyboard { build(window, cx).next(None) } else { None };
        overlay.update(cx, |overlay, cx| {
            overlay.select(level, Some(index), cx);
            overlay.open_submenu(level, index, build, first, cx);
        });
        return;
    }
    if !item.keeps_open() {
        overlay.update(cx, |overlay, cx| overlay.close_popups(overlay.above_panel(level), window, cx));
    }
    if let Some(handler) = item.handler() {
        handler(event, window, cx);
    }
    window.refresh();
}

pub(crate) fn hover(
    overlay: &Entity<Overlay>,
    level: usize,
    index: usize,
    submenu: Option<MenuBuilder>,
    pointer: Point<Pixels>,
    cx: &mut App,
) {
    overlay.update(cx, |overlay, cx| overlay.hovered(level, index, submenu, pointer, cx));
}
