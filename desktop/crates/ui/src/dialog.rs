//! Questions, dialogs, progress and sheets.
//!
//! ```ignore
//! let yes = confirm("删除「日常」？", "文件会移到回收站。", "删除", window, cx);
//! cx.spawn_in(window, async move |this, cx| {
//!     if yes.await { this.update(cx, |this, cx| this.delete(cx)).ok(); }
//! }).detach();
//! ```

use std::{future::Future, rc::Rc};

use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, IntoElement, ParentElement, Pixels, Render,
    SharedString, Styled, Task, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use qaqr_core::{
    support::dialogs::{self, MessageKind},
    t,
};

use crate::{
    button::ButtonKind,
    feedback::ProgressBar,
    icon::Lucide,
    label::Tone,
    overlay::{Overlay, layer::Content},
    theme::{ThemeExt, text},
};

pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type Part = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
pub(crate) type Buttons = Rc<dyn Fn(&mut Window, &mut App) -> Vec<DialogButton>>;
pub(crate) type Veto = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// An answer at the foot of a dialog. It closes the dialog unless told to keep it open.
#[derive(Clone)]
pub struct DialogButton {
    pub(crate) label: SharedString,
    pub(crate) kind: ButtonKind,
    pub(crate) icon: Option<Lucide>,
    pub(crate) disabled: bool,
    pub(crate) busy: bool,
    pub(crate) keep_open: bool,
    pub(crate) leading: bool,
    pub(crate) handler: Option<Handler>,
}

impl DialogButton {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            kind: ButtonKind::Quiet,
            icon: None,
            disabled: false,
            busy: false,
            keep_open: false,
            leading: false,
            handler: None,
        }
    }
    /// Closes the dialog and does nothing else.
    pub fn cancel() -> Self {
        Self::new(t!("common.actions.cancel"))
    }
    pub fn close() -> Self {
        Self::new(t!("common.actions.close"))
    }
    /// The answer Enter gives.
    pub fn primary(mut self) -> Self {
        self.kind = ButtonKind::Primary;
        self
    }
    /// The answer Enter gives, for something that cannot be undone.
    pub fn danger(mut self) -> Self {
        self.kind = ButtonKind::Danger;
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Shows that the answer is being carried out.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
    /// Puts the button at the left edge, apart from the answers.
    pub fn leading(mut self) -> Self {
        self.leading = true;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(Rc::new(handler));
        self
    }
    pub(crate) fn confirms(&self) -> bool {
        matches!(self.kind, ButtonKind::Primary | ButtonKind::Danger)
    }
}

/// An open dialog or sheet.
#[derive(Clone)]
pub struct LayerHandle {
    pub(crate) id: u64,
    pub(crate) overlay: WeakEntity<Overlay>,
}

impl LayerHandle {
    /// Closes it without asking `before_close`.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let closed = self.overlay.update(cx, |overlay, cx| overlay.close_layer(self.id, window, cx)).ok().flatten();
        if let Some(closed) = closed {
            closed(window, cx);
        }
    }
    pub fn is_open(&self, cx: &App) -> bool {
        self.overlay.upgrade().is_some_and(|overlay| overlay.read(cx).is_layer_open(self.id))
    }
}

/// Closes the topmost dialog or sheet, for a button inside its content.
pub fn close_layer(window: &mut Window, cx: &mut App) {
    let Some(overlay) = Overlay::of(window, cx) else { return };
    let Some(id) = overlay.read(cx).top_layer() else { return };
    LayerHandle { id, overlay: overlay.downgrade() }.close(window, cx);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Dialog,
    Sheet,
}

/// What dialogs and sheets have in common.
pub(crate) struct Parts {
    pub shape: Shape,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub icon: Option<(Lucide, Tone)>,
    pub width: Pixels,
    pub body: Option<Part>,
    pub tools: Option<Part>,
    pub buttons: Option<Buttons>,
    pub footer: Option<Part>,
    pub bare: bool,
    pub fill: bool,
    pub dismissable: bool,
    pub focus: Option<FocusHandle>,
    pub before_close: Option<Veto>,
    pub on_closed: Option<Handler>,
}

impl Parts {
    fn new(shape: Shape, title: SharedString, width: Pixels) -> Self {
        Self {
            shape,
            title,
            subtitle: None,
            icon: None,
            width,
            body: None,
            tools: None,
            buttons: None,
            footer: None,
            bare: false,
            fill: false,
            dismissable: true,
            focus: None,
            before_close: None,
            on_closed: None,
        }
    }
}

