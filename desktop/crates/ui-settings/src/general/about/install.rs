//! Installing a new version: download, preview, agreement, and going back.

use qaqr_core::api::maintenance::{
    InstallAction, InstallPhase, InstallStatus, InstallerState, LocalSummary, UpdateState,
};
use qaqr_ui::prelude::*;

use super::AboutPage;

fn phase_key(update: &InstallerState) -> &'static str {
    match update.phase {
        _ if update.waiting => "waiting",
        InstallPhase::Idle if update.interrupted => "interrupted",
        InstallPhase::Idle => "idle",
        InstallPhase::Downloading => "downloading",
        InstallPhase::Verifying => "verifying",
        InstallPhase::Ready => "ready",
        InstallPhase::Queued => "queued",
    }
}

fn text(name: &str) -> String {
    format!("settings.updates.install.{name}")
}

impl AboutPage {
    /// Nothing when there is nothing to install, to go back to or to report.
    pub(super) fn installation(&self, state: &UpdateState, cx: &mut Context<Self>) -> Option<AnyElement> {
        let update = state.installer.as_ref()?;
        let idle = update.phase == InstallPhase::Idle;
        let release = state.release.as_ref().filter(|_| state.update_available && !update.interrupted);
        if idle
            && release.is_none()
            && update.restore_version.is_none()
            && update.error.is_none()
            && update.result.is_none()
        {
            return None;
        }
        let percent = if update.total > 0 { 100 * update.received / update.total } else { 0 };
        let target = update.target.clone().unwrap_or_default();
        let title = t!(text(phase_key(update)), percent = percent, version = target);
        let summary = update.summary.as_ref().filter(|_| update.phase == InstallPhase::Ready);
        let local = summary.and_then(|summary| summary.local.as_ref());
        let description = match (update.phase, summary, release) {
            (InstallPhase::Ready, Some(plan), _) => t!(
                text("plan"),
                added = plan.added,
                changed = plan.changed,
                removed = plan.removed,
                preserved = plan.preserved
            ),
            (InstallPhase::Queued, ..) => t!(text("quit")),
            (InstallPhase::Idle, _, Some(release)) if release.portable => t!(text("explain")),
            (InstallPhase::Idle, _, Some(_)) => t!(text("missing")),
            _ => String::new(),
        };
        let mut row =
            SettingRow::new("installation", title).when(!description.is_empty(), |row| row.description(description));
        if let Some(problem) = &update.error {
            row = row.note(Tone::Danger, t!(text(&format!("errors.{}", problem.code)), file = problem.file));
        } else if let Some(result) = update.result.as_ref().filter(|_| idle) {
            let version = result.version.clone().unwrap_or_default();
            let (tone, name) = match result.status {
                InstallStatus::Installed => (Tone::Success, "installed"),
                InstallStatus::Restored => (Tone::Success, "restored"),
                InstallStatus::RolledBack => (Tone::Warning, "rolledBack"),
                InstallStatus::Failed if result.code.as_deref() == Some("previewChanged") => {
                    (Tone::Danger, "errors.previewChanged")
                }
                InstallStatus::Failed => (Tone::Danger, "failed"),
            };
            row = row.note(tone, t!(text(name), version = version));
        }
        if idle && let Some(release) = release.filter(|release| release.portable) {
            let version = release.version.clone();
            row = row.control(Button::new("download", t!(text("download"))).primary().icon(Lucide::Download).on_click(
                cx.listener(move |page, _, _, cx| {
                    page.install(InstallAction::Download { version: version.clone() }, cx)
                }),
            ));
        }
        if !idle {
            row = row.control(
                Button::new("cancel", t!("common.actions.cancel"))
                    .ghost()
                    .on_click(cx.listener(|page, _, _, cx| page.install(InstallAction::Cancel, cx))),
            );
        }
        if update.phase == InstallPhase::Ready {
            let (again, install) = (target.clone(), target.clone());
            row =
                row.control(Button::new("dry-run", t!(text("dryRun"))).on_click(cx.listener(move |page, _, _, cx| {
                    page.install(InstallAction::DryRun { version: again.clone() }, cx);
                })));
            if local.is_none() {
                row = row.control(Button::new("install", t!(text("schedule"))).primary().on_click(cx.listener(
                    move |page, _, _, cx| page.install(InstallAction::Install { version: install.clone() }, cx),
                )));
            }
        }
        if update.phase == InstallPhase::Downloading {
            row = row.child(ProgressBar::new((update.total > 0).then_some(percent as f32 / 100.)));
        }
        let restore = update.restore_version.clone().filter(|_| idle && !update.waiting);
        Some(
            SettingGroup::new(t!("desktop.settings.installation"))
                .child(row)
                .children(local.map(|local| self.local_build(state, update, local, &target, cx)))
                .children(restore.map(|version| {
                    SettingRow::new("restore", t!(text("previous"), version = version))
                        .description(t!(text("restoreHint")))
                        .control(Button::new("restore-version", t!(text("restore"))).on_click(cx.listener(
                            move |page, _, _, cx| {
                                page.install(InstallAction::Restore { version: version.clone() }, cx);
                            },
                        )))
                }))
                .into_any_element(),
        )
    }

    /// A locally deployed build is replaced only after the user agreed to this very preview.
    fn local_build(
        &self,
        state: &UpdateState,
        update: &InstallerState,
        local: &LocalSummary,
        target: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let review = update.review.clone().unwrap_or_default();
        let agreed = !review.is_empty() && self.consent.as_ref() == Some(&review);
        let plan = t!(
            text("localPlan"),
            version = state.current_version,
            original = local.original,
            appFiles = local.app_files,
            componentFiles = local.component_files,
            backupFiles = local.backup_files,
            size = local.bytes.div_ceil(1_048_576)
        );
        let names = local.components.join(", ");
        let (consent, version) = (review.clone(), target.to_owned());
        SettingRow::new("local-build", t!(text("localTitle"))).description(t!(text("localHint"))).stacked().control(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(plan)
                .when(!names.is_empty(), |lines| lines.child(t!(text("components"), names = names)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().flex_1().child(
                            Checkbox::new("local-consent", agreed).label(t!(text("localConsent"))).on_change(
                                cx.listener(move |page, on: &bool, _, cx| {
                                    page.consent = on.then(|| consent.clone());
                                    cx.notify();
                                }),
                            ),
                        ))
                        .child(
                            Button::new("confirm-local", t!(text("confirmLocal")))
                                .primary()
                                .disabled(!agreed)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    let (version, review) = (version.clone(), review.clone());
                                    page.install(InstallAction::ConfirmLocal { version, review }, cx);
                                })),
                        ),
                ),
        )
    }
}
