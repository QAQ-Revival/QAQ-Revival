//! The names of a Mod's keys in Chinese. Asked for with a button, remembered with the Mod.

use qaqr_core::{
    api::{mods::HotkeyGroup, overlay::translate_hotkey_names},
    prefs, task,
};
use qaqr_ui::prelude::*;
use serde::{Deserialize, Serialize};

use super::{ModDetails, keys::shown_name};
use crate::mods::say;

/// As it is remembered. Used again only while the names are the same.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Translation {
    enabled: bool,
    originals: Vec<String>,
    translations: Vec<String>,
}

impl Translation {
    /// The translation of the key in this row, counted over all groups.
    pub fn of(&self, row: usize) -> Option<&String> {
        self.translations.get(row).filter(|_| self.enabled)
    }
}

impl ModDetails {
    fn translation_key(&self, cx: &App) -> Option<String> {
        let mods = self.mods.read(cx);
        let place = serde_json::json!([&**mods.game_id(), &**mods.character(), &**self.name.as_ref()?]);
        Some(format!("hotkey-translation:v1:{place}"))
    }

    /// The names as they are shown, in the order of the rows.
    fn key_names(&self, cx: &App) -> Vec<String> {
        let own = self.mods.read(cx).selected().map(|item| item.hotkey_aliases.clone()).unwrap_or_default();
        let groups = self.read.iter().flat_map(|read| &read.hotkey_groups);
        let rows = groups.flat_map(|group: &HotkeyGroup| group.hotkeys.iter().map(move |hotkey| (group, hotkey)));
        rows.map(|(group, hotkey)| shown_name(group, hotkey, &own).1).collect()
    }

    /// Takes up what was remembered for these names.
    pub(super) fn remember_translation(&mut self, cx: &App) {
        let names = self.key_names(cx);
        let saved: Option<Translation> = self.translation_key(cx).and_then(|key| prefs::json(&key));
        self.translation =
            saved.filter(|saved| saved.originals == names && saved.translations.len() == names.len());
    }

    fn save_translation(&self, cx: &App) {
        if let (Some(key), Some(translation)) = (self.translation_key(cx), &self.translation) {
            prefs::set_json(&key, translation);
        }
    }

    fn translate(&mut self, cx: &mut Context<Self>) {
        if let Some(translation) = &mut self.translation {
            translation.enabled = !translation.enabled;
            self.save_translation(cx);
            return cx.notify();
        }
        let names = self.key_names(cx);
        let (asked, name) = (names.clone(), self.name.clone());
        self.translating = true;
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || translate_hotkey_names(&asked)).await;
            let _ = this.update(cx, |this, cx| {
                this.translating = false;
                match result {
                    // Another Mod may be shown by now, or its keys were read again.
                    Ok(translations) if this.name == name && this.key_names(cx) == names => {
                        if translations.len() == names.len() {
                            this.translation = Some(Translation { enabled: true, originals: names, translations });
                            this.save_translation(cx);
                        } else {
                            say::error(t!("overlay.translation.incomplete"), cx);
                        }
                    }
                    Ok(_) => {}
                    Err(error) => say::error(format!("{}：{error}", t!("overlay.translation.failed")), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn translate_button(&self, cx: &mut Context<Self>) -> IconButton {
        let on = self.translation.as_ref().is_some_and(|translation| translation.enabled);
        let hint = match (self.translating, on) {
            (true, _) => "overlay.translation.pending",
            (_, true) => "overlay.translation.showOriginal",
            (_, false) => "overlay.translation.description",
        };
        IconButton::new("translate", Lucide::Languages, t!(hint))
            .small()
            .active(on)
            .loading(self.translating)
            .on_click(cx.listener(|this, _, _, cx| this.translate(cx)))
    }
}