macro_rules! layer_methods {
    ($name:ident) => {
        impl $name {
            /// A second, quieter line below the title.
            pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
                self.0.subtitle = Some(text.into());
                self
            }
            pub fn icon(mut self, icon: Lucide, tone: Tone) -> Self {
                self.0.icon = Some((icon, tone));
                self
            }
            pub fn width(mut self, width: Pixels) -> Self {
                self.0.width = width;
                self
            }
            /// The content as a view of its own, which goes on living when this is closed.
            pub fn body(mut self, view: impl Into<AnyView>) -> Self {
                let view = view.into();
                self.0.body = Some(Rc::new(move |_, _| view.clone().into_any_element()));
                self
            }
            /// The content, built in every frame.
            pub fn body_with<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
                self.0.body = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
                self
            }
            /// Buttons beside the title, before the one that closes.
            pub fn tools<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
                self.0.tools = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
                self
            }
            /// The answers, built in every frame so that they can be busy or disabled. Enter gives
            /// the primary one.
            pub fn buttons(mut self, build: impl Fn(&mut Window, &mut App) -> Vec<DialogButton> + 'static) -> Self {
                self.0.buttons = Some(Rc::new(build));
                self
            }
            /// Anything else at the foot, instead of `buttons`.
            pub fn footer<E: IntoElement>(mut self, build: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
                self.0.footer = Some(Rc::new(move |window, cx| build(window, cx).into_any_element()));
                self
            }
            /// Only the surface: no title, no padding and no scrolling. The content does it all.
            pub fn bare(mut self) -> Self {
                self.0.bare = true;
                self
            }
            /// Gives the content all the space between head and foot. It does not scroll here, so
            /// it can hold lists that scroll by themselves.
            pub fn fill(mut self) -> Self {
                self.0.fill = true;
                self
            }
            /// What has the keyboard at first, usually a field: `state.focus_handle(cx)`.
            pub fn focus(mut self, focus: &FocusHandle) -> Self {
                self.0.focus = Some(focus.clone());
                self
            }
            /// Can only be closed by its buttons.
            pub fn locked(mut self) -> Self {
                self.0.dismissable = false;
                self
            }
            /// Asked before Escape, the cross or a click beside it closes it. `false` keeps it open.
            pub fn before_close(mut self, allow: impl Fn(&mut Window, &mut App) -> bool + 'static) -> Self {
                self.0.before_close = Some(Rc::new(allow));
                self
            }
            /// Called once it is closed, however that happened.
            pub fn on_closed(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
                self.0.on_closed = Some(Rc::new(handler));
                self
            }
            pub fn open(self, window: &mut Window, cx: &mut App) -> LayerHandle {
                open(Content::Parts(self.0), window, cx)
            }
        }
    };
}

/// A window of its own above the page, for a short form or an answer that needs more than words.
/// It does not scroll; what is longer belongs into a [`Sheet`].
pub struct Dialog(pub(crate) Parts);

impl Dialog {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self(Parts::new(Shape::Dialog, title.into(), px(460.)))
    }
    pub fn small(self) -> Self {
        self.width(px(400.))
    }
    pub fn large(self) -> Self {
        self.width(px(640.))
    }
}

/// A panel over the full height at the right, for long lists, forms and previews.
pub struct Sheet(pub(crate) Parts);

impl Sheet {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self(Parts::new(Shape::Sheet, title.into(), px(480.)))
    }
}

layer_methods!(Dialog);
layer_methods!(Sheet);

fn open(content: Content, window: &mut Window, cx: &mut App) -> LayerHandle {
    match Overlay::of(window, cx) {
        Some(overlay) => {
            let id = overlay.update(cx, |overlay, cx| overlay.open_layer(content, window, cx));
            LayerHandle { id, overlay: overlay.downgrade() }
        }
        None => {
            log::error!("this window has no root for dialogs");
            LayerHandle { id: 0, overlay: WeakEntity::new_invalid() }
        }
    }
}

type Work = Rc<dyn Fn(usize, &mut Window, &mut App) -> Option<Task<anyhow::Result<()>>>>;

/// What the user answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The index of the button, from left to right.
    pub button: usize,
    /// Whether the box below the question was checked.
    pub checked: bool,
}

/// A short question with a few answers. Questions of a window come one after the other.
pub struct Question {
    pub(crate) title: SharedString,
    pub(crate) detail: Option<SharedString>,
    pub(crate) lines: Vec<SharedString>,
    pub(crate) icon: Lucide,
    pub(crate) tone: Tone,
    pub(crate) buttons: Vec<(SharedString, ButtonKind)>,
    pub(crate) default: usize,
    pub(crate) cancel: usize,
    pub(crate) check: Option<SharedString>,
    pub(crate) work: Option<Work>,
    pub(crate) reply: async_channel::Sender<Answer>,
    answer: async_channel::Receiver<Answer>,
}

