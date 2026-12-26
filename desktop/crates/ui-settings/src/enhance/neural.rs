//! DLSS 5: its switch, the switch in the running game, the model file and the key.

use qaqr_core::{
    api::graphics::{
        self, EnhanceView, LiveState, NeuralRun, OptiScalerChange, OptiScalerStatus,
        dlss5::{Dlss5Hotkey, Dlss5Values},
    },
    task,
};
use qaqr_ui::prelude::*;

use super::{EnhancePage, text, upscaling::last_upscaler};
use crate::status::{act, handler, say};
use qaqr_core::api::install;

/// How DLSS 5 stands in the running game.
fn live_words(live: &LiveState) -> (Tone, String) {
    if !live.reason.is_empty() {
        (Tone::Warning, t!("settings.enhance.live.failed", detail = live.reason))
    } else if !live.enabled {
        (Tone::Neutral, text("live.off"))
    } else if !live.running {
        (Tone::Info, text("live.starting"))
    } else if live.cost > 0. {
        (Tone::Success, t!("settings.enhance.live.cost", cost = format!("{:.1}", live.cost)))
    } else {
        (Tone::Success, text("live.on"))
    }
}

/// What the last start did with DLSS 5.
fn last_run(status: &OptiScalerStatus) -> Option<String> {
    let run = status.last_run.as_ref()?;
    if run.upscaler.is_none() {
        return last_upscaler(status);
    }
    Some(match run.neural {
        NeuralRun::On => text("lastRun.neural.on"),
        NeuralRun::Off => text("lastRun.neural.off"),
        NeuralRun::Failed => {
            t!("settings.enhance.lastRun.neural.failed", detail = run.detail.as_deref().unwrap_or("—"))
        }
    })
}

