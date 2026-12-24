//! What a program or a long operation wrote, line by line.
//!
//! ```ignore
//! // kept by the view
//! log: LogState::new(cx),
//! // in render; `lines` belongs to the view and only the visible ones are asked for
//! LogView::new("log", &self.log, lines.len(), move |index, _| (lines[index].text.clone(), Tone::Neutral))
//! ```

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, Axis, ElementId, FollowMode, InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
    base::{SelectableText, TextSelectionHandle},
    div, list,
    prelude::FluentBuilder,
    px,
};

use crate::{
    button::IconButton,
    icon::Lucide,
    label::Tone,
    scroll::scrollbar,
    theme::{FONT_MONO, ThemeExt, radius, text},
};

/// Where a log is scrolled to and what is selected in it. It follows the end until the user
/// scrolls up, and again once the user is back there.
#[derive(Clone)]
pub struct LogState {
    list: ListState,
    selection: TextSelectionHandle,
    count: Rc<Cell<usize>>,
}

impl LogState {
    pub fn new(cx: &mut App) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(400.));
        list.set_follow_mode(FollowMode::Tail);
        Self { list, selection: TextSelectionHandle::new(String::new(), cx), count: Rc::default() }
    }

    /// Tells the list how many lines there are. Lines are only added; fewer mean a new log.
    fn sync(&self, count: usize) {
        let known = self.count.replace(count);
        if count > known {
            self.list.splice(known..known, count - known);
            // The last line has more room below it than the others.
            self.list.remeasure_items(known.saturating_sub(1)..known);
        } else if count < known {
            self.list.reset(count);
            self.list.set_follow_mode(FollowMode::Tail);
        }
    }

    pub fn scroll_to_end(&self) {
        self.list.set_follow_mode(FollowMode::Tail);
    }
}

type Line = Rc<dyn Fn(usize, &App) -> (SharedString, Tone)>;

/// Fills its parent. Lines wrap and their text can be selected.
#[derive(IntoElement)]
pub struct LogView {
    id: ElementId,
    state: LogState,
    count: usize,
    line: Line,
}

impl LogView {
    pub fn new(
        id: impl Into<ElementId>,
        state: &LogState,
        count: usize,
        line: impl Fn(usize, &App) -> (SharedString, Tone) + 'static,
    ) -> Self {
        Self { id: id.into(), state: state.clone(), count, line: Rc::new(line) }
    }
}

impl RenderOnce for LogView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        self.state.sync(self.count);
        let Self { id, state, count, line } = self;
        let selection = state.selection.clone();
        let selected = tokens.accent.opacity(0.34);
        let following = state.list.is_following_tail();
        let end = state.clone();
        div()
            .id(id)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(radius::CONTROL)
            .bg(tokens.field)
            .font_family(FONT_MONO)
            .text_size(text::SMALL)
            .line_height(px(18.))
            .child(
                list(state.list.clone(), move |index, _, cx| {
                    let (text, tone) = line(index, cx);
                    let tokens = cx.tokens();
                    let color = if tone == Tone::Neutral { tokens.fg2 } else { tone.color(tokens) };
                    div()
                        .w_full()
                        .px(px(12.))
                        .when(index == 0, |line| line.pt(px(8.)))
                        .pb(px(if index + 1 == count { 10. } else { 2. }))
                        .text_color(color)
                        .child(
                            SelectableText::with_handle(("line", index), selection.clone(), text)
                                .document_order(index as u64)
                                .selection_color(selected),
                        )
                        .into_any_element()
                })
                .size_full(),
            )
            .child(scrollbar("bar", &state.list, Axis::Vertical, cx))
            .when(!following && count > 0, |log| {
                log.child(
                    div().absolute().right(px(18.)).bottom(px(8.)).child(
                        IconButton::new("end", Lucide::ArrowDown, qaqr_core::t!("desktop.logs.toEnd")).small().filled().on_click(
                            move |_, window, _| {
                                end.scroll_to_end();
                                window.refresh();
                            },
                        ),
                    ),
                )
            })
    }
}
