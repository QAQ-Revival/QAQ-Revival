//! Opening the main window.

use qaqr_ui::{prelude::*, session as pages};

use crate::{route, shell::Shell};

const MIN_SIZE: Size<Pixels> = size(px(960.), px(640.));

pub fn open(cx: &mut App) {
    if let Some(route) = std::env::var("QAQR_OPEN").ok().as_deref().and_then(route::parse) {
        pages::open(route, cx);
    }
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some("QAQ-Revival".into()), appears_transparent: true, ..Default::default() }),
        window_min_size: Some(MIN_SIZE),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Shell::new(window, cx))).detach_and_log_err(cx);
}
