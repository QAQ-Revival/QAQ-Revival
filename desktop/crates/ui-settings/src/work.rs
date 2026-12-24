//! Core calls of a page, off the window's thread.

use std::path::PathBuf;

use qaqr_core::{api::desktop, error, task};
use qaqr_ui::prelude::*;

/// Runs a core call and hands the page its result. A failure is also shown as a message, unless
/// the user stopped the work.
pub(crate) fn act<V: 'static, T: Send + 'static>(
    cx: &mut Context<V>,
    work: impl FnOnce() -> error::Result<T> + Send + 'static,
    done: impl FnOnce(&mut V, Option<T>, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        let result = task::attempt(work).await;
        let _ = this.update(cx, |page, cx| {
            let value = match result {
                Ok(value) => Some(value),
                Err(error) => {
                    if !error::is_canceled(&error) {
                        Toast::error(&error).show(cx);
                    }
                    None
                }
            };
            done(page, value, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Opens a folder, or shows a file in its folder.
pub(crate) fn reveal(path: impl Into<PathBuf>, cx: &mut App) {
    let path = path.into();
    cx.spawn(async move |cx| {
        if let Err(error) = task::attempt(move || desktop::open_path_in_explorer(&path)).await {
            cx.update(|cx| Toast::error(&error).show(cx));
        }
    })
    .detach();
}

/// What a page reads before it can show anything.
#[derive(Default)]
pub(crate) enum Loaded<T> {
    #[default]
    Reading,
    Failed(SharedString),
    Ready(T),
}

impl<T> Loaded<T> {
    pub fn get(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }
    pub fn get_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }
    /// Takes an answer. What is known stays when reading it again fails.
    pub fn receive(&mut self, result: error::Result<T>, cx: &mut App) {
        match result {
            Ok(value) => *self = Self::Ready(value),
            Err(error) if self.get().is_some() => Toast::error(&error).show(cx),
            Err(error) => *self = Self::Failed(format!("{error:#}").into()),
        }
    }
    /// What stands in the place of a page that has nothing to show yet: rows to come, or the error
    /// with a way to try again.
    pub fn placeholder(&self, retry: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
        match self {
            Self::Failed(reason) => {
                div().py(px(10.)).child(InlineError::new(reason.clone()).on_retry(retry)).into_any_element()
            }
            _ => div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(26.))
                .pt(px(8.))
                .children((0..5).map(|index| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(Skeleton::new().width(px(120. + 34. * (index * 2 % 5) as f32)).height(px(14.)))
                        .child(Skeleton::new().width(px(150.)).height(px(26.)))
                }))
                .into_any_element(),
        }
    }
}

/// Reads what a page shows; `slot` says where it is kept.
pub(crate) fn read<V: 'static, T: Send + 'static>(
    cx: &mut Context<V>,
    work: impl FnOnce() -> error::Result<T> + Send + 'static,
    slot: impl FnOnce(&mut V) -> &mut Loaded<T> + 'static,
) {
    cx.spawn(async move |this, cx| {
        let result = task::attempt(work).await;
        let _ = this.update(cx, |page, cx| {
            slot(page).receive(result, cx);
            cx.notify();
        });
    })
    .detach();
}

/// `1.5 GB`, as the previous manager wrote sizes.
pub(crate) fn bytes(value: u64) -> String {
    const KB: u64 = 1024;
    match value {
        0..KB => format!("{value} B"),
        KB..0x10_0000 => format!("{} KB", (value as f64 / 1024.).round()),
        0x10_0000..0x4000_0000 => format!("{:.1} MB", value as f64 / 1_048_576.),
        _ => format!("{:.1} GB", value as f64 / 1_073_741_824.),
    }
}

/// A moment in local time, from milliseconds since 1970.
pub(crate) fn moment(milliseconds: i64) -> String {
    use chrono::{Local, TimeZone};
    let time = Local.timestamp_millis_opt(milliseconds).single();
    time.map(|time| time.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}
