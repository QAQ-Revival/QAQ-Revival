//! Shows a Mod of the current game in 3D, small and over the whole window.
//! `cargo run -p qaqr-ui-extras --example model -- <character> <Mod>`

use qaqr_ui::prelude::*;
use qaqr_ui_extras::preview3d::{ModelPreview, PreviewTarget, open_covers};

struct Example {
    preview: Entity<ModelPreview>,
    character: SharedString,
}

impl Render for Example {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let character = self.character.clone();
        div()
            .size_full()
            .bg(tokens.bg)
            .p(px(24.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(div().w(px(332.)).h(px(380.)).child(self.preview.clone()))
            .child(Button::new("covers", "批量封面").on_click(move |_, window, cx| {
                open_covers(character.clone(), window, cx);
            }))
    }
}

fn main() {
    let mut names = std::env::args().skip(1).map(SharedString::from);
    let character = names.next().unwrap_or_default();
    let name = names.next().unwrap_or_default();
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(move |cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(800.)), cx))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let target = PreviewTarget { character: character.clone(), name: name.clone(), title: name };
            let preview = cx.new(|cx| ModelPreview::new(target, window, cx));
            cx.new(|_| Example { preview, character })
        })
        .detach_and_log_err(cx);
    });
}
