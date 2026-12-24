//! Short messages about what was done. They appear in the window the user is in.

use gpui_kit::{App, SharedString};
use qaqr_ui::toast::Toast;

pub fn info(text: impl Into<SharedString>, cx: &mut App) {
    Toast::new(text).info().show(cx);
}

pub fn success(text: impl Into<SharedString>, cx: &mut App) {
    Toast::new(text).success().show(cx);
}

pub fn warning(text: impl Into<SharedString>, cx: &mut App) {
    Toast::new(text).warning().show(cx);
}

pub fn error(text: impl Into<SharedString>, cx: &mut App) {
    Toast::new(text).danger().show(cx);
}

/// A message with something to do about it.
pub fn offer(
    text: impl Into<SharedString>,
    action: impl Into<SharedString>,
    run: impl Fn(&mut App) + 'static,
    cx: &mut App,
) {
    Toast::new(text).info().action(action, move |_, cx| run(cx)).show(cx);
}
