//! What a settings page shows of the world outside, and the actions that change it.

use std::{future::Future, sync::Arc};

use qaqr_core::{
    api::install::{COMPONENTS_CHANGED, ComponentSource, GAME_UPDATES_CHANGED},
    error::{Result, is_canceled},
    task,
};
use qaqr_ui::prelude::*;

/// A state read from disk. It is read again whenever it may have changed: the page is opened, a game or a loader was
/// changed elsewhere, or the user comes back to the window, often from the game. A hidden page waits until it is shown.
pub struct Status<T> {
    read: Arc<dyn Fn() -> Result<T> + Send + Sync>,
    value: Option<T>,
    error: Option<SharedString>,
    /// Names the newest read. Answers of older ones are dropped.
    latest: usize,
    reading: bool,
    shown: bool,
    this: WeakEntity<Self>,
}

impl<T: Send + 'static> Status<T> {
    /// Creates a state for a page, which is drawn again when it changes. `sources` are the components it tells of.
    pub fn new<P: 'static>(
        sources: &'static [ComponentSource],
        read: impl Fn() -> Result<T> + Send + Sync + 'static,
        window: &mut Window,
        cx: &mut Context<P>,
    ) -> Entity<Self> {
        let status = cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(&cx.session(), |status, _, event: &SessionEvent, cx| {
                if *event == SessionEvent::GamesChanged {
                    status.refresh(cx);
                }
            })
            .detach();
            cx.observe_window_activation(window, |status, window, cx| {
                if window.is_window_active() {
                    status.refresh(cx);
                }
            })
            .detach();
            if !sources.is_empty() {
                cx.spawn(async move |this, cx| {
                    let mut changes = COMPONENTS_CHANGED.stream();
                    while let Some(change) = changes.next().await {
                        if change.source.is_some_and(|source| !sources.contains(&source)) {
                            continue;
                        }
                        if this.update(cx, |status, cx| status.refresh(cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                // A finished check found other releases.
                cx.spawn(async move |this, cx| {
                    let mut checks = GAME_UPDATES_CHANGED.stream();
                    while let Some(record) = checks.latest().await {
                        if !record.checking && this.update(cx, |status, cx| status.refresh(cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Self {
                read: Arc::new(read),
                value: None,
                error: None,
                latest: 0,
                reading: false,
                shown: false,
                this: cx.weak_entity(),
            }
        });
        cx.observe(&status, |_, _, cx| cx.notify()).detach();
        status
    }

    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Why the last read failed, with a button that reads again.
    pub fn failure(&self) -> Option<InlineError> {
        let (error, this) = (self.error.clone()?, self.this.clone());
        let retry = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |status, cx| status.refresh(cx));
        };
        Some(InlineError::new(error).busy(self.reading).on_retry(retry))
    }

    /// Nothing was read yet, and nothing failed.
    pub fn is_loading(&self) -> bool {
        self.value.is_none() && self.error.is_none()
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// Call it from the page's `shown`.
    pub fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;
        if shown {
            self.refresh(cx);
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        self.latest += 1;
        self.reading = true;
        let (id, read) = (self.latest, self.read.clone());
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || read()).await;
            let _ = this.update(cx, |status, cx| {
                if status.latest != id {
                    return;
                }
                status.reading = false;
                match result {
                    Ok(value) => {
                        status.value = Some(value);
                        status.error = None;
                    }
                    Err(error) => status.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Takes a newer state an action answered with, so it need not be read.
    pub fn publish(&mut self, value: T, cx: &mut Context<Self>) {
        self.latest += 1;
        self.reading = false;
        self.value = Some(value);
        self.error = None;
        cx.notify();
    }
}

/// The one action a page carries out at a time, and why the last one failed.
#[derive(Default)]
pub struct Acting {
    running: Option<SharedString>,
    error: Option<SharedString>,
}

impl Acting {
    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// True while the action with this id runs, for the spinner of its button.
    pub fn is(&self, id: &str) -> bool {
        self.running.as_deref() == Some(id)
    }

    pub fn fail(&mut self, error: impl Into<SharedString>) {
        self.error = Some(error.into());
    }

    /// Forgets the last failure, when the page is left.
    pub fn clear(&mut self) {
        self.error = None;
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// The failure as a notice above the page's groups.
    pub fn notice(&self) -> Option<Notice> {
        self.error.clone().map(|error| Notice::new(Tone::Danger, error))
    }
}

/// A page with actions.
pub trait Acts: Sized + 'static {
    fn acting(&mut self) -> &mut Acting;
}

/// Runs an action of a page unless one is running, and hands its result to `done`. A failure stays on the page until
/// the next action. A canceled one is not told.
pub fn act<P: Acts, T: 'static>(
    page: &mut P,
    id: impl Into<SharedString>,
    work: impl Future<Output = Result<T>> + 'static,
    done: impl FnOnce(&mut P, T, &mut Context<P>) + 'static,
    cx: &mut Context<P>,
) {
    let acting = page.acting();
    if acting.is_busy() {
        return;
    }
    acting.running = Some(id.into());
    acting.error = None;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let result = work.await;
        let _ = this.update(cx, |page, cx| {
            page.acting().running = None;
            match result {
                Ok(value) => done(page, value, cx),
                Err(error) if is_canceled(&error) => {}
                Err(error) => page.acting().fail(format!("{error:#}")),
            }
            cx.notify();
        });
    })
    .detach();
}

/// A handler of a page for controls that tell nothing but that they were used.
pub fn handler<P: 'static>(
    cx: &Context<P>,
    run: impl Fn(&mut P, &mut Window, &mut Context<P>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let page = cx.weak_entity();
    move |window, cx| {
        let _ = page.update(cx, |page, cx| run(page, window, cx));
    }
}

/// Says that something worked.
pub fn say(text: impl Into<SharedString>, cx: &mut App) {
    Toast::new(text).success().show(cx);
}