impl EnhancePage {
    fn set_live(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let game = self.game_id.clone();
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || graphics::enhance_set_live(&game, enabled)).await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(panel) => this.take_panel(panel, cx),
                    Err(error) => this.acting.fail(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_hotkey(&mut self, hotkey: Dlss5Hotkey, cx: &mut Context<Self>) {
        let said = text(if self.is_live() { "savedLive" } else { "saved" });
        self.change("hotkey", move |game| graphics::enhance_set_hotkey(game, hotkey), said, cx);
    }

    fn model_row(
        &self,
        view: &EnhanceView,
        status: &OptiScalerStatus,
        live: bool,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let offer = &view.download;
        let version = status.model.as_ref().and_then(|model| model.version.as_ref());
        let row = SettingRow::new("model-file", text("modelFileTitle"));
        if self.acting.is("download") {
            let percent = self.progress.map_or_else(|| "…".into(), |done| format!("{:.0} %", done * 100.));
            return row
                .description(t!("settings.enhance.modelDownloading", progress = percent))
                .control(Button::new("cancel-download", t!("common.actions.cancel")).on_click(|_, _, cx| {
                    cx.background_spawn(async { graphics::enhance_cancel_download() }).detach();
                }))
                .child(ProgressBar::new(self.progress).thin());
        }
        // The game holds the file while it runs.
        let locked = self.acting.is_busy() || live;
        let words = match &version {
            Some(version) => t!("settings.enhance.modelFileReady", version = version),
            None if status.model.is_some() => t!("desktop.packages.unknown"),
            None => t!("desktop.packages.modelHint"),
        };
        let page = offer.page.clone();
        let mut row = row.description(words)
            .control(Button::new("check-model", t!("desktop.packages.check"))
                .icon(Lucide::RefreshCw)
                .loading(self.acting.is("check-model"))
                .disabled(self.acting.is_busy())
                .on_click(cx.listener(|page, _, _, cx| {
                    let id = page.game_id.clone();
                    act(page, "check-model", task::attempt(move || install::check_shared_package(&id)),
                        |_, version, cx| say(t!("desktop.packages.checked", version = version), cx), cx);
                })));
        if status.model.is_none() || offer.update_available || version.is_none() {
            let label = match &offer.version {
                Some(version) if offer.update_available => t!("desktop.packages.update", version = version),
                _ => t!("desktop.packages.install"),
            };
            row = row
                .control(Button::new("download-model", label)
                    .icon(Lucide::Download)
                    .disabled(locked)
                    .on_click(cx.listener(|page, _, _, cx| page.download_model(cx))))
                .note(Tone::Neutral, text("modelSource"));
        } else if let Some(version) = &offer.version {
            row = row.note(Tone::Neutral, t!("desktop.packages.latest", version = version));
        }
        row = row.control(
            Button::new("choose-model", text(if status.model.is_some() { "replaceModel" } else { "chooseModel" }))
                .ghost().small()
                .loading(self.acting.is("import"))
                .disabled(locked)
                .on_click(cx.listener(|page, _, _, cx| page.import_model(cx))),
        ).control(
            IconButton::new("model-source", Lucide::ExternalLink, text("modelSourceLink"))
                .on_click(move |_, _, cx| cx.open_url(&page)),
        );
        row
    }

    fn hotkey_row(&self, hotkey: Dlss5Hotkey, locked: bool, cx: &mut Context<Self>) -> SettingRow {
        let read = |chord: &Chord| Dlss5Hotkey::from_press(chord.vk.into(), chord.ctrl, chord.alt, chord.shift);
        SettingRow::new("hotkey", text("hotkeyTitle")).description(text("hotkeyHint")).control(
            KeyCapture::new("dlss5-hotkey", hotkey.label())
                .placeholder(text("hotkeyUnset"))
                .disabled(locked)
                .accept(move |chord: &Chord| read(chord).map(|_| ()).ok_or_else(|| text("hotkeyRecord").into()))
                .on_change(cx.listener(move |page, chord: &Chord, _, cx| {
                    if let Some(hotkey) = read(chord) {
                        page.set_hotkey(hotkey, cx);
                    }
                }))
                .when(hotkey != Dlss5Hotkey::NONE, |capture| {
                    capture.on_clear(handler(cx, |page, _, cx| page.set_hotkey(Dlss5Hotkey::NONE, cx)))
                }),
        )
    }

    pub(super) fn neural(&self, view: &EnhanceView, cx: &mut Context<Self>) -> Option<SettingGroup> {
        let status = view.injection.as_ref()?;
        let busy = self.acting.is_busy();
        let on = status.settings.neural;
        let live = self.panel.as_ref().map_or(status.live.as_ref(), |panel| panel.live.as_ref());
        let reason = status
            .blocked
            .map(|blocked| blocked.message())
            .or_else(|| status.neural_blocked.map(|blocked| blocked.message()));
        let locked = busy || status.blocked.is_some();

        let mut group = SettingGroup::new("DLSS 5").description(text("neuralSummary"));
        // Whether the values reach a game now, always in the same place.
        let (tone, words) = match live {
            _ if self.values.is_sending() => (Tone::Info, t!("desktop.enhance.sending")),
            Some(live) => live_words(live),
            None => (Tone::Neutral, text("live.absent")),
        };
        if on || live.is_some() {
            group = group.action(StatusDot::new(tone).label(words));
        }
        let mut switch = SettingRow::new("neural", text("neuralTitle")).description(text("neuralHint"));
        if let Some(reason) = &reason {
            switch = switch.note(Tone::Warning, reason.clone());
        } else if live.is_none()
            && status.enabled
            && on
            && let Some(last) = last_run(status)
        {
            switch = switch.note(Tone::Neutral, last);
        }
        group = group.child(switch.control(
            Switch::new("neural", on).disabled(busy || (!on && reason.is_some())).on_change(cx.listener(
                |page, on: &bool, window, cx| {
                    page.set_options(OptiScalerChange { neural: Some(*on), ..Default::default() }, window, cx);
                },
            )),
        ));
        if let Some(live) = live {
            group = group.child(
                SettingRow::new("live", text("live.title")).description(text("live.hint")).control(
                    Switch::new("live", live.enabled)
                        .on_change(cx.listener(|page, on: &bool, _, cx| page.set_live(*on, cx))),
                ),
            );
        }
        group = group.child(self.model_row(view, status, live.is_some(), cx));
        if !on && live.is_none() {
            return Some(group);
        }
        let values = &status.settings.values;
        let changed = *values != Dlss5Values::default();
        let mut more = SettingRow::new("more", text("moreTitle")).description(text("moreHint"));
        if changed {
            more = more.control(
                Button::new("reset-values", text("resetParameters"))
                    .ghost()
                    .icon(Lucide::Undo2)
                    .disabled(locked)
                    .on_click(cx.listener(|page, _, _, cx| page.reset_values(cx))),
            );
        }
        let all = self.all;
        Some(
            group
                .child(self.hotkey_row(status.hotkey, locked, cx))
                .children(self.parameters(values, locked, cx))
                .child(
                    more.control(
                        Button::new("all-values", text(if all { "less" } else { "more" }))
                            .trailing(if all { Lucide::ChevronUp } else { Lucide::ChevronDown })
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.all = !page.all;
                                cx.notify();
                            })),
                    ),
                ),
        )
    }
}
