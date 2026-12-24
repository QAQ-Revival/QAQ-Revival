//! Dialogs and sheets on top of a window, and the queue of its questions.

use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyBinding,
    MouseButton, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window, actions,
    base::FocusTrapElement, div, prelude::FluentBuilder, px,
};
use qaqr_core::t;

use super::{NARROW, Overlay};
use crate::{
    button::{Button, ButtonKind, IconButton},
    check::Checkbox,
    dialog::{Answer, DialogButton, Handler, Parts, Question, Shape},
    icon::{Lucide, icon},
    label::Tone,
    motion,
    scroll::ScrollPage,
    surface::{Surface, hairline},
    theme::{FONT_DISPLAY, ThemeExt, Tokens, radius, text},
    viewer::tell_pointer,
};

actions!(qaqr_layer, [Accept, Dismiss]);

const CONTEXT: &str = "QaqrLayer";
const LEAVING: Duration = Duration::from_millis(150);
/// How much of the page a sheet leaves visible.
const SHEET_REST: f32 = 160.;

pub(super) fn init(cx: &mut App) {
    let control = format!("{CONTEXT} > {}", crate::focus::CONTROL);
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
        KeyBinding::new("enter", Accept, Some(CONTEXT)),
        KeyBinding::new("enter", gpui_kit::NoAction, Some(control.as_str())),
    ]);
}

pub(crate) enum Content {
    Parts(Parts),
    Question(Question),
}

/// The questions still to be asked. One is shown at a time.
#[derive(Default)]
pub(crate) struct Questions {
    waiting: VecDeque<Question>,
    shown: Option<u64>,
}

pub(crate) struct Layer {
    id: u64,
    content: Content,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    opened: Instant,
    leaving: Option<Instant>,
    /// The answer that is being carried out.
    busy: Option<usize>,
    error: Option<SharedString>,
    checked: Rc<Cell<bool>>,
}

impl Overlay {
    pub(crate) fn open_layer(&mut self, content: Content, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.close_popups(0, window, cx);
        let id = self.next_id();
        let focus = cx.focus_handle();
        let previous = window.focused(cx);
        window.focus(&focus, cx);
        if let Content::Parts(Parts { focus: Some(first), .. }) = &content {
            // It is in the window only after the next frame.
            let first = first.clone();
            window.on_next_frame(move |window, cx| window.focus(&first, cx));
        }
        self.layers.push(Layer {
            id,
            content,
            focus,
            previous,
            opened: Instant::now(),
            leaving: None,
            busy: None,
            error: None,
            checked: Rc::default(),
        });
        cx.notify();
        tell_pointer(window);
        id
    }

    pub(crate) fn is_layer_open(&self, id: u64) -> bool {
        self.layers.iter().any(|layer| layer.id == id && layer.leaving.is_none())
    }

    /// How many layers, counted from the lowest, were opened before `since`.
    pub(super) fn opened_before(&self, since: Instant) -> usize {
        self.layers.iter().take_while(|layer| layer.opened < since).count()
    }

    pub(crate) fn has_sheet(&self) -> bool {
        self.layers.iter().any(|layer| {
            layer.leaving.is_none() && matches!(&layer.content, Content::Parts(Parts { shape: Shape::Sheet, .. }))
        })
    }

    pub(super) fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layer) = self.layers.iter().rfind(|layer| layer.leaving.is_none()) {
            window.focus(&layer.focus, cx);
        }
    }

    pub(crate) fn top_layer(&self) -> Option<u64> {
        self.layers.iter().rfind(|layer| layer.leaving.is_none()).map(|layer| layer.id)
    }

    /// Starts to close a layer and returns what has to be called afterwards, outside this update.
    pub(crate) fn close_layer(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> Option<Handler> {
        let layer = self.layers.iter_mut().find(|layer| layer.id == id && layer.leaving.is_none())?;
        layer.leaving = Some(Instant::now());
        if layer.focus.contains_focused(window, cx) {
            match &layer.previous {
                Some(previous) => window.focus(previous, cx),
                None => window.blur(cx),
            }
        }
        let closed = match &layer.content {
            Content::Parts(parts) => parts.on_closed.clone(),
            Content::Question(_) => None,
        };
        if self.questions.shown == Some(id) {
            self.questions.shown = None;
            self.next_question(window, cx);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVING).await;
            let _ = this.update(cx, |this, cx| {
                this.layers.retain(|layer| layer.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        closed
    }

    pub(crate) fn queue_question(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.questions.waiting.push_back(question);
        if self.questions.shown.is_none() {
            self.next_question(window, cx);
        }
    }

    fn next_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(question) = self.questions.waiting.pop_front() {
            self.questions.shown = Some(self.open_layer(Content::Question(question), window, cx));
        }
    }

    fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    fn layer_mut(&mut self, id: u64) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.id == id)
    }

    pub(super) fn render_layers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let overlay = cx.entity();
        self.layers.iter().map(|layer| layer.render(&overlay, window, cx)).collect()
    }
}

