//! The program's version, and bringing it up to date.

mod install;

use qaqr_core::api::maintenance::{self, InstallAction, Release, SOFTWARE_UPDATE_CHANGED, UpdateState};
use qaqr_ui::prelude::*;

use crate::{
    registry::{SettingsPart, groups},
    status::handler,
    work::{Loaded, act, moment, read},
};

pub struct AboutPage {
    state: Loaded<UpdateState>,
    /// A choice or a check is being carried out.
    busy: bool,
    /// The user agreed to replace the local build of this preview.
    consent: Option<String>,
}

impl AboutPage {
    pub const FINDS: &[&str] = &[
        "settings.updates.title",
        "settings.updates.automatic",
        "settings.updates.frequency",
        "desktop.settings.notes",
    ];

    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut changes = SOFTWARE_UPDATE_CHANGED.stream();
            while let Some(state) = changes.latest().await {
                let shown = this.update(cx, |page, cx| {
                    page.state = Loaded::Ready(state);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self { state: Loaded::Reading, busy: false, consent: None }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        read(cx, || Ok(maintenance::software_update_state()), |page| &mut page.state);
    }

    fn ask(
        &mut self,
        work: impl FnOnce() -> qaqr_core::error::Result<UpdateState> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        act(cx, work, |page, state, cx| {
            page.busy = false;
            match state {
                Some(state) => page.state = Loaded::Ready(state),
                None => page.read(cx),
            }
        });
        cx.notify();
    }

    /// Steps of the installation may take minutes and be canceled meanwhile, so they do not make
    /// the page busy. Their progress arrives as events.
    fn install(&mut self, action: InstallAction, cx: &mut Context<Self>) {
        act(
            cx,
            move || maintenance::software_update_action(action),
            |page, state, _| {
                if let Some(state) = state {
                    page.state = Loaded::Ready(state);
                }
            },
        );
    }

    /// The program itself: icon, name, version, and where it stands.
    fn program(&self, state: &UpdateState, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let current = &state.current_version;
        let (tone, line) = match &state.release {
            _ if state.checking => (Tone::Neutral, t!("settings.updates.checkingGitHub")),
            Some(release) if state.update_available => {
                (Tone::Info, t!("settings.updates.available", version = release.version, currentVersion = current))
            }
            _ if state.no_release => (Tone::Neutral, t!("settings.updates.noReleases")),
            _ if state.last_checked_at > 0 => {
                (Tone::Success, t!("settings.updates.currentVersion", currentVersion = current))
            }
            _ => (Tone::Neutral, t!("settings.updates.uncheckedVersion", currentVersion = current)),
        };
        div()
            .flex()
            .items_center()
            .gap(px(18.))
            .child(div().size(px(64.)).flex_none().child(Picture::loaded("mark", || {
                Ok(qaqr_ui::Assets.load("icon.png")?.unwrap_or_default().into_owned())
            })))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(qaqr_core::APP_NAME),
                    )
                    .child(div().text_color(tone.color(&tokens)).child(line))
                    .when(state.last_checked_at > 0, |lines| {
                        lines.child(
                            div()
                                .text_size(text::SMALL)
                                .text_color(tokens.fg3)
                                .child(t!("settings.updates.lastChecked", value = moment(state.last_checked_at))),
                        )
                    }),
            )
            .when(state.release.is_some(), |row| {
                row.child(
                    Button::new("release-page", t!("settings.updates.openRelease"))
                        .ghost()
                        .trailing(Lucide::ExternalLink)
                        .on_click(cx.listener(|_, _, _, cx| {
                            act(cx, maintenance::software_update_open_release, |_, _, _| ());
                        })),
                )
            })
            .child(
                Button::new("check-now", t!("settings.updates.checkNow"))
                    .when(!state.update_available, Button::primary)
                    .icon(Lucide::RefreshCw)
                    .loading(state.checking || self.busy)
                    .on_click(cx.listener(|page, _, _, cx| page.ask(maintenance::software_update_check, cx))),
            )
    }

    fn notes(&self, release: &Release) -> impl IntoElement + use<> {
        SettingGroup::new(t!("desktop.settings.notes")).child(
            div()
                .py(px(12.))
                .child(gpui_kit::component::text::TextView::markdown("release-notes", release.notes.clone())),
        )
    }

    fn automatic(&self, state: &UpdateState, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (enabled, days) = (state.enabled, state.interval_days);
        SettingGroup::new(t!("settings.updates.title")).child(
            SettingRow::new("automatic", t!("settings.updates.automatic"))
                .description(t!("settings.updates.automaticDescription"))
                .when(enabled, |row| {
                    row.control(
                        NumberField::new("interval", f64::from(days))
                            .range(1., 365.)
                            .unit(t!("desktop.settings.daysBetween"))
                            .on_commit(cx.listener(move |page, days: &f64, _, cx| {
                                let days = *days as u32;
                                page.ask(move || maintenance::software_update_configure(true, days), cx);
                            })),
                    )
                })
                .control(Switch::new("automatic-check", enabled).on_change(cx.listener(
                    move |page, enabled: &bool, _, cx| {
                        let enabled = *enabled;
                        if let Some(state) = page.state.get_mut() {
                            state.enabled = enabled;
                        }
                        page.ask(move || maintenance::software_update_configure(enabled, days), cx);
                    },
                ))),
        )
    }
}

impl SettingsPart for AboutPage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(cx);
        }
    }
}

impl Render for AboutPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(state) = self.state.get().cloned() else {
            return self.state.placeholder(handler(cx, |page, _, cx| page.read(cx)));
        };
        let notes = state.release.as_ref().filter(|release| state.update_available && !release.notes.trim().is_empty());
        groups()
            .child(self.program(&state, cx))
            .children(state.error.clone().map(|reason| Notice::new(Tone::Danger, reason)))
            .children(self.installation(&state, cx))
            .children(notes.map(|release| self.notes(release)))
            .child(self.automatic(&state, cx))
            .into_any_element()
    }
}
