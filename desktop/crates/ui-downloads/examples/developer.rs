//! Shows a sheet of developer mode with made-up data:
//! `cargo run -p qaqr-ui-downloads --features preview --example developer -- cloud`.

use qaqr_ui::{ambient::Ambient, prelude::*};
use qaqr_ui_downloads::market::{self, DeveloperMenu, preview};

struct Page {
    ambient: Entity<Ambient>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .relative()
            .bg(tokens.bg)
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.ambient.clone())
            .child(div().absolute().inset_0().p(px(12.)).flex().justify_end().child(DeveloperMenu))
    }
}

fn main() {
    let shown = std::env::args().nth(1).or_else(|| std::env::var("QAQR_OPEN").ok()).unwrap_or_default();
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(move |cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        market::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
            let page = cx.new(|cx| {
                cx.observe(&cx.session(), |_, _, cx| cx.notify()).detach();
                Page { ambient: cx.new(|_| Ambient::default()) }
            });
            window.defer(cx, move |window, cx| preview::show(&shown, window, cx));
            page
        })
        .detach_and_log_err(cx);
    });
}