/// Closes a layer because the user turned away from it, unless it does not want to be closed.
fn dismiss(overlay: &Entity<Overlay>, id: u64, window: &mut Window, cx: &mut App) {
    let Some(layer) = overlay.read(cx).layer(id) else { return };
    if layer.leaving.is_some() || layer.busy.is_some() {
        return;
    }
    let veto = match &layer.content {
        Content::Question(question) => {
            let cancel = question.cancel;
            return answer(overlay, id, cancel, window, cx);
        }
        Content::Parts(parts) if !parts.dismissable => return,
        Content::Parts(parts) => parts.before_close.clone(),
    };
    if veto.is_none_or(|allow| allow(window, cx)) {
        close(overlay, id, window, cx);
    }
}

fn close(overlay: &Entity<Overlay>, id: u64, window: &mut Window, cx: &mut App) {
    if let Some(closed) = overlay.update(cx, |overlay, cx| overlay.close_layer(id, window, cx)) {
        closed(window, cx);
    }
}

fn answer(overlay: &Entity<Overlay>, id: u64, button: usize, window: &mut Window, cx: &mut App) {
    let Some(layer) = overlay.read(cx).layer(id) else { return };
    let Content::Question(question) = &layer.content else { return };
    if layer.busy.is_some() || layer.leaving.is_some() {
        return;
    }
    let (reply, checked) = (question.reply.clone(), layer.checked.get());
    let work = question.work.clone().filter(|_| button != question.cancel);
    let Some(task) = work.and_then(|work| work(button, window, cx)) else {
        let _ = reply.try_send(Answer { button, checked });
        return close(overlay, id, window, cx);
    };
    overlay.update(cx, |overlay, cx| {
        if let Some(layer) = overlay.layer_mut(id) {
            layer.busy = Some(button);
            layer.error = None;
        }
        cx.notify();
    });
    let overlay = overlay.clone();
    window
        .spawn(cx, async move |cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| match result {
                Ok(()) => {
                    let _ = reply.try_send(Answer { button, checked });
                    close(&overlay, id, window, cx);
                }
                Err(error) => overlay.update(cx, |overlay, cx| {
                    if let Some(layer) = overlay.layer_mut(id) {
                        layer.busy = None;
                        layer.error = Some(error.to_string().into());
                    }
                    cx.notify();
                }),
            });
        })
        .detach();
}

fn press(overlay: &Entity<Overlay>, id: u64, button: &DialogButton, window: &mut Window, cx: &mut App) {
    if button.disabled || button.busy {
        return;
    }
    if !button.keep_open {
        close(overlay, id, window, cx);
    }
    if let Some(handler) = &button.handler {
        handler(window, cx);
    }
    window.refresh();
}

/// What Enter does in a layer.
fn accept(overlay: &Entity<Overlay>, id: u64, window: &mut Window, cx: &mut App) {
    let Some(layer) = overlay.read(cx).layer(id) else { return };
    match &layer.content {
        Content::Question(question) => {
            let default = question.default;
            answer(overlay, id, default, window, cx)
        }
        Content::Parts(parts) => {
            let Some(build) = parts.buttons.clone() else { return cx.propagate() };
            if let Some(button) = build(window, cx).iter().find(|button| button.confirms()) {
                press(overlay, id, button, window, cx);
            }
        }
    }
}

