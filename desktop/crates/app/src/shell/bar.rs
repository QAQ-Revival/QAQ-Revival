//! The bar at the top: which game this is and how it stands, what is going on, and starting it.

use qaqr_ui::prelude::*;

pub const HEIGHT: Pixels = px(60.);

pub struct Bar;

impl Bar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.session(), |_, _, cx| cx.notify()).detach();
        Self
    }

    fn render_game(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let game = cx.session().read(cx).game().cloned();
        let name = game.map_or_else(|| t!("navigation.chooseGame"), |game| game.name);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(12.))
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::FONT_DISPLAY)
                    .text_size(text::TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.fg)
                    .child(name),
            )
    }
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .pr(px(6.))
            .child(self.render_game(cx))
            .child(super::controls::window_buttons(window, cx))
    }
}
