//! What tests with a window need.

use std::sync::Once;

use gpui_kit::{App, TestAppContext};

use crate::theme::{self, Appearance, Mode, PRESETS};

/// Prepares theme and components. Preferences come from an empty folder, never from the user's.
pub fn init(cx: &mut TestAppContext) {
    static FOLDERS: Once = Once::new();
    FOLDERS.call_once(|| {
        let folder = std::env::temp_dir().join(format!("qaqr-ui-tests-{}", std::process::id()));
        for (name, part) in [("QAQR_USER_DATA", "profile"), ("QAQR_DATA_DIR", "data")] {
            // SAFETY: Windows guards the environment itself, and nothing here keeps pointers into it.
            unsafe { std::env::set_var(name, folder.join(part)) };
        }
    });
    cx.update(|cx: &mut App| {
        gpui_kit::init(cx);
        theme::apply(Appearance { mode: Mode::Dark, preset: PRESETS[0].id, accent: None }, cx);
    });
}