impl Question {
    /// Asks with "cancel" and "confirm"; [`action`](Self::action) names the latter.
    pub fn new(title: impl Into<SharedString>) -> Self {
        let (reply, answer) = async_channel::bounded(1);
        Self {
            title: title.into(),
            detail: None,
            lines: Vec::new(),
            icon: Lucide::CircleQuestionMark,
            tone: Tone::Accent,
            buttons: vec![
                (t!("common.actions.cancel").into(), ButtonKind::Quiet),
                (t!("common.actions.confirm").into(), ButtonKind::Primary),
            ],
            default: 1,
            cancel: 0,
            check: None,
            work: None,
            reply,
            answer,
        }
    }
    /// What happens if the user agrees.
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.detail = (!text.is_empty()).then_some(text);
        self
    }
    /// The names of what is concerned, a few of them.
    pub fn lines(mut self, lines: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.lines = lines.into_iter().map(Into::into).collect();
        self
    }
    pub fn icon(mut self, icon: Lucide, tone: Tone) -> Self {
        (self.icon, self.tone) = (icon, tone);
        self
    }
    /// Names the button that agrees, by what it does.
    pub fn action(mut self, label: impl Into<SharedString>) -> Self {
        if let Some(button) = self.buttons.last_mut() {
            button.0 = label.into();
        }
        self
    }
    pub fn cancel_label(mut self, label: impl Into<SharedString>) -> Self {
        if let Some(button) = self.buttons.first_mut() {
            button.0 = label.into();
        }
        self
    }
    /// Agreeing deletes something or cannot be undone.
    pub fn danger(mut self) -> Self {
        (self.icon, self.tone) = (Lucide::TriangleAlert, Tone::Danger);
        if let Some(button) = self.buttons.last_mut() {
            button.1 = ButtonKind::Danger;
        }
        self
    }
    pub fn warning(mut self) -> Self {
        (self.icon, self.tone) = (Lucide::TriangleAlert, Tone::Warning);
        self
    }
    /// One more answer, before the one that agrees.
    pub fn button(mut self, label: impl Into<SharedString>) -> Self {
        let place = self.buttons.len() - 1;
        self.buttons.insert(place, (label.into(), ButtonKind::Quiet));
        self.default = place + 1;
        self
    }
    /// A box to check below the question, such as "do not ask again".
    pub fn check(mut self, label: impl Into<SharedString>) -> Self {
        self.check = Some(label.into());
        self
    }
    /// Carries the answer out while the question is still there: its button turns until the work
    /// is done, and a failure is shown in the question. No other question comes meanwhile. `None`
    /// means there is nothing to wait for.
    pub fn run(
        mut self,
        work: impl Fn(usize, &mut Window, &mut App) -> Option<Task<anyhow::Result<()>>> + 'static,
    ) -> Self {
        self.work = Some(Rc::new(work));
        self
    }

    /// Shows the question. Dropping the future does not take the question away.
    pub fn ask(self, window: &mut Window, cx: &mut App) -> impl Future<Output = Answer> + use<> {
        let answer = self.answer.clone();
        let canceled = Answer { button: self.cancel, checked: false };
        if let Some(overlay) = Overlay::of(window, cx) {
            overlay.update(cx, |overlay, cx| overlay.queue_question(self, window, cx));
        }
        async move { answer.recv().await.unwrap_or(canceled) }
    }

    /// Shows the question; true when the user agreed.
    pub fn confirm(self, window: &mut Window, cx: &mut App) -> impl Future<Output = bool> + use<> {
        let agreed = self.buttons.len() - 1;
        let answer = self.ask(window, cx);
        async move { answer.await.button == agreed }
    }

    /// Shows the question and calls `then` when the user agreed.
    pub fn then(self, window: &mut Window, cx: &mut App, then: impl FnOnce(&mut Window, &mut App) + 'static) {
        let agreed = self.confirm(window, cx);
        window
            .spawn(cx, async move |cx| {
                if agreed.await {
                    let _ = cx.update(then);
                }
            })
            .detach();
    }
}

/// Asks before going on. `action` names the button that agrees.
pub fn confirm(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = bool> + 'static {
    let answer: std::pin::Pin<Box<dyn Future<Output = bool>>> =
        Box::pin(Question::new(title).detail(detail).action(action).confirm(window, cx));
    answer
}

/// How far long work has come. The view that started the work keeps it and updates it.
pub struct Progress {
    text: SharedString,
    detail: Option<SharedString>,
    fraction: Option<f32>,
    handle: Option<LayerHandle>,
}

impl Progress {
    /// What is being done now, and how much of it is done.
    pub fn set(&mut self, text: impl Into<SharedString>, fraction: Option<f32>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.fraction = fraction;
        cx.notify();
    }
    /// A quieter line below, such as a file name.
    pub fn detail(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.detail = Some(text.into());
        cx.notify();
    }
}