impl Layer {
    fn render(&self, overlay: &Entity<Overlay>, window: &mut Window, cx: &mut App) -> AnyElement {
        let tokens = cx.tokens().clone();
        let id = self.id;
        let coming = motion::progress(self.opened, motion::SLOW, cx);
        let leaving = self.leaving.map_or(0., |since| motion::progress(since, LEAVING, cx));
        if coming < 1. || (self.leaving.is_some() && leaving < 1.) {
            window.request_animation_frame();
        }
        let shown = motion::ease_out(coming) * (1. - leaving);
        let (surface, label, sheet) = match &self.content {
            Content::Question(question) => (self.question(question, overlay, &tokens), &question.title, false),
            Content::Parts(parts) => {
                (self.parts(parts, overlay, &tokens, window, cx), &parts.title, parts.shape == Shape::Sheet)
            }
        };
        let (outside, by_enter, by_escape) = (overlay.clone(), overlay.clone(), overlay.clone());
        let place = div().absolute().inset_0().flex().map(|place| {
            if sheet {
                place.justify_end().p(px(8.)).left(px(48.) * (1. - shown)).right(px(-48.) * (1. - shown))
            } else {
                place.items_center().justify_center().p(px(24.)).top(px(14.) * (1. - shown))
            }
        });
        div()
            .id(("layer", id))
            .absolute()
            .inset_0()
            .key_context(CONTEXT)
            .on_action(move |_: &Accept, window, cx| accept(&by_enter, id, window, cx))
            .on_action(move |_: &Dismiss, window, cx| dismiss(&by_escape, id, window, cx))
            .child(
                div()
                    .id("scrim")
                    .absolute()
                    .inset_0()
                    .bg(tokens.scrim)
                    .opacity(shown)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        dismiss(&outside, id, window, cx);
                    }),
            )
            .child(
                place.child(
                    div()
                        .id("surface")
                        .role(Role::Dialog)
                        .aria_label(label.clone())
                        .occlude()
                        .opacity(shown)
                        .max_h_full()
                        .max_w_full()
                        .flex()
                        .flex_col()
                        .when(sheet, |surface| surface.h_full())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(surface),
                ),
            )
            .focus_trap(("layer", id), &self.focus)
            .into_any_element()
    }

    fn close_button(&self, overlay: &Entity<Overlay>) -> IconButton {
        let (overlay, id) = (overlay.clone(), self.id);
        IconButton::new("close", Lucide::X, t!("common.actions.close"))
            .size(px(30.))
            .on_click(move |_, window, cx| dismiss(&overlay, id, window, cx))
    }

    fn head(&self, parts: &Parts, tokens: &Tokens, tools: Option<AnyElement>, overlay: &Entity<Overlay>) -> AnyElement {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .children(parts.icon.map(|(name, tone)| disc(name, tone, tokens)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .font_family(FONT_DISPLAY)
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child(parts.title.clone()),
                    )
                    .children(
                        parts
                            .subtitle
                            .clone()
                            .map(|line| div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(line)),
                    ),
            )
            .children(tools)
            .when(parts.dismissable, |head| head.child(self.close_button(overlay)))
            .into_any_element()
    }

    fn buttons(&self, buttons: Vec<DialogButton>, overlay: &Entity<Overlay>) -> AnyElement {
        let id = self.id;
        let (leading, trailing): (Vec<_>, Vec<_>) =
            buttons.into_iter().enumerate().partition(|(_, button)| button.leading);
        let draw = |(index, button): (usize, DialogButton)| {
            let overlay = overlay.clone();
            let mut drawn = Button::new(("answer", index), button.label.clone())
                .kind(button.kind)
                .disabled(button.disabled)
                .loading(button.busy);
            if let Some(icon) = button.icon {
                drawn = drawn.icon(icon);
            }
            drawn.on_click(move |_, window, cx| press(&overlay, id, &button, window, cx))
        };
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .children(leading.into_iter().map(draw))
            .child(div().flex_1())
            .children(trailing.into_iter().map(draw))
            .into_any_element()
    }

    fn parts(
        &self,
        parts: &Parts,
        overlay: &Entity<Overlay>,
        tokens: &Tokens,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let body = parts.body.as_ref().map(|build| build(window, cx));
        let sheet = parts.shape == Shape::Sheet;
        let view = window.viewport_size();
        let width = match sheet {
            true if view.width < NARROW => view.width,
            true => parts.width.min(view.width - px(SHEET_REST)),
            false => parts.width,
        };
        let corner = if sheet { radius::ISLAND } else { radius::DIALOG };
        let surface = div()
            .glass(tokens, corner)
            .bg(fill(tokens))
            .shadow(tokens.shadow_dialog())
            .w(width.min(view.width - px(16.)))
            .max_w_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_size(text::BODY)
            .text_color(tokens.fg);
        if parts.bare {
            return surface.when(sheet, |surface| surface.h_full()).children(body).into_any_element();
        }
        let tools = parts.tools.as_ref().map(|build| build(window, cx));
        let head = self.head(parts, tokens, tools, overlay);
        let foot = match (&parts.footer, &parts.buttons) {
            (Some(build), _) => Some(build(window, cx)),
            (None, Some(build)) => {
                let buttons = build(window, cx);
                (!buttons.is_empty()).then(|| self.buttons(buttons, overlay))
            }
            (None, None) => None,
        };
        if parts.fill {
            let bar = |content: AnyElement| div().flex_none().w_full().px(px(18.)).py(px(12.)).child(content);
            return surface
                .when(sheet, |surface| surface.h_full())
                .when(!sheet, |surface| surface.h(view.height - px(96.)))
                .child(bar(head))
                .child(hairline(tokens))
                .child(div().flex_1().min_h_0().w_full().p(px(18.)).flex().flex_col().children(body))
                .children(foot.map(|foot| div().flex_none().w_full().child(hairline(tokens)).child(bar(foot))))
                .into_any_element();
        }
        if sheet {
            let mut page = ScrollPage::new("page").corner(corner).padding(px(18.)).bar(head);
            if let Some(foot) = foot {
                page = page.footer(foot);
            }
            return surface.h_full().child(page.children(body)).into_any_element();
        }
        surface
            .p(px(20.))
            .gap(px(16.))
            .child(head)
            .children(body.map(|body| {
                // Only a window too low for the dialog makes this scroll. The room around it is for the
                // rings of fields.
                div().id("body").min_h_0().flex_shrink(1.).m(px(-8.)).p(px(8.)).overflow_y_scroll().child(body)
            }))
            .children(foot.map(|foot| div().flex_none().pt(px(2.)).child(foot)))
            .into_any_element()
    }

    fn question(&self, question: &Question, overlay: &Entity<Overlay>, tokens: &Tokens) -> AnyElement {
        let id = self.id;
        let waiting = self.busy.is_some();
        let single = question.buttons.len() == 1;
        let buttons = question.buttons.iter().enumerate().map(|(index, (label, kind))| {
            let overlay = overlay.clone();
            Button::new(("answer", index), label.clone())
                .kind(if single { ButtonKind::Primary } else { *kind })
                .loading(self.busy == Some(index))
                .disabled(waiting)
                .on_click(move |_, window, cx| answer(&overlay, id, index, window, cx))
        });
        let mut words = div()
            .min_w_0()
            .flex_1()
            .pt(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .line_height(px(22.))
                    .text_size(text::LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.fg)
                    .child(question.title.clone()),
            )
            .children(question.detail.clone().map(|detail| {
                div().line_height(px(21.)).text_size(text::BODY).text_color(tokens.fg2).child(detail)
            }));
        if !question.lines.is_empty() {
            let more = question.lines.len().saturating_sub(6);
            words = words.child(
                div()
                    .mt(px(2.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .rounded(radius::CONTROL)
                    .bg(tokens.control)
                    .text_size(text::SMALL)
                    .text_color(tokens.fg2)
                    .children(question.lines.iter().take(6).map(|line| div().truncate().child(line.clone())))
                    .when(more > 0, |lines| {
                        lines.child(div().text_color(tokens.fg3).child(t!("desktop.dialogs.more", count = more)))
                    }),
            );
        }
        if let Some(label) = question.check.clone() {
            let (checked, overlay) = (self.checked.clone(), overlay.clone());
            words = words.child(div().pt(px(6.)).child(
                Checkbox::new("check", checked.get()).label(label).disabled(waiting).on_change(move |value, _, cx| {
                    checked.set(*value);
                    overlay.update(cx, |_, cx| cx.notify());
                }),
            ));
        }
        if let Some(error) = self.error.clone() {
            words = words.child(
                div().pt(px(4.)).line_height(px(20.)).text_size(text::BODY).text_color(tokens.danger).child(error),
            );
        }
        div()
            .glass(tokens, radius::DIALOG)
            .bg(fill(tokens))
            .shadow(tokens.shadow_dialog())
            .w(px(420.))
            .max_w_full()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(disc(question.icon, question.tone, tokens))
                    .child(words),
            )
            .child(div().flex().flex_wrap().justify_end().gap(px(8.)).children(buttons))
            .into_any_element()
    }
}

/// Glass lets the scrim and its own shadow shine through, which would make a light dialog grey.
fn fill(tokens: &Tokens) -> gpui_kit::Hsla {
    if tokens.effects { tokens.surface.opacity(if tokens.dark { 0.82 } else { 0.95 }) } else { tokens.surface }
}

/// An icon on a soft disc in its colour.
fn disc(name: Lucide, tone: Tone, tokens: &Tokens) -> impl IntoElement + use<> {
    div()
        .size(px(36.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tone.fill(tokens))
        .child(icon(name, px(18.), tone.color(tokens)))
}
