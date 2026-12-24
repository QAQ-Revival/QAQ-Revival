//! The parts every page of the window has around it: the header and the bar of pages.

use std::rc::Rc;

use qaqr_core::overlay::window as rules;
use qaqr_ui::{motion, prelude::*};

use crate::{
    state::{Action, OverlayState, pause_hint},
    view::Page,
};

pub const HEADER: Pixels = px(52.);
pub const DOCK: Pixels = px(58.);
/// Buttons are larger than in the manager: they are hit in the middle of a fight.
pub const BUTTON: Pixels = px(36.);

/// Reload, pause, pin and close, at the right end of every header.
pub fn window_controls(state: &Entity<OverlayState>, cx: &App) -> impl IntoElement + use<> {
    let shared = state.read(cx);
    let quick = shared.quick();
    let button = |id: &'static str, icon: Lucide, label: String, act: fn(&mut OverlayState, &mut Window, &mut Context<OverlayState>)| {
        let state = state.clone();
        IconButton::new(id, icon, label)
            .size(BUTTON)
            .on_click(move |_, window, cx| state.update(cx, |state, cx| act(state, window, cx)))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(
            button("reload", Lucide::RefreshCw, t!("desktop.overlay.reload.title"), OverlayState::reload)
                .loading(shared.is_running(Action::Reload)),
        )
        .child(
            button("pause", Lucide::EyeOff, pause_hint(quick), OverlayState::toggle_pause)
                .active(quick.paused)
                .loading(shared.is_running(Action::PauseAll)),
        )
        .child(
            button("pin", Lucide::Pin, t!("overlay.pin.window"), |state, _, cx| state.toggle_pin(cx))
                .active(shared.is_pinned()),
        )
        .child(
            IconButton::new("close", Lucide::X, t!("overlay.actions.close")).size(BUTTON).on_click(|_, _, _| rules::hide()),
        )
}

/// The header of a page: what it is about, and the window's buttons. The window is dragged by it.
pub fn header<L: IntoElement>(
    leading: L,
    title: SharedString,
    note: SharedString,
    state: &Entity<OverlayState>,
    cx: &App,
) -> impl IntoElement + use<L> {
    let tokens = cx.tokens();
    div()
        .h(HEADER)
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .pl(px(14.))
        .pr(px(8.))
        .gap(px(4.))
        .child(
            div()
                .h_full()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .window_control_area(WindowControlArea::Drag)
                .child(leading)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_family(theme::FONT_DISPLAY)
                                .text_size(text::LARGE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .when(!note.is_empty(), |column| {
                            column.child(div().truncate().text_size(text::TINY).text_color(tokens.fg2).child(note))
                        }),
                ),
        )
        .child(window_controls(state, cx))
}

/// One entry of the bar at the foot.
pub struct DockItem {
    pub page: Page,
    pub icon: Lucide,
    pub label: SharedString,
    /// Something to notice there.
    pub marked: bool,
}

/// The pages, at the foot of the window where content scrolls beneath them.
pub fn dock(
    items: Vec<DockItem>,
    current: Page,
    open: Rc<dyn Fn(&Page, &mut Window, &mut App)>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let tokens = cx.tokens().clone();
    let count = items.len().max(1) as f32;
    let position = items.iter().position(|item| item.page == current).unwrap_or(0) as f32;
    let position = motion::animate("dock-place", position, motion::NORMAL, window, cx);
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(DOCK)
        .px(px(6.))
        .bar(&tokens)
        .border_t_1()
        .border_color(tokens.line)
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .bottom(px(5.))
                        .left(relative(position / count))
                        .w(relative(1. / count))
                        .px(px(4.))
                        .child(div().size_full().rounded(px(13.)).bg(tokens.accent_soft2)),
                )
                .children(items.into_iter().map(|item| {
                    let active = item.page == current;
                    let color = if active { tokens.accent_text } else { tokens.fg2 };
                    let (open, page) = (open.clone(), item.page);
                    div()
                        .id(ElementId::Name(format!("dock-{:?}", item.page).into()))
                        .relative()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .cursor_pointer()
                        .text_size(text::TINY)
                        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(color)
                        .when(!active, |tab| tab.hover(|style| style.text_color(tokens.fg)))
                        .child(
                            div().relative().child(icon(item.icon, px(20.), color)).when(item.marked, |place| {
                                place.child(
                                    div()
                                        .absolute()
                                        .top(px(-2.))
                                        .right(px(-4.))
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(tokens.success),
                                )
                            }),
                        )
                        .child(item.label)
                        .on_click(move |_, window, cx| open(&page, window, cx))
                })),
        )
}