impl Render for Progress {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .text_size(text::BODY)
                    .text_color(tokens.fg2)
                    .child(div().flex_1().min_w_0().truncate().child(self.text.clone()))
                    .children(self.fraction.map(|fraction| {
                        div().flex_none().text_color(tokens.fg3).child(format!("{:.0} %", fraction * 100.))
                    })),
            )
            .child(ProgressBar::new(self.fraction))
            .when_some(self.detail.clone(), |column, detail| {
                column.child(div().text_size(text::SMALL).text_color(tokens.fg3).truncate().child(detail))
            })
    }
}

/// Shows work the user has to wait for. Close it with [`finish`].
pub struct ProgressDialog {
    title: SharedString,
    on_cancel: Option<Handler>,
}

impl ProgressDialog {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), on_cancel: None }
    }
    /// Shows a button that asks the work to stop. The dialog stays until the work says it has.
    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(handler));
        self
    }
    pub fn open(self, window: &mut Window, cx: &mut App) -> Entity<Progress> {
        let progress =
            cx.new(|_| Progress { text: SharedString::default(), detail: None, fraction: None, handle: None });
        let mut dialog = Dialog::new(self.title).small().locked().body(progress.clone());
        if let Some(cancel) = self.on_cancel {
            let asked = Rc::new(std::cell::Cell::new(false));
            dialog = dialog.buttons(move |_, _| {
                let (cancel, clicked) = (cancel.clone(), asked.clone());
                vec![DialogButton::cancel().keep_open().busy(asked.get()).on_click(move |window, cx| {
                    clicked.set(true);
                    cancel(window, cx);
                })]
            });
        }
        let handle = dialog.open(window, cx);
        progress.update(cx, |progress, _| progress.handle = Some(handle));
        progress
    }
}

/// Closes a progress dialog.
pub fn finish(progress: &Entity<Progress>, window: &mut Window, cx: &mut App) {
    if let Some(handle) = progress.update(cx, |progress, _| progress.handle.take()) {
        handle.close(window, cx);
    }
}

struct WindowHost {
    questions: async_channel::Sender<(dialogs::Message, async_channel::Sender<usize>)>,
    main: std::thread::ThreadId,
}

impl dialogs::Host for WindowHost {
    fn show(&self, message: dialogs::Message) -> usize {
        let cancel = message.cancel_id;
        if std::thread::current().id() == self.main {
            // Waiting here would stop the window that has to show the question.
            log::error!("a question was asked on the window's thread: {}", message.title);
            return cancel;
        }
        let (reply, answer) = async_channel::bounded(1);
        if self.questions.send_blocking((message, reply)).is_err() {
            return cancel;
        }
        answer.recv_blocking().unwrap_or(cancel)
    }
}

impl From<dialogs::Message> for Question {
    fn from(message: dialogs::Message) -> Self {
        let (title, detail) = match (message.title.is_empty(), message.message.is_empty()) {
            (true, _) => (message.message, message.detail),
            (false, true) => (message.title, message.detail),
            (false, false) if message.detail.is_empty() => (message.title, message.message),
            (false, false) => (message.title, format!("{}\n{}", message.message, message.detail)),
        };
        let mut question = Question::new(title).detail(detail);
        (question.icon, question.tone) = match message.kind {
            MessageKind::Info => (Lucide::Info, Tone::Info),
            MessageKind::Question => (Lucide::CircleQuestionMark, Tone::Accent),
            MessageKind::Warning => (Lucide::TriangleAlert, Tone::Warning),
            MessageKind::Error => (Lucide::CircleAlert, Tone::Danger),
        };
        let labels =
            if message.buttons.is_empty() { vec![t!("common.actions.acknowledge")] } else { message.buttons };
        question.default = message.default_id.min(labels.len() - 1);
        question.cancel = message.cancel_id.min(labels.len() - 1);
        question.buttons = labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let kind = if index == question.default { ButtonKind::Primary } else { ButtonKind::Quiet };
                (label.into(), kind)
            })
            .collect();
        question
    }
}

/// Lets services ask through the window the user is in.
pub(crate) fn init(cx: &mut App) {
    let (questions, waiting) = async_channel::unbounded();
    dialogs::set_host(WindowHost { questions, main: std::thread::current().id() });
    cx.spawn(async move |cx| {
        while let Ok((message, reply)) = waiting.recv().await {
            let cancel = message.cancel_id;
            let answer = cx.update(|cx| {
                let (id, _) = Overlay::current(cx)?;
                let window = cx.windows().into_iter().find(|window| window.window_id() == id)?;
                window.update(cx, |_, window, cx| Question::from(message).ask(window, cx)).ok()
            });
            cx.spawn(async move |_| {
                let button = match answer {
                    Some(answer) => answer.await.button,
                    None => cancel,
                };
                let _ = reply.send(button).await;
            })
            .detach();
        }
    })
    .detach();
}
