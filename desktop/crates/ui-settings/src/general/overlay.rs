//! The in-game window: the key that opens it and what it does in the game.

use qaqr_core::api::overlay::{self, HotkeyState, OverlaySettings, OverlaySettingsUpdate};
use qaqr_ui::prelude::*;

use crate::{
    registry::{SettingsPart, groups},
    status::handler,
    work::{Loaded, act, read},
};

type Choice = (&'static str, &'static str, fn(&OverlaySettings) -> bool, fn(bool) -> OverlaySettingsUpdate);

const CHOICES: [Choice; 3] = [
    (
        "settings.overlay.reloadAfterToggle",
        "settings.overlay.reloadAfterToggleHint",
        |settings| settings.auto_reload_enabled,
        |on| OverlaySettingsUpdate { auto_reload_enabled: Some(on), ..Default::default() },
    ),
    (
        "settings.overlay.reloadAfterPreset",
        "settings.overlay.reloadAfterPresetHint",
        |settings| settings.preset_auto_reload_enabled,
        |on| OverlaySettingsUpdate { preset_auto_reload_enabled: Some(on), ..Default::default() },
    ),
    (
        "settings.overlay.clickModHotkeys",
        "settings.overlay.clickModHotkeysHint",
        |settings| settings.clickable_hotkeys_enabled,
        |on| OverlaySettingsUpdate { clickable_hotkeys_enabled: Some(on), ..Default::default() },
    ),
];

#[derive(Default)]
pub struct OverlayPage {
    hotkey: Loaded<HotkeyState>,
    settings: Loaded<OverlaySettings>,
}

impl OverlayPage {
    pub const FINDS: &[&str] = &[
        "settings.overlay.toggle",
        "settings.overlay.reloadAfterToggle",
        "settings.overlay.reloadAfterPreset",
        "settings.overlay.clickModHotkeys",
        "settings.overlay.preview",
    ];

    fn read(&mut self, cx: &mut Context<Self>) {
        read(cx, || Ok(overlay::get_overlay_hotkey()), |page| &mut page.hotkey);
        read(cx, || Ok(overlay::get_settings()), |page| &mut page.settings);
    }

    fn set_hotkey(&mut self, hotkey: &Chord, _: &mut Window, cx: &mut Context<Self>) {
        let hotkey = hotkey.accelerator().to_string();
        act(
            cx,
            move || overlay::set_overlay_hotkey(&hotkey),
            |page, saved, cx| {
                if saved.is_some() {
                    Toast::new(t!("settings.overlay.hotkeySaved")).success().show(cx);
                }
                page.read(cx);
            },
        );
    }

    fn set(&mut self, update: OverlaySettingsUpdate, cx: &mut Context<Self>) {
        act(
            cx,
            move || overlay::update_settings(update),
            |page, saved, cx| match saved {
                Some(settings) => page.settings = Loaded::Ready(settings),
                None => page.read(cx),
            },
        );
    }
}

impl SettingsPart for OverlayPage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(cx);
        }
    }
}

impl Render for OverlayPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hotkey = self.hotkey.get().map(|state| {
            let row = SettingRow::new("overlay-hotkey", t!("settings.overlay.toggle"))
                .description(t!("settings.overlay.toggleHint"))
                .control(
                    KeyCapture::new("overlay-key", state.configured.clone()).on_change(cx.listener(Self::set_hotkey)),
                );
            match state.hotkey.is_empty() {
                // Another program holds the key.
                true => row.note(Tone::Warning, t!("desktop.hotkeys.taken", hotkey = state.configured)),
                false => row,
            }
        });
        let settings = self.settings.get();
        groups()
            .child(
                SettingGroup::new(t!("desktop.settings.overlayWindow")).children(hotkey).child(
                    SettingRow::new("overlay-preview", t!("settings.overlay.preview"))
                        .description(t!("settings.overlay.previewHint"))
                        .control(Button::new("overlay-toggle", t!("settings.overlay.showOrHide")).on_click(
                            cx.listener(|_, _, _, cx| {
                                act(cx, || Ok(overlay::toggle_overlay_from_ui()), |_, _, _| ());
                            }),
                        )),
                ),
            )
            .child(match settings {
                None => self.settings.placeholder(handler(cx, |page, _, cx| page.read(cx))),
                Some(settings) => SettingGroup::new(t!("desktop.settings.overlayActions"))
                    .children(CHOICES.iter().map(|(title, hint, read, write)| {
                        let write = *write;
                        SettingRow::new(*title, t!(title)).description(t!(hint)).control(
                            Switch::new(SharedString::from(*title), read(settings))
                                .on_change(cx.listener(move |page, on: &bool, _, cx| page.set(write(*on), cx))),
                        )
                    }))
                    .into_any_element(),
            })
    }
}
