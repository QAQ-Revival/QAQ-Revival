//! Short messages at the edge of the window.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use qaqr_core::t;

use crate::{
    button::{Button, IconButton},
    feedback::{ProgressBar, tone_icon},
    icon::icon,
    label::Tone,
    motion,
    overlay::{NARROW, Overlay},
    surface::Surface,
    theme::{ThemeExt, text},
};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

const LEAVING: Duration = Duration::from_millis(160);
/// More than this many cover too much of the window.
const MOST: usize = 4;

/// A message that says what happened and goes away by itself.
///
/// ```ignore
/// Toast::new("已删除「日常」").success().action("撤销", |window, cx| undo(window, cx)).show(cx);
/// ```
#[derive(Clone)]
pub struct Toast {
    key: Option<SharedString>,
    text: SharedString,
    detail: Option<SharedString>,
    tone: Tone,
    action: Option<(SharedString, Handler)>,
    progress: Option<Option<f32>>,
    duration: Option<Duration>,
    on_dismiss: Option<Handler>,
}

impl Toast {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            key: None,
            text: text.into(),
            detail: None,
            tone: Tone::Neutral,
            action: None,
            progress: None,
            duration: Some(Duration::from_millis(4200)),
            on_dismiss: None,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        if matches!(tone, Tone::Danger | Tone::Warning) {
            self.duration = Some(Duration::from_secs(8));
        }
        self
    }
    pub fn success(self) -> Self {
        self.tone(Tone::Success)
    }
    pub fn info(self) -> Self {
        self.tone(Tone::Info)
    }
    pub fn warning(self) -> Self {
        self.tone(Tone::Warning)
    }
    pub fn danger(self) -> Self {
        self.tone(Tone::Danger)
    }
    /// The message for a failed action.
    pub fn error(error: &anyhow::Error) -> Self {
        Self::new(error.to_string()).danger()
    }
    /// A second, quieter line.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }
    /// A message with the key of one that is still there takes its place. Without a key the text is
    /// the key, so the same message never piles up.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }
    /// One thing to do about it, such as undoing.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }
    /// Shows how far something has come; `None` when that is not known. The message then stays until
    /// another with its key replaces it.
    pub fn progress(mut self, fraction: Option<f32>) -> Self {
        self.progress = Some(fraction);
        self.duration = None;
        self
    }
    /// Stays until it is closed.
    pub fn sticky(mut self) -> Self {
        self.duration = None;
        self
    }
    /// Called when the user closes the message with its cross.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Shows the message in the window the user is in. Needs no window, so work that ends in the
    /// background can call it.
    pub fn show(self, cx: &mut App) {
        match Overlay::current(cx) {
            Some((_, overlay)) => overlay.update(cx, |overlay, cx| overlay.push_toast(self, cx)),
            None => log::warn!("no window for a message: {}", self.text),
        }
    }

    /// Shows the message in this window.
    pub fn show_in(self, window: &Window, cx: &mut App) {
        if let Some(overlay) = Overlay::of(window, cx) {
            overlay.update(cx, |overlay, cx| overlay.push_toast(self, cx));
        }
    }

    /// Takes away the message with this key.
    pub fn dismiss(key: &str, cx: &mut App) {
        for overlay in Overlay::all(cx) {
            overlay.update(cx, |overlay, cx| {
                let ids: Vec<u64> =
                    overlay.toasts.iter().filter(|entry| entry.key == key).map(|entry| entry.id).collect();
                ids.into_iter().for_each(|id| overlay.leave(id, cx));
            });
        }
    }
}

pub(crate) struct ToastEntry {
    id: u64,
    key: SharedString,
    toast: Toast,
    since: Instant,
    leaving: Option<Instant>,
    hovered: bool,
    timer: Option<Task<()>>,
}

