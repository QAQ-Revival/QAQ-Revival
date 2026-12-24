//! The bar that the content of a source scrolls beneath.

use qaqr_ui::prelude::*;

pub const BAR: Pixels = px(58.);

/// What is shown at the left, tools at the right.
#[derive(IntoElement)]
pub struct ContentBar {
    title: AnyElement,
    tools: Vec<AnyElement>,
}

impl ContentBar {
    pub fn new(title: impl IntoElement) -> Self {
        Self { title: title.into_any_element(), tools: Vec::new() }
    }
    pub fn tool(mut self, tool: impl IntoElement) -> Self {
        self.tools.push(tool.into_any_element());
        self
    }
}

impl RenderOnce for ContentBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(BAR)
            .rounded_t(radius::ISLAND - px(1.))
            .bar(&tokens)
            .border_b_1()
            .border_color(tokens.line)
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            // Clicks and the wheel are not for the cards behind the bar.
            .occlude()
            .child(div().flex_1().min_w_0().pl(px(4.)).child(self.title))
            .child(
                div()
                    .flex()
                    .flex_shrink(1.)
                    .flex_grow(1.)
                    .min_w_0()
                    .justify_end()
                    .items_center()
                    .gap(px(8.))
                    .children(self.tools),
            )
    }
}

/// The name of what is shown, with a remark after it.
pub fn title(name: String, remark: Option<String>, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens();
    let name = SharedString::from(name);
    div()
        .min_w_0()
        .flex()
        .items_end()
        .gap(px(10.))
        .child(
            div()
                .id("title")
                .truncate()
                .font_family(theme::FONT_DISPLAY)
                .text_size(text::TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.clone())
                .tooltip(qaqr_ui::label::tooltip(name)),
        )
        .when_some(remark, |line, remark| {
            // On the baseline of the name.
            line.child(div().flex_none().pb(px(4.)).text_size(text::SMALL).text_color(tokens.fg3).child(remark))
        })
}
