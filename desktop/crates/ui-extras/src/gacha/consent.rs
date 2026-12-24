//! Before the first request: what is read, what is sent and to whom. And the page before there is
//! any record.

use qaqr_core::api::wuwa;
use qaqr_ui::prelude::*;

use super::GachaPage;

/// The servers of the game that are asked.
const ENDPOINTS: [&str; 2] = [
    "https://gmserver-api.aki-game2.com/gacha/record/query",
    "https://gmserver-api.aki-game2.net/gacha/record/query",
];

/// A column in the middle of the page with a title above its text.
fn column(mark: Lucide, title: String, tokens: &Tokens) -> Div {
    div()
        .w_full()
        .max_w(px(560.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tokens.accent_soft)
                .child(icon(mark, px(20.), tokens.accent_text)),
        )
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .text_size(text::TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
}

fn centered(id: &'static str, column: Div) -> impl IntoElement {
    div().size_full().child(ScrollArea::new(id).child(
        div().w_full().px(px(24.)).py(px(56.)).flex().justify_center().child(column),
    ))
}

impl GachaPage {
    pub(super) fn render_consent(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let paragraph = |text: String| div().text_color(tokens.fg2).line_height(relative(1.6)).child(text);
        let (accepted, pending) = (self.accepted, self.pending);
        centered(
            "consent",
            column(Lucide::ShieldCheck, t!("gacha.consentTitle"), &tokens)
                .child(paragraph(t!("gacha.consentRead")))
                .child(paragraph(t!("gacha.consentSend")))
                .child(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .rounded(radius::CONTROL)
                        .bg(tokens.control)
                        .font_family(theme::FONT_MONO)
                        .text_size(text::SMALL)
                        .children(ENDPOINTS.map(|address| div().truncate().child(address))),
                )
                .child(paragraph(t!("gacha.consentPrivacy")))
                .child(
                    Checkbox::new("accept", accepted).label(t!("gacha.consentCheck")).disabled(pending).on_change(
                        cx.listener(|this, accepted: &bool, _, cx| {
                            this.accepted = *accepted;
                            cx.notify();
                        }),
                    ),
                )
                .children(self.error.clone().map(|error| Notice::new(Tone::Danger, error)))
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            Button::new("use", t!("gacha.consentUse"))
                                .primary()
                                .disabled(!accepted)
                                .loading(pending)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.run(cx, |_| None, || wuwa::wuwa_gacha_authorize(true).map(Some));
                                })),
                        )
                        .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("gacha.consentSession"))),
                ),
        )
    }

    /// Without any record: the steps, the address and the other ways to get records.
    pub(super) fn render_beginning(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let busy = self.is_busy();
        let fetching = self.state.as_ref().is_some_and(|state| state.busy);
        centered(
            "beginning",
            column(Lucide::Sparkles, t!("gacha.title"), &tokens)
                .child(div().text_color(tokens.fg2).line_height(relative(1.6)).child(t!("gacha.emptyHelp")))
                .children(self.notices(cx))
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("fetch", t!("gacha.fetch"))
                                .primary()
                                .icon(Lucide::Download)
                                .loading(busy)
                                .on_click(cx.listener(|this, _, _, cx| this.fetch(cx))),
                        )
                        .when(fetching, |row| {
                            row.child(
                                Button::new("cancel", t!("gacha.cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                            )
                        })
                        .when(!busy, |row| {
                            row.child(
                                Button::new("import", t!("gacha.import"))
                                    .icon(Lucide::FileInput)
                                    .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
                            )
                        }),
                )
                .children(self.progress_line(cx))
                .child(div().h(px(1.)).my(px(8.)).bg(tokens.line))
                .child(self.source_panel(cx)),
        )
    }
}