impl Overlay {
    fn push_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        let key = toast.key.clone().unwrap_or_else(|| toast.text.clone());
        let known = self.toasts.iter_mut().find(|entry| entry.key == key && entry.leaving.is_none());
        let id = match known {
            Some(entry) => {
                entry.toast = toast;
                entry.id
            }
            None => {
                let id = self.next_id();
                self.toasts.push(ToastEntry {
                    id,
                    key,
                    toast,
                    since: Instant::now(),
                    leaving: None,
                    hovered: false,
                    timer: None,
                });
                id
            }
        };
        self.start_timer(id, cx);
        let staying: Vec<u64> =
            self.toasts.iter().filter(|entry| entry.leaving.is_none()).map(|entry| entry.id).collect();
        for id in staying.iter().take(staying.len().saturating_sub(MOST)) {
            self.leave(*id, cx);
        }
        cx.notify();
    }

    fn start_timer(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.toasts.iter_mut().find(|entry| entry.id == id) else { return };
        let duration = entry.toast.duration.filter(|_| !entry.hovered);
        entry.timer = duration.map(|duration| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(duration).await;
                let _ = this.update(cx, |this, cx| this.leave(id, cx));
            })
        });
    }

    fn leave(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.toasts.iter_mut().find(|entry| entry.id == id) else { return };
        if entry.leaving.is_some() {
            return;
        }
        entry.leaving = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVING).await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|entry| entry.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn hover_toast(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        if let Some(entry) = self.toasts.iter_mut().find(|entry| entry.id == id) {
            entry.hovered = hovered;
            self.start_timer(id, cx);
            cx.notify();
        }
    }

    pub(crate) fn render_toasts_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.toasts.is_empty() {
            return None;
        }
        let narrow = window.viewport_size().width < NARROW;
        let room = self.toast_room;
        let this = cx.entity();
        let toasts: Vec<AnyElement> =
            self.toasts.iter().map(|entry| entry.render(&this, window, cx).into_any_element()).collect();
        Some(
            div()
                .absolute()
                .map(|stack| match (narrow, self.has_sheet()) {
                    (true, true) => stack.bottom(px(78.)).left(px(12.)).right(px(12.)),
                    (true, false) => stack.bottom(room + px(12.)).left(px(12.)).right(px(12.)),
                    // At the right they would cover the buttons of the sheet.
                    (false, true) => stack.bottom(px(20.)).left(px(20.)).w(px(372.)),
                    (false, false) => stack.bottom(room + px(20.)).right(px(20.)).w(px(372.)),
                })
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(toasts)
                .into_any_element(),
        )
    }
}

/// Lets the messages of this window appear above a bar at its foot, so that it stays in reach.
pub fn keep_above(bar: Pixels, window: &Window, cx: &mut App) {
    if let Some(overlay) = Overlay::of(window, cx) {
        overlay.update(cx, |overlay, _| overlay.toast_room = bar);
    }
}

impl ToastEntry {
    fn render(&self, overlay: &Entity<Overlay>, window: &mut Window, cx: &App) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let id = self.id;
        let coming = motion::progress(self.since, motion::SLOW, cx);
        let leaving = self.leaving.map_or(0., |since| motion::progress(since, LEAVING, cx));
        if coming < 1. || (self.leaving.is_some() && leaving < 1.) {
            window.request_animation_frame();
        }
        let shown = motion::ease_out(coming) * (1. - leaving);
        let toast = &self.toast;
        let color = toast.tone.color(&tokens);
        let running = toast.progress.is_some();
        let (closing, acting, hovering) = (overlay.clone(), overlay.clone(), overlay.clone());
        let dismissed = toast.on_dismiss.clone();
        let action = toast.action.clone().map(|(label, handler)| {
            Button::new("action", label).small().on_click(move |_, window, cx| {
                acting.update(cx, |overlay, cx| overlay.leave(id, cx));
                handler(window, cx);
            })
        });
        div()
            .id(("toast", id))
            .role(Role::Alert)
            .aria_label(toast.text.clone())
            .relative()
            .left(px(24.) * (1. - shown))
            .occlude()
            .w_full()
            .glass(&tokens, px(15.))
            .opacity(shown)
            .pl(px(14.))
            .pr(px(8.))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .on_hover(move |hovered, _, cx| {
                let hovered = *hovered;
                hovering.update(cx, |overlay, cx| overlay.hover_toast(id, hovered, cx));
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(icon(tone_icon(toast.tone), px(17.), color))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .line_height(px(20.))
                            .text_size(text::BODY)
                            .text_color(tokens.fg)
                            .child(
                                div()
                                    .when(toast.detail.is_some(), |line| line.font_weight(FontWeight::SEMIBOLD))
                                    .child(toast.text.clone()),
                            )
                            .children(toast.detail.clone().map(|detail| {
                                div()
                                    .line_height(px(18.))
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg2)
                                    .child(detail)
                            })),
                    )
                    .children(action)
                    .when(!running, |line| {
                        line.child(
                            IconButton::new("close", gpui_kit::assets::IconName::X, t!("common.actions.close"))
                                .size(px(26.))
                                .on_click(move |_, window, cx| {
                                    closing.update(cx, |overlay, cx| overlay.leave(id, cx));
                                    if let Some(dismissed) = &dismissed {
                                        dismissed(window, cx);
                                    }
                                }),
                        )
                    }),
            )
            .children(
                toast
                    .progress
                    .map(|fraction| div().pr(px(6.)).pb(px(2.)).child(ProgressBar::new(fraction).tone(match toast.tone {
                        Tone::Neutral => Tone::Accent,
                        tone => tone,
                    }))),
            )
    }
}
