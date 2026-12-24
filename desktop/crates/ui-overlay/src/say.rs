//! Short messages at the foot of the window.

use qaqr_core::error;
use qaqr_ui::prelude::*;

pub fn done(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    Toast::new(text).success().show_in(window, cx);
}

pub fn note(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    Toast::new(text).show_in(window, cx);
}

/// Says nothing about work the user stopped.
pub fn failed(failure: &anyhow::Error, window: &mut Window, cx: &mut App) {
    if !error::is_canceled(failure) {
        Toast::new(failure.to_string()).danger().show_in(window, cx);
    }
}
