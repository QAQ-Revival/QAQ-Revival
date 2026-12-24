//! Whether Genshin Impact and its importer are ready to start, and what the last log says.

use qaqr_core::{
    api::genshin::{self, Check, CheckLevel, CheckReport, CheckSettingsChange, LogReport},
    task,
};
use qaqr_ui::{label::tooltip, prelude::*};

use crate::{
    games::{client::local_time, placeholder_rows},
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
};

pub struct CompatibilityPage {
    status: Entity<Status<CheckReport>>,
    acting: Acting,
}

impl Acts for CompatibilityPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

fn look(level: CheckLevel) -> (Tone, Lucide, &'static str) {
    match level {
        CheckLevel::Error => (Tone::Danger, Lucide::CircleX, "settings.genshin.check.needsFix"),
        CheckLevel::Warning => (Tone::Warning, Lucide::TriangleAlert, "settings.genshin.check.needsReview"),
        CheckLevel::Info => (Tone::Info, Lucide::Info, "settings.genshin.check.information"),
        CheckLevel::Ok => (Tone::Success, Lucide::Check, "settings.genshin.check.passed"),
    }
}

/// What was looked at and what was found.
fn check_row(check: &Check, tokens: &Tokens) -> impl IntoElement {
    let (tone, name, level) = look(check.level);
    let color = tone.color(tokens);
    div()
        .py(px(10.))
        .flex()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .id(SharedString::from(check.id.clone()))
                .pt(px(2.))
                .flex_none()
                .tooltip(tooltip(t!(level)))
                .child(icon(name, px(16.), color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().child(check.title.clone()))
                .child(
                    div()
                        .text_size(text::SMALL)
                        .line_height(px(18.))
                        .text_color(tokens.fg3)
                        .child(check.message.clone()),
                )
                .children(check.path.as_ref().map(|path| {
                    let path = path.display().to_string();
                    div().text_color(tokens.fg3).child(PathText::new(path))
                })),
        )
}

fn log_entry(log: &LogReport, tokens: &Tokens) -> impl IntoElement {
    let tail = if log.tail_only { t!("settings.genshin.check.logTailSuffix") } else { String::new() };
    let time = t!("settings.genshin.check.logModified", value = local_time(&log.modified_at), status = tail);
    let findings = log.hints.iter().map(|hint| {
        t!("settings.genshin.check.logFinding", title = hint.title, count = hint.count, advice = hint.advice)
    });
    let findings: Vec<_> = findings.collect();
    let none = findings.is_empty().then(|| t!("settings.genshin.check.noLogFindings"));
    div()
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(div().font_family(theme::FONT_MONO).text_size(text::SMALL).child(log.name.clone()))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(time)),
        )
        .children(findings.into_iter().map(|line| div().text_color(tokens.fg2).child(line)))
        .children(none.map(|line| div().text_size(text::SMALL).text_color(tokens.fg3).child(line)))
}

impl CompatibilityPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            status: Status::new(&[], genshin::genshin_check_environment, window, cx),
            acting: Acting::default(),
        }
    }

    fn change(&mut self, change: CheckSettingsChange, cx: &mut Context<Self>) {
        let work = task::attempt(move || genshin::genshin_update_check_settings(change));
        let done = |page: &mut Self, report: CheckReport, cx: &mut Context<Self>| {
            if let Some(message) = &report.message {
                say(message.clone(), cx);
            }
            page.status.update(cx, |status, cx| status.publish(report, cx));
        };
        act(self, "save", work, done, cx);
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let done = |_: &mut Self, file: Option<std::path::PathBuf>, cx: &mut Context<Self>| {
            if file.is_some() {
                say(t!("common.status.saved"), cx);
            }
        };
        act(self, "export", task::attempt(genshin::genshin_export_check), done, cx);
    }

    fn save_arguments(&mut self, text: &str, cx: &mut Context<Self>) {
        let known = self.status.read(cx).value().map(|report| report.launch_args.clone());
        if known.as_deref() != Some(text.trim()) {
            self.change(CheckSettingsChange { launch_args: Some(text.trim().into()), ..Default::default() }, cx);
        }
    }
}

impl SettingsPart for CompatibilityPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let status = self.status.read(cx);
        let reading = status.is_reading();
        let ready = status.value().is_some();
        head.action(
            Button::new("export", t!("settings.genshin.check.exportReport"))
                .ghost()
                .icon(Lucide::FileDown)
                .loading(self.acting.is("export"))
                .disabled(!ready)
                .on_click(cx.listener(|page, _, _, cx| page.export(cx))),
        )
        .action(
            Button::new("check", t!("settings.genshin.check.recheck"))
                .icon(Lucide::RefreshCw)
                .loading(reading)
                .on_click(cx.listener(|page, _, _, cx| page.status.update(cx, |status, cx| status.refresh(cx)))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for CompatibilityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(report) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(5)));
        };
        let busy = self.acting.is_busy();
        let (passed, flagged): (Vec<_>, Vec<_>) =
            report.checks.iter().partition(|check| check.level == CheckLevel::Ok);
        let summary = t!(
            "settings.genshin.check.summary",
            errors = report.summary.errors,
            warnings = report.summary.warnings,
            passed = report.summary.passed
        );
        let checks = SettingGroup::new(summary)
            .children(flagged.iter().map(|check| check_row(check, &tokens)))
            .when(!passed.is_empty(), |group| {
                let title = t!("settings.genshin.check.passedGroup", count = passed.len());
                group.child(
                    div().py(px(6.)).child(
                        Disclosure::new("passed", title)
                            .children(passed.iter().map(|check| check_row(check, &tokens))),
                    ),
                )
            });
        let start = SettingGroup::new("")
            .child(
                SettingRow::new("preflight", t!("settings.genshin.check.beforeLaunch"))
                    .description(t!("settings.genshin.check.beforeLaunchHint"))
                    .control(Switch::new("preflight", report.preflight_enabled).disabled(busy).on_change(
                        cx.listener(|page, enabled: &bool, _, cx| {
                            let change = CheckSettingsChange { preflight_enabled: Some(*enabled), ..Default::default() };
                            page.change(change, cx);
                        }),
                    )),
            )
            .child(
                SettingRow::new("arguments", t!("settings.genshin.check.launchArguments"))
                    .description(t!("settings.genshin.check.argumentsHint"))
                    .stacked()
                    .control(
                        TextField::new("arguments", report.launch_args.clone())
                            .mono()
                            .max_length(2048)
                            .disabled(busy)
                            .on_commit(cx.listener(|page, text: &SharedString, _, cx| page.save_arguments(text, cx))),
                    ),
            );
        let logs = Disclosure::new("logs", t!("settings.genshin.check.logClues"))
            .children(report.logs.iter().map(|log| log_entry(log, &tokens)))
            .when(report.logs.is_empty(), |logs| {
                logs.child(div().py(px(8.)).text_color(tokens.fg3).child(t!("settings.genshin.check.noLogs")))
            });
        page.child(checks).child(start).child(logs)
    }
}
