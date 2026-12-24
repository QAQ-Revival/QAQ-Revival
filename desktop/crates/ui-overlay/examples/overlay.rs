//! Shows the in-game window over a picture: `QAQR_STAGE=<picture> cargo run -p qaqr-ui-overlay
//! --example overlay --features driver`. Set `QAQR_USER_DATA` and `QAQR_DATA_DIR` to folders with
//! made-up data.
//!
//! Without a picture the real window is made beside an empty one and stays hidden; the driver
//! finds it with `windows` and can take pictures of it.

use gpui_kit::*;
use qaqr_ui_overlay::{OverlayWindow, Stage};

struct Empty(#[allow(dead_code)] Entity<OverlayWindow>);

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn main() {
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(760.)), cx))),
            ..Default::default()
        };
        match std::env::var_os("QAQR_STAGE") {
            Some(picture) => {
                let stage = move |window: &mut Window, cx: &mut App| cx.new(|cx| Stage::new(picture.into(), window, cx));
                gpui_kit::open_window(options, cx, stage).detach_and_log_err(cx);
            }
            None => {
                let overlay = OverlayWindow::start(cx);
                let rehearsed = overlay.clone();
                gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Empty(overlay))).detach_and_log_err(cx);
                cx.spawn(async move |cx| {
                    // The games are read by then.
                    cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                    rehearsed.update(cx, |overlay, cx| overlay.rehearse(cx));
                })
                .detach();
            }
        }
    });
}
