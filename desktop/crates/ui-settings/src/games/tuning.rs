//! At which distance Wuthering Waves simplifies characters, and how it streams textures.

use qaqr_core::{
    api::wuwa::{self, Preset, Tuning},
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use super::placeholder_rows;
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
};

pub struct TuningPage {
    status: Entity<Status<Tuning>>,
    /// The preset picked but not applied.
    picked: Option<Preset>,
    acting: Acting,
}

impl Acts for TuningPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

/// A number without needless zeros.
fn number(value: Option<f64>) -> Option<String> {
    value.map(|value| if value.is_nan() { "?".into() } else { value.to_string() })
}

impl TuningPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            status: Status::new(&[], wuwa::wuwa_get_tuning, window, cx),
            picked: None,
            acting: Acting::default(),
        }
    }

    /// `work` gets the revision of the files the page shows.
    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce(&str) -> Result<Option<Tuning>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(revision) = self.status.read(cx).value().map(|tuning| tuning.revision.clone()) else { return };
        let done = |page: &mut Self, tuning: Option<Tuning>, cx: &mut Context<Self>| {
            let Some(tuning) = tuning else { return };
            page.picked = None;
            if let Some(message) = &tuning.message {
                say(message.clone(), cx);
            }
            page.status.update(cx, |status, cx| status.publish(tuning, cx));
        };
        act(self, id, task::attempt(move || work(&revision)), done, cx);
    }
}

impl SettingsPart for TuningPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("settings.wuwaTuning.restartHint")).action(
            IconButton::new("reload", Lucide::RefreshCw, t!("settings.wuwaTuning.reload"))
                .loading(self.status.read(cx).is_reading())
                .on_click(cx.listener(|page, _, _, cx| page.status.update(cx, |status, cx| status.refresh(cx)))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.picked = None;
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for TuningPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(tuning) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(5)));
        };
        let busy = self.acting.is_busy();
        let picked = self.picked.unwrap_or(tuning.preset);
        // Values nobody offers as a preset have no entry to mark.
        let offered = tuning.presets.iter().any(|preset| preset.id == picked);
        let current = match tuning.presets.iter().find(|preset| preset.id == tuning.preset) {
            Some(preset) => preset.name.clone(),
            None if tuning.preset == Preset::DeviceProfile => t!("settings.wuwaTuning.importedProfiles"),
            None => t!("settings.wuwaTuning.customConfiguration"),
        };
        let parameters = t!(
            "settings.wuwaTuning.currentParameters",
            current = current,
            fov = number(tuning.values.fov).unwrap_or_else(|| "165".into()),
            hidden = number(tuning.values.hidden).unwrap_or_else(|| t!("settings.wuwaTuning.unconfigured"))
        );
        let mut presets = RadioList::new("preset", offered.then_some(picked)).locked(busy);
        for preset in &tuning.presets {
            presets = presets.option(preset.id, preset.name.clone()).description(preset.description.clone());
        }
        let presets = presets.on_change(cx.listener(|page, preset: &Preset, _, cx| {
            page.picked = Some(*preset);
            cx.notify();
        }));
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("apply", t!("settings.wuwaTuning.backupAndApply"))
                    .primary()
                    .loading(self.acting.is("apply"))
                    .disabled(busy || !offered)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let work = move |revision: &str| wuwa::wuwa_apply_tuning(picked, revision).map(Some);
                        page.change("apply", work, cx);
                    })),
            )
            .child(
                Button::new("restore", t!("settings.wuwaTuning.restorePrevious"))
                    .icon(Lucide::Undo2)
                    .loading(self.acting.is("restore"))
                    .disabled(busy || !tuning.can_restore)
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.change("restore", |revision| wuwa::wuwa_restore_tuning(revision).map(Some), cx);
                    })),
            );
        page.child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(parameters))
                .child(presets)
                .child(actions),
        )
        .child(
            SettingGroup::new("").child(
                SettingRow::new("profiles", t!("settings.wuwaTuning.profilesPlan"))
                    .description(t!("settings.wuwaTuning.profilesDescription"))
                    .control(
                        Button::new("import", t!("settings.wuwaTuning.selectAndApply"))
                            .loading(self.acting.is("import"))
                            .disabled(busy)
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.change("import", wuwa::wuwa_import_device_profile, cx);
                            })),
                    ),
            ),
        )
    }
}
