//! The settings of this window, and those of the game one wants to change while playing.

use qaqr_core::{
    api::overlay::{self as api, OverlaySettings, OverlaySettingsUpdate},
    overlay::window::{MAX_SCALE, MIN_SCALE, SCALE_STEP},
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    chrome::{self, DOCK},
    say,
    state::{MIN_OPACITY, OverlayState},
};

pub struct SettingsPage {
    state: Entity<OverlayState>,
    hotkey: SharedString,
}

impl SettingsPage {
    pub fn new(state: Entity<OverlayState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| {
            if let Ok(keys) = task::attempt(|| Ok(api::get_overlay_hotkey())).await {
                let _ = this.update(cx, |this, cx| {
                    this.hotkey = spaced(if keys.hotkey.is_empty() { &keys.configured } else { &keys.hotkey });
                    cx.notify();
                });
            }
        })
        .detach();
        Self { state, hotkey: SharedString::default() }
    }

    fn set_hotkey(&mut self, chord: &Chord, window: &mut Window, cx: &mut Context<Self>) {
        let chord = chord.accelerator().to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(move || api::set_overlay_hotkey(&chord)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(hotkey) => {
                        this.hotkey = spaced(&hotkey);
                        say::done(format!("{}{}", t!("overlay.hotkeys.prefix"), this.hotkey), window, cx);
                    }
                    Err(error) => say::failed(&error, window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_scale(&mut self, scale: f64, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(move || api::resize_overlay(scale)).await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(scale) => this.state.update(cx, |state, cx| state.scaled(scale, cx)),
                Err(error) => say::failed(&error, window, cx),
            });
        })
        .detach();
    }

    /// A setting that is on or off. `said` are the sentences for on and off.
    fn switch(
        &self,
        id: &'static str,
        title: String,
        hint: String,
        on: bool,
        update: fn(bool) -> OverlaySettingsUpdate,
        said: [&'static str; 2],
        cx: &mut Context<Self>,
    ) -> SettingRow {
        SettingRow::new(id, title).description(hint).control(Switch::new((id, 0usize), on).on_change(cx.listener(
            move |this, on: &bool, window, cx| {
                let text = qaqr_core::i18n::translate(said[usize::from(!*on)], &[]);
                this.state.update(cx, |state, cx| state.update_settings(update(*on), text, window, cx));
            },
        )))
    }

    fn window_group(&self, settings: &OverlaySettings, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let scale = settings.overlay_scale;
        let state = self.state.clone();
        let saved = self.state.clone();
        let step = |id: &'static str, name: Lucide, label: String, to: f64, enabled: bool, cx: &mut Context<Self>| {
            IconButton::new(id, name, label)
                .filled()
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _, window, cx| this.set_scale(to, window, cx)))
        };
        let smaller = step("smaller", Lucide::Minus, t!("overlay.zoom.out"), scale - SCALE_STEP, scale > MIN_SCALE + 0.001, cx);
        let larger = step("larger", Lucide::Plus, t!("overlay.zoom.in"), scale + SCALE_STEP, scale < MAX_SCALE - 0.001, cx);
        SettingGroup::new(t!("desktop.overlay.groups.window"))
            .child(
                SettingRow::new("scale", t!("overlay.zoom.title")).control(smaller).control(
                    Button::new("scale-reset", format!("{:.0}%", scale * 100.))
                        .ghost()
                        .tooltip(t!("overlay.zoom.reset"))
                        .on_click(cx.listener(|this, _, window, cx| this.set_scale(1., window, cx))),
                )
                .control(larger),
            )
            .child(
                SettingRow::new("opacity", t!("overlay.appearance.opacity")).stacked().control(
                    Slider::new("opacity-value", self.state.read(cx).opacity_percent())
                        .range(MIN_OPACITY, 100.)
                        .step(1.)
                        .unit("%")
                        .disabled(!cx.tokens().effects)
                        .on_change(move |percent, _, cx| state.update(cx, |state, cx| state.set_opacity(*percent, cx)))
                        .on_commit(move |_, _, cx| saved.read(cx).save_opacity()),
                ),
            )
            .child(
                SettingRow::new("hotkey", t!("overlay.hotkeys.showOverlay"))
                    .description(t!("overlay.hotkeys.captureHint"))
                    .control(KeyCapture::new("hotkey-value", self.hotkey.clone()).on_change(cx.listener(
                        |this, chord: &Chord, window, cx| this.set_hotkey(chord, window, cx),
                    ))),
            )
    }

    fn game_groups(&self, settings: &OverlaySettings, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let locate = SettingGroup::new(t!("desktop.overlay.groups.detection"))
            .child(self.switch(
                "activity",
                t!("overlay.activity.title"),
                t!("overlay.activity.description"),
                settings.activity_enabled,
                |on| OverlaySettingsUpdate { activity_enabled: Some(on), ..Default::default() },
                ["overlay.settings.saved", "overlay.settings.saved"],
                cx,
            ))
            .child(self.switch(
                "locate",
                t!("overlay.focus.autoTitle"),
                t!("overlay.focus.autoHint"),
                settings.auto_locate_enabled,
                |on| OverlaySettingsUpdate { auto_locate_enabled: Some(on), ..Default::default() },
                ["overlay.focus.autoEnabled", "overlay.focus.autoDisabled"],
                cx,
            ));
        let game = SettingGroup::new(t!("desktop.overlay.groups.game"))
            .child(self.switch(
                "auto-reload",
                t!("overlay.reload.title"),
                t!("overlay.reload.description"),
                settings.auto_reload_enabled,
                |on| OverlaySettingsUpdate { auto_reload_enabled: Some(on), ..Default::default() },
                ["overlay.reload.enabled", "overlay.reload.disabled"],
                cx,
            ))
            .child(self.switch(
                "preset-reload",
                t!("overlay.presets.reloadTitle"),
                t!("overlay.presets.reloadDescription"),
                settings.preset_auto_reload_enabled,
                |on| OverlaySettingsUpdate { preset_auto_reload_enabled: Some(on), ..Default::default() },
                ["overlay.presets.reloadEnabled", "overlay.presets.reloadDisabled"],
                cx,
            ))
            .child(self.switch(
                "clickable",
                t!("overlay.hotkeys.clickTitle"),
                t!("overlay.hotkeys.clickDescription"),
                settings.clickable_hotkeys_enabled,
                |on| OverlaySettingsUpdate { clickable_hotkeys_enabled: Some(on), ..Default::default() },
                ["overlay.hotkeys.clickEnabled", "overlay.hotkeys.clickDisabled"],
                cx,
            ))
            .child(self.switch(
                "persist",
                t!("overlay.persist.toggleTitle"),
                t!("overlay.persist.restartHint"),
                settings.persist_bridge_enabled,
                |on| OverlaySettingsUpdate { persist_bridge_enabled: Some(on), ..Default::default() },
                ["overlay.persist.enabled", "overlay.persist.disabled"],
                cx,
            ));
        div().flex().flex_col().gap(px(16.)).child(locate).child(game)
    }
}

/// `Alt+F` as `Alt + F`.
fn spaced(hotkey: &str) -> SharedString {
    let mut names: Vec<_> = hotkey.split('+').map(str::trim).filter(|name| !name.is_empty()).collect();
    if hotkey.ends_with('+') {
        names.push("+");
    }
    names.join(" + ").into()
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.state.read(cx).settings().cloned();
        let body = match settings {
            Some(settings) => div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(self.window_group(&settings, cx))
                .child(self.game_groups(&settings, cx))
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children((0..7).map(|_| Skeleton::new().height(px(56.)).corner(radius::CARD)))
                .into_any_element(),
        };
        let mark = icon(Lucide::Settings2, px(22.), cx.tokens().accent_text);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(chrome::header(mark, t!("overlay.settings.title").into(), "".into(), &self.state, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(ScrollArea::new("settings").child(div().px(px(14.)).pt(px(4.)).pb(DOCK + px(14.)).child(body))),
            )
    }
}
