//! How a publication goes and what came of it.

use qaqr_core::{
    api::developer::{PublishLinks, PublishMode},
    view::publish::{PublishPhase, PublishState},
};
use qaqr_ui::prelude::*;

use super::PublishSheet;
use crate::market::parts::{self, copy_text};

/// The link of the direct download is made after this step, so only then its upload can be repeated.
const UPLOAD_STEP: u32 = 4;
/// What the head, the foot and the state need of the height of the sheet.
const AROUND_LOG: Pixels = px(400.);

impl PublishSheet {
    /// `height` is that of the window, which the sheet fills.
    pub(super) fn progress(&self, height: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens();
        let page = div().flex().flex_col().gap(px(18.));
        let publishing = self.publishing.upgrade();
        let Some(task) = publishing.as_ref().and_then(|publishing| publishing.read(cx).task(self.id)) else { return page };
        let state = &task.state;
        let status = match state.phase {
            PublishPhase::Publishing => self.running(state, tokens, cx).into_any_element(),
            PublishPhase::Done => done(state, tokens).into_any_element(),
            _ => {
                let reader = cx.entity();
                let copy = Button::new("copy-failure", t!("market.cloud.copyLogs"))
                    .small()
                    .on_click(move |_, _, cx| copy_text(reader.read(cx).report_text(cx), cx));
                let title = t!("market.publish.failed");
                Notice::new(Tone::Danger, state.result.clone()).title(title).action(copy).into_any_element()
            }
        };
        let (reader, copier) = (cx.entity(), cx.entity());
        // A failure without anything before it is all the log would show.
        let only_failure = state.phase == PublishPhase::Failed && state.logs.len() == 1;
        let log = (!state.logs.is_empty() && !only_failure).then(|| {
            self.log.render(
                state.logs.len(),
                (height - AROUND_LOG).max(px(180.)),
                move |cx| copier.read(cx).report_text(cx),
                cx.listener(|this, _, _, cx| {
                    this.log.open = !this.log.open;
                    cx.notify();
                }),
                move |index, cx| reader.read(cx).state(cx)?.logs.get(index).cloned(),
            )
        });
        page.child(status).children(log)
    }

    /// The result and the log, for a message to somebody.
    fn report_text(&self, cx: &App) -> String {
        let text = |state: &PublishState| format!("{}\n\n{}", state.result, state.log_text());
        self.state(cx).map(text).unwrap_or_default().trim().to_owned()
    }

    fn running(&self, state: &PublishState, tokens: &Tokens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let upload = state.metrics.as_ref().filter(|metrics| !metrics.speed.is_empty()).map(|metrics| {
            let speed = t!("market.publish.r2UploadSpeed", speed = metrics.speed);
            if metrics.percent.is_empty() {
                speed
            } else {
                format!("{speed} · {}% · {}/{}", metrics.percent, metrics.transferred, metrics.total)
            }
        });
        let fraction = (state.total > 0).then(|| (state.step as f32 / state.total as f32).min(1.));
        let retry = (state.links.mod_id.is_some() && state.step >= UPLOAD_STEP).then(|| {
            div().flex().child(
                Button::new("stop-and-retry", t!("market.publish.stopAndRetryR2"))
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.start(PublishMode::RetryR2, &[], cx))),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(parts::progress(
                state.message.clone(),
                Some(format!("{}/{}", state.step, state.total)),
                fraction,
                upload,
                tokens,
            ))
            .children(retry)
    }
}

fn done(state: &PublishState, tokens: &Tokens) -> impl IntoElement + use<> {
    let PublishLinks { mod_id, baidu, quark, .. } = &state.links;
    let link = |id: &'static str, text: String, address: &str| {
        let address = address.to_owned();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(IconButton::new(id, Lucide::Copy, t!("common.actions.copy")).small().on_click(move |_, _, cx| copy_text(address.clone(), cx)))
    };
    let speed = state.metrics.as_ref().filter(|metrics| !metrics.speed.is_empty());
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(Notice::new(Tone::Success, state.result.clone()))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_color(tokens.fg2)
                .children(mod_id.map(|id| link("copy-id", t!("market.publish.marketId", modId = id), &id.to_string())))
                .when(!quark.is_empty(), |rows| rows.child(link("copy-quark", t!("market.publish.quarkLinkSaved"), quark)))
                .when(!baidu.is_empty(), |rows| rows.child(link("copy-baidu", t!("market.publish.baiduLinkSaved"), baidu)))
                .children(speed.map(|metrics| div().child(t!("market.publish.r2Speed", speed = metrics.speed)))),
        )
}
