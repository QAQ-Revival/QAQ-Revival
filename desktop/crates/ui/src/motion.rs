//! Movement. Short, eased out, and only where it explains a change.

use std::time::{Duration, Instant};

use gpui_kit::{App, ElementId, Window};

use crate::theme::ThemeExt;

/// Hover and press.
pub const QUICK: Duration = Duration::from_millis(120);
/// Selection, switches, menus.
pub const NORMAL: Duration = Duration::from_millis(190);
/// Dialogs and panels.
pub const SLOW: Duration = Duration::from_millis(280);

pub fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}

pub fn ease_in_out(progress: f32) -> f32 {
    if progress < 0.5 { 4. * progress.powi(3) } else { 1. - (2. - 2. * progress).powi(3) / 2. }
}

/// How far a movement of `duration` that began at `since` has come, 1 when it is over or when
/// effects are turned off.
pub fn progress(since: Instant, duration: Duration, cx: &App) -> f32 {
    if !cx.tokens().effects {
        return 1.;
    }
    (since.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.)
}

struct Moving {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

/// A value that glides to `target` whenever the target changes. The first call starts there.
///
/// ```ignore
/// let on = animate(("switch", id), if checked { 1. } else { 0. }, motion::NORMAL, window, cx);
/// ```
pub fn animate(id: impl Into<ElementId>, target: f32, duration: Duration, window: &mut Window, cx: &mut App) -> f32 {
    let state = window.use_keyed_state(id, cx, |_, _| Moving { from: target, to: target, since: None });
    let (value, moving) = {
        let state = state.read(cx);
        match state.since {
            None => (state.to, false),
            Some(since) => {
                let progress = since.elapsed().as_secs_f32() / duration.as_secs_f32();
                if progress >= 1. {
                    (state.to, false)
                } else {
                    (state.from + (state.to - state.from) * ease_out(progress), true)
                }
            }
        }
    };
    if state.read(cx).to != target {
        // Changing the state here must not notify the view that is rendering.
        state.update(cx, |state, _| state.start(value, target));
        window.request_animation_frame();
    } else if moving {
        window.request_animation_frame();
    }
    value
}

impl Moving {
    fn start(&mut self, from: f32, to: f32) {
        *self = Self { from, to, since: Some(Instant::now()) };
    }
}
