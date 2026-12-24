//! What was converted before, with its backup.

use qaqr_core::api::maintenance::RunStatus;
use qaqr_ui::prelude::*;

use super::{TexturesPage, Work, label};
use crate::work::bytes;

fn status(status: RunStatus) -> Option<String> {
    let name = match status {
        RunStatus::Completed => "completed",
        RunStatus::PartlyRestored => "partlyRestored",
        RunStatus::RollbackFailed => "rollbackFailed",
        _ => return None,
    };
    Some(label(&format!("runStatus.{name}")))
}

fn time(stamp: &str) -> String {
    let time = chrono::DateTime::parse_from_rfc3339(stamp).map(|time| time.with_timezone(&chrono::Local));
    time.map_or_else(|_| stamp.to_owned(), |time| time.format("%Y-%m-%d %H:%M").to_string())
}

impl TexturesPage {
    /// Below the list: how many more textures there are, and the runs that can be undone.
    pub(super) fn runs(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let report = self.report.get();
        let more = report
            .filter(|report| report.truncated > 0)
            .map(|report| t!("settings.textures.truncated", count = report.items.len(), rest = report.truncated));
        let runs = report.map_or(&[][..], |report| &report.runs);
        let busy = self.working.is_some();
        let quiet = |text: String| div().py(px(12.)).text_size(text::SMALL).text_color(tokens.fg3).child(text);
        div().w_full().flex().flex_col().children(more.map(quiet)).child(
            div().pt(px(28.)).child(
                SettingGroup::new(label("runsTitle"))
                    .when(runs.is_empty(), |group| group.child(quiet(label("runsEmpty"))))
                    .children(runs.iter().map(|run| {
                        let sizes = t!(
                            "settings.textures.runSizes",
                            before = bytes(run.size_before),
                            after = bytes(run.size_after)
                        );
                        let id = SharedString::from(run.run_id.clone());
                        let (restored, discarded) = (run.run_id.clone(), run.run_id.clone());
                        SettingRow::new(
                            id.clone(),
                            t!("settings.textures.run", time = time(&run.created_at), count = run.replaced),
                        )
                        .description(
                            [Some(sizes), status(run.status)].into_iter().flatten().collect::<Vec<_>>().join(" · "),
                        )
                        .control(
                            Button::new(SharedString::from(format!("discard-{id}")), label("discard"))
                                .ghost()
                                .loading(self.working == Some(Work::Discard(run.run_id.clone())))
                                .disabled(busy)
                                .on_click(cx.listener(move |page, _, window, cx| {
                                    page.ask_to_discard(discarded.clone(), window, cx);
                                })),
                        )
                        .control(
                            Button::new(SharedString::from(format!("restore-{id}")), label("restore"))
                                .icon(Lucide::RotateCcw)
                                .loading(self.working == Some(Work::Restore(run.run_id.clone())))
                                .disabled(busy)
                                .on_click(cx.listener(move |page, _, _, cx| page.restore(restored.clone(), cx))),
                        )
                    })),
            ),
        )
    }
}
