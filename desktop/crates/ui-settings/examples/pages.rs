//! The settings alone in a window, at the page named by `QAQR_PAGE`, to look at them with made-up games: set
//! `QAQR_USER_DATA` and `QAQR_DATA_DIR` to folders with a configuration of your own. It opens a window, so scripts
//! start it on a hidden desktop.

use qaqr_core::games::settings;
use qaqr_ui::{ambient::Ambient, prelude::*};
use qaqr_ui_settings::SettingsPage;

struct Frame {
    ambient: Entity<Ambient>,
    page: Entity<SettingsPage>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.ambient.clone())
            // The place the rail and the bar take in the program.
            .child(div().absolute().inset_0().pl(px(76.)).pt(px(60.)).pr(px(8.)).pb(px(8.)).child(self.page.clone()))
    }
}

fn main() {
    if let Err(error) = settings::initialize() {
        eprintln!("{error:#}");
    }
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let page = std::env::var("QAQR_PAGE").unwrap_or_else(|_| "loader-overview".into());
        session::open(Route::GameSettings(Some(page.into())), cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Frame {
                ambient: cx.new(|_| Ambient::default()),
                page: cx.new(|cx| SettingsPage::new(window, cx)),
            })
        })
        .detach_and_log_err(cx);
    });
}
