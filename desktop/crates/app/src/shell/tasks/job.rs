//! Work in the background: builds, component updates, conversions.

use qaqr_core::{
    api::desktop::{Job, JobStatus, jobs_cancel, jobs_remove},
    i18n::translate,
    view::downloads::{duration, file_size, now},
};
use qaqr_ui::prelude::*;

use super::{
    Tasks,
    row::{Mark, Row},
};

/// A size, also when nothing has arrived yet.
fn size(bytes: u64) -> String {
    file_size(bytes).unwrap_or_else(|| "0 B".into())
}

pub fn fraction(job: &Job) -> Option<f32> {
    let progress = job.progress.as_ref().filter(|progress| progress.total > 0)?;
    Some((progress.done as f32 / progress.total as f32).min(1.))
}

/// A text the job names by its key.
fn text(key: &str, values: &std::collections::BTreeMap<String, String>) -> String {
    let values: Vec<(&str, &dyn std::fmt::Display)> =
        values.iter().map(|(name, value)| (name.as_str(), value as &dyn std::fmt::Display)).collect();
    translate(key, &values)
}

impl Tasks {
    pub(super) fn render_job(&self, job: &Job, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let running = job.status == JobStatus::Running;
        let now = now();
        let elapsed = duration((job.ended_at.unwrap_or(now) - job.started_at).max(0) as u64);
        let mark = match job.status {
            JobStatus::Running => Mark::Running(fraction(job)),
            JobStatus::Completed => Mark::Done,
            JobStatus::Error => Mark::Failed,
            JobStatus::Canceled => Mark::Canceled,
        };
        let mut row = Row::new(job.id.clone(), text(&job.title, &job.values), Lucide::Activity, mark);
        if running {
            let progress = job.progress.clone().unwrap_or_default();
            row = row
                .fact((!progress.phase.is_empty()).then(|| text(&progress.phase, &progress.values)))
                .fact((progress.total > 0).then(|| match progress.bytes {
                    true => format!("{} / {}", size(progress.done), size(progress.total)),
                    false => format!("{} / {}", progress.done, progress.total),
                }))
                .fact(elapsed);
        } else {
            row = row
                .fact((job.status == JobStatus::Canceled).then(|| t!("downloads.status.canceled")))
                .fact(t!("downloads.jobs.took", duration = elapsed));
        }
        if job.status == JobStatus::Error && !job.error.is_empty() {
            row = row.note(Tone::Danger, job.error.clone());
        }
        if let Some(failure) = self.failures.get(&job.id) {
            row = row.note(Tone::Danger, failure.clone());
        }
        let shown = self.logs.get(&job.id);
        if job.log_count > 0 {
            let label = if shown.is_some() { t!("downloads.jobs.hideLog") } else { t!("downloads.jobs.showLog") };
            let id = job.id.clone();
            row = row.action(
                IconButton::new("log", Lucide::ScrollText, label)
                    .small()
                    .active(shown.is_some())
                    .on_click(cx.listener(move |tasks, _, _, cx| tasks.toggle_log(id.clone(), cx))),
            );
        }
        let id = job.id.clone();
        if job.cancelable {
            row = row.action(IconButton::new("cancel", Lucide::X, t!("common.actions.cancel")).small().on_click(cx.listener(
                move |tasks, _, _, cx| {
                    if !jobs_cancel(&id) {
                        tasks.fail(&id, t!("downloads.jobs.errors.cancel"), cx);
                    }
                },
            )));
        } else if !running {
            row = row.action(IconButton::new("remove", Lucide::X, t!("downloads.jobs.remove")).small().on_click(
                cx.listener(move |tasks, _, _, cx| {
                    if !jobs_remove(&id) {
                        tasks.fail(&id, t!("downloads.jobs.errors.remove"), cx);
                    }
                }),
            ));
        }
        if let Some(log) = shown {
            row = row.below(
                div()
                    .id("log-lines")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .track_scroll(&log.scroll)
                    .p(px(10.))
                    .rounded(radius::CONTROL)
                    .bg(tokens.field)
                    .font_family(theme::FONT_MONO)
                    .text_size(text::TINY)
                    .text_color(tokens.fg2)
                    .children(log.lines.iter().map(|line| div().child(line.clone()))),
            );
        }
        row
    }
}
