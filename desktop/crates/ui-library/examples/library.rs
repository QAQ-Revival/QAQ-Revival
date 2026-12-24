//! The library page alone in a window: `cargo run -p qaqr-ui-library --example library`.
//!
//! `QAQR_CHARACTER` opens a character, `QAQR_COVER` cuts its cover out of a picture, `QAQR_IMPORT` imports
//! the files it names, divided by `|`, and `QAQR_IMPORT_TO` says for which character.
//! Set `QAQR_USER_DATA` and `QAQR_DATA_DIR` to folders with made-up data.

use std::{path::PathBuf, time::Duration};

use qaqr_core::games;
use qaqr_ui::{
    ambient::Ambient,
    prelude::*,
};
use qaqr_ui_library::{
    LibraryPage,
    imports::{self, ImportTarget},
    open_character, overview,
};

struct Frame {
    ambient: Entity<Ambient>,
    page: Entity<LibraryPage>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The space of the rail and the bar of the real window.
        div()
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(cx.tokens().fg)
            .child(self.ambient.clone())
            .child(
                div().absolute().inset_0().pl(px(76.)).pt(px(60.)).pr(px(8.)).pb(px(8.)).child(self.page.clone()),
            )
    }
}

fn main() {
    if let Err(error) = games::settings::initialize() {
        eprintln!("{error:#}");
    }
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(1200)).await;
                    let _ = cx.update(|window, cx| {
                        if let Ok(name) = std::env::var("QAQR_CHARACTER") {
                            if let Ok(picture) = std::env::var("QAQR_COVER") {
                                overview::cover::edit_character(name.clone().into(), picture.into(), window, cx);
                            }
                            open_character(name.into(), cx);
                        }
                        if let Ok(files) = std::env::var("QAQR_IMPORT") {
                            let paths = files.split('|').map(PathBuf::from).collect();
                            let character = std::env::var("QAQR_IMPORT_TO").ok().map(Into::into);
                            imports::start(paths, ImportTarget { character, ..Default::default() }, window, cx);
                        }
                    });
                })
                .detach();
            cx.new(|cx| {
                Frame { ambient: cx.new(|_| Ambient::default()), page: cx.new(|cx| LibraryPage::new(window, cx)) }
            })
        })
        .detach_and_log_err(cx);
    });
}
