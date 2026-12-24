//! Shows the in-game window over a picture: `QAQR_STAGE=<picture> cargo run -p qaqr-ui-overlay
//! --example overlay --features driver`. Set `QAQR_USER_DATA` and `QAQR_DATA_DIR` to folders with
//! made-up data.

use gpui_kit::*;

fn main() {
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let picture = std::env::var_os("QAQR_STAGE").map(Into::into).unwrap_or_default();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(760.)), cx))),
            ..Default::default()
        };
        let stage = move |window: &mut Window, cx: &mut App| cx.new(|cx| qaqr_ui_overlay::Stage::new(picture, window, cx));
        gpui_kit::open_window(options, cx, stage).detach_and_log_err(cx);
    });
}
