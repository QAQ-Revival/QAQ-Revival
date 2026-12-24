//! How the next start of Genshin Impact avoids its error.

use std::{path::PathBuf, time::Duration};

use qaqr_core::{
    api::genshin::{self, AntiCrashChange, AntiCrashReport, AntiCrashSettings, InjectMode, SessionReport},
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    games::placeholder_rows,
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

/// A session starts from the bar and ends with the game, both outside this page.
const LOOK_EVERY: Duration = Duration::from_millis(2500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    None,
    /// A copy of the game under a random name.
    Twin,
    /// Another component in the place of the loader's.
    Custom,
}

pub struct AntiErrorPage {
    status: Entity<Status<AntiCrashReport>>,
    /// The last change was saved while the page is open.
    saved: bool,
    looking: Option<Task<()>>,
    acting: Acting,
}

impl Acts for AntiErrorPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

fn mode_name(mode: InjectMode) -> String {
    match mode {
        InjectMode::Default => t!("settings.genshin.injection.followXxmi"),
        InjectMode::Hook => "Hook".into(),
        InjectMode::Direct => "Direct".into(),
    }
}

/// The plan the settings stand for, nothing when both are on.
fn plan(settings: &AntiCrashSettings) -> Option<Plan> {
    match (settings.twin, settings.custom_dll) {
        (true, true) => None,
        (true, false) => Some(Plan::Twin),
        (false, true) => Some(Plan::Custom),
        (false, false) => Some(Plan::None),
    }
}

impl AntiErrorPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = Status::new(&[], genshin::genshin_get_anti_crash, window, cx);
        Self { status, saved: false, looking: None, acting: Acting::default() }
    }

    /// Follows a session. Only a report that differs is drawn.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let Ok(report) = task::attempt(genshin::genshin_get_anti_crash).await else { continue };
                let shown = this.update(cx, |page, cx| {
                    let known = page.status.read(cx).value().map(|known| known.revision.clone());
                    if !page.acting.is_busy() && known.as_ref() != Some(&report.revision) {
                        page.status.update(cx, |status, cx| status.publish(report, cx));
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        }));
    }

    fn save(&mut self, change: AntiCrashChange, cx: &mut Context<Self>) {
        self.saved = false;
        let work = task::attempt(move || genshin::genshin_update_anti_crash(change));
        let done = |page: &mut Self, report, cx: &mut Context<Self>| {
            page.saved = true;
            page.status.update(cx, |status, cx| status.publish(report, cx));
        };
        act(self, "save", work, done, cx);
    }

    fn choose_dll(&mut self, cx: &mut Context<Self>) {
        let work = task::attempt(genshin::genshin_select_custom_dll);
        let done = |page: &mut Self, path: Option<PathBuf>, cx: &mut Context<Self>| {
            if path.is_some() {
                page.save(AntiCrashChange { custom_dll_path: path, ..Default::default() }, cx);
            }
        };
        act(self, "choose", work, done, cx);
    }

    fn clean_up(&mut self, cx: &mut Context<Self>) {
        let work = task::attempt(|| {
            let result = genshin::genshin_anti_crash_cleanup();
            Ok((result, genshin::genshin_get_anti_crash()?))
        });
        let done = |page: &mut Self, (result, report): (genshin::Cleanup, _), cx: &mut Context<Self>| {
            page.status.update(cx, |status, cx| status.publish(report, cx));
            if result.cleaned {
                say(t!("settings.genshin.session.cleaned"), cx);
            } else if result.notes.is_empty() {
                page.acting.fail(t!("settings.genshin.session.cleanupFailed"));
            } else {
                page.acting.fail(result.notes.join("；"));
            }
        };
        act(self, "clean", work, done, cx);
    }

    fn session(&self, session: &SessionReport, cx: &mut Context<Self>) -> SettingGroup {
        let started = super::super::client::local_time(&session.created_at);
        let plan = if session.dll_swap.is_some() {
            t!("settings.genshin.plan.customComponent")
        } else if !session.twin_name.is_empty() {
            t!("settings.genshin.plan.twin")
        } else {
            t!("settings.genshin.plan.disabled")
        };
        let summary = t!(
            "settings.genshin.session.planSummary",
            status = plan,
            label = mode_name(session.inject_mode),
            // Texts from before the launcher went have a place for its own mode.
            otherStatus = ""
        );
        let mut lines = vec![summary];
        if !session.twin_name.is_empty() {
            let state = if session.twin_ready { "readySuffix" } else { "fileChangedSuffix" };
            lines.push(format!(
                "{}{}{}",
                t!("settings.genshin.session.randomCopyPrefix"),
                session.twin_name,
                t!(format!("settings.genshin.session.{state}"))
            ));
        }
        if let Some(swap) = &session.dll_swap {
            let name = swap.source.file_name().map(|name| name.to_string_lossy().into_owned());
            let name = name.unwrap_or_else(|| "d3d11.dll".into());
            lines.push(format!("{}{name}", t!("settings.genshin.session.customComponentPrefix")));
        }
        if let Some(original) = &session.original_dll {
            let state = if original.created { "temporaryCopySuffix" } else { "existingFileSuffix" };
            lines.push(format!(
                "{}original_d3d11.dll{}",
                t!("settings.genshin.session.originalComponentPrefix"),
                t!(format!("settings.genshin.session.{state}"))
            ));
        }
        if session.manual_start {
            let target = if session.twin_name.is_empty() { "gameTarget" } else { "randomCopyTarget" };
            let target = t!(format!("settings.genshin.session.{target}"));
            lines.push(t!("settings.genshin.session.manualLaunchHint", status = target));
        }
        if session.network_block {
            lines.push(t!("settings.genshin.session.networkBlocked", rulesCount = session.rules.len()));
        }
        let ending = if session.watcher_active { "autoCleanupHint" } else { "recoveryKeptHint" };
        let tokens = cx.tokens();
        SettingGroup::new(t!("settings.genshin.session.title"))
            .description(t!("settings.genshin.session.startedAt", value = started))
            .action(
                Button::new("clean", t!("settings.genshin.session.cleanNow"))
                    .small()
                    .loading(self.acting.is("clean"))
                    .disabled(self.acting.is_busy())
                    .on_click(cx.listener(|page, _, _, cx| page.clean_up(cx))),
            )
            .child(
                div()
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_color(tokens.fg2)
                    .children(lines.into_iter().map(|line| div().child(line)))
                    .child(
                        div()
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .child(t!(format!("settings.genshin.session.{ending}"))),
                    ),
            )
    }

    fn plans(&self, report: &AntiCrashReport, cx: &mut Context<Self>) -> SettingGroup {
        let busy = self.acting.is_busy();
        let settings = &report.settings;
        let chosen = plan(settings);
        let named = |name: String, tag: String| format!("{name}（{tag}）");
        let list = RadioList::new("plan", chosen)
            .locked(busy)
            .option(Plan::None, t!("settings.genshin.plan.disable"))
            .option(Plan::Twin, named(t!("settings.genshin.plan.twin"), t!("settings.genshin.plan.randomCopy")))
            .description(t!("settings.genshin.plan.twinDescription"))
            .option(
                Plan::Custom,
                named(t!("settings.genshin.plan.customComponent"), t!("settings.genshin.plan.fixedDirect")),
            )
            .description(t!("settings.genshin.plan.customDescription"))
            .on_change(cx.listener(|page, plan: &Plan, _, cx| {
                let change = AntiCrashChange {
                    twin: Some(*plan == Plan::Twin),
                    custom_dll: Some(*plan == Plan::Custom),
                    ..Default::default()
                };
                page.save(change, cx);
            }));
        let mut group = SettingGroup::new(t!("settings.genshin.plan.title"))
            .description(t!("settings.genshin.plan.description"))
            .child(div().py(px(8.)).child(list));
        if chosen.is_none() {
            let text = t!("settings.genshin.plan.conflictingSettings");
            group = group.child(div().py(px(8.)).child(Notice::new(Tone::Warning, text)));
        }
        if settings.custom_dll {
            let hint = match (&report.custom_dll_path, report.custom_dll_path_is_default) {
                (None, _) => t!("settings.genshin.custom.componentRequired"),
                (_, true) => t!(
                    "settings.genshin.custom.directHint",
                    status = t!("settings.genshin.custom.bundledComponentHint")
                ),
                (_, false) => t!(
                    "settings.genshin.custom.directHint",
                    status = t!("settings.genshin.custom.selectedComponentHint")
                ),
            };
            let title = t!("settings.genshin.custom.currentComponent");
            let mut row = PathRow::new("custom-dll", title, report.custom_dll_path.as_deref())
                .description(hint)
                .busy(self.acting.is("choose"))
                .on_choose(handler(cx, |page, _, cx| page.choose_dll(cx)));
            if report.custom_dll_path.is_some() && !report.custom_dll_path_is_default {
                row = row.action(
                    Button::new("default-dll", t!("common.actions.restoreDefault")).disabled(busy).on_click(
                        cx.listener(|page, _, _, cx| {
                            let change = AntiCrashChange { custom_dll_path: Some("".into()), ..Default::default() };
                            page.save(change, cx);
                        }),
                    ),
                );
            }
            group = group.child(row);
        }
        group
    }

    fn switch(
        &self,
        id: &'static str,
        checked: bool,
        change: impl Fn(bool) -> AntiCrashChange + 'static,
        cx: &mut Context<Self>,
    ) -> Switch {
        Switch::new(id, checked)
            .disabled(self.acting.is_busy())
            .on_change(cx.listener(move |page, on: &bool, _, cx| page.save(change(*on), cx)))
    }

    fn extras(&self, report: &AntiCrashReport, cx: &mut Context<Self>) -> SettingGroup {
        let busy = self.acting.is_busy();
        let settings = &report.settings;
        let original = self.switch(
            "original",
            settings.original_dll,
            |on| AntiCrashChange { original_dll: Some(on), ..Default::default() },
            cx,
        );
        let manual = self.switch(
            "manual",
            settings.manual_start,
            |on| AntiCrashChange { manual_start: Some(on), ..Default::default() },
            cx,
        );
        let network = self
            .switch(
                "network",
                settings.network_block,
                |on| AntiCrashChange { network_block: Some(on), ..Default::default() },
                cx,
            )
            // Without rights it can only be switched off.
            .disabled(busy || (!report.elevated && !settings.network_block));
        let fixed = settings.custom_dll;
        let mode = if fixed { InjectMode::Direct } else { settings.inject_mode };
        let modes = Select::new("inject", mode)
            .option(InjectMode::Default, mode_name(InjectMode::Default))
            .description(t!("settings.genshin.injection.unchanged"))
            .option(InjectMode::Hook, mode_name(InjectMode::Hook))
            .description(t!("settings.genshin.injection.globalHook"))
            .option(InjectMode::Direct, mode_name(InjectMode::Direct))
            .description(t!("settings.genshin.injection.direct"))
            .locked(busy || fixed)
            .on_change(cx.listener(|page, mode: &InjectMode, _, cx| {
                page.save(AntiCrashChange { inject_mode: Some(*mode), ..Default::default() }, cx);
            }));

        let mut summary =
            vec![if fixed { t!("settings.genshin.injection.fixedByPlan") } else { mode_name(settings.inject_mode) }];
        if settings.manual_start {
            summary.push(t!("settings.genshin.manual.waiting"));
        }
        if settings.network_block {
            summary.push(t!("settings.genshin.network.enabled"));
        }
        let mut network_row = SettingRow::new("network", t!("settings.genshin.network.title"))
            .badge(Badge::new(t!("settings.genshin.network.testLabel")).tone(Tone::Warning))
            .description(if report.elevated {
                t!("settings.genshin.network.description")
            } else {
                t!("settings.genshin.network.adminRequired")
            })
            .control(network);
        if settings.network_block {
            network_row = network_row.note(Tone::Warning, t!("settings.genshin.network.activeWarning"));
        }
        let hint = if fixed { "customFixedHint" } else { "description" };
        SettingGroup::new(t!("settings.genshin.extras.title"))
            .child(
                SettingRow::new("original", t!("settings.genshin.original.title"))
                    .description(t!("settings.genshin.original.description"))
                    .control(original),
            )
            .child(
                div().py(px(6.)).child(
                    Disclosure::new("trouble", t!("settings.genshin.manual.title")).detail(summary.join(" · ")).child(
                        SettingGroup::new("")
                            .child(
                                SettingRow::new("manual", t!("settings.genshin.manual.waiting"))
                                    .description(t!("settings.genshin.manual.description"))
                                    .control(manual),
                            )
                            .child(
                                SettingRow::new("inject", t!("settings.genshin.injection.title"))
                                    .description(t!(format!("settings.genshin.injection.{hint}")))
                                    .control(modes),
                            )
                            .child(network_row),
                    ),
                ),
            )
    }
}

impl SettingsPart for AntiErrorPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let head = head.description(t!("settings.genshin.session.restoreHint"));
        let saved = if self.acting.is("save") {
            t!("common.status.saving")
        } else if self.saved {
            t!("settings.genshin.savedForNextLaunch")
        } else {
            return head;
        };
        head.action(div().text_size(text::SMALL).text_color(cx.tokens().fg3).child(saved))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.saved = false;
        self.looking = None;
        if shown {
            self.look(cx);
        }
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for AntiErrorPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(report) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(4)));
        };
        let blocked = (!report.ready).then(|| {
            let text = t!("settings.genshin.blockedHint", blockers = report.blockers.join("；"));
            Notice::new(Tone::Warning, text).action(
                Button::new("check", t!("settings.game.compatibility")).small().on_click(|_, _, cx| {
                    session::open(Route::GameSettings(Some("genshin-compatibility".into())), cx);
                }),
            )
        });
        page.children(blocked)
            .children(report.session.as_ref().map(|session| self.session(session, cx)))
            .child(self.plans(&report, cx))
            .child(self.extras(&report, cx))
    }
}
