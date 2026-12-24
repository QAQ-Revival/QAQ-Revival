//! Changing a key by pressing the new one.

use std::sync::Arc;

use qaqr_core::{
    api::endfield::{
        CameraField, KeyEdit, KeyRow, Modifiers, OptionField, Shortcut,
        efmr_shortcuts::{is_taken, key_by_code, recorded},
    },
    view::efmr_keys::{KeyList, camera_key, value_name},
};
use qaqr_ui::prelude::*;

use super::{KeysPage, text};
use crate::status::handler;

fn shortcut_of(shortcut: Shortcut, chord: &Chord) -> Option<String> {
    let held = Modifiers { ctrl: chord.ctrl, alt: chord.alt, shift: chord.shift, meta: chord.win };
    recorded(shortcut, key_by_code(&chord.code)?, held)
}

/// The field that takes a new key, empty while there is none.
fn recorder(id: &'static str, value: &str) -> KeyCapture {
    let shown = if value == "off" { String::new() } else { value_name(value) };
    KeyCapture::new(id, shown).placeholder(text("off"))
}

impl KeysPage {
    /// Nothing for a key that cannot be changed here.
    pub(super) fn editor(&self, list: &Arc<KeyList>, row: &KeyRow, cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = row.edit.clone()?;
        Some(match edit {
            KeyEdit::Option { shortcut, extended, value } => {
                let locked = list.keys.options_read_only;
                if extended {
                    self.shortcut(list, shortcut, value, locked, cx).into_any_element()
                } else {
                    self.quick_choices(list, shortcut, value, locked, cx)
                }
            }
            KeyEdit::Camera { action, choices, default_key, value } => {
                let (field, locked) = (CameraField::Action(action), list.keys.camera_read_only);
                match choices {
                    Some(choices) => {
                        let known = choices.contains(&value.as_str());
                        let own = (!known).then(|| value.clone());
                        choices
                            .iter()
                            .map(|choice| (*choice).to_owned())
                            .chain(own)
                            .fold(Segmented::new(field.name(), value), |keys, key| {
                                let name = value_name(&key);
                                keys.option(key, name).disabled(locked)
                            })
                            .small()
                            .on_change(cx.listener(move |page, key: &String, _, cx| page.bind(field, key.clone(), cx)))
                            .into_any_element()
                    }
                    None => self.camera_key(field, default_key, value, locked, cx).into_any_element(),
                }
            }
            KeyEdit::PadSwitch { .. } | KeyEdit::Pad { .. } => return None,
        })
    }

    fn bind(&mut self, field: CameraField, key: String, cx: &mut Context<Self>) {
        self.efmr.update(cx, |efmr, cx| efmr.set_camera([(field, key.as_str())], cx));
    }

    fn camera_key(
        &self,
        field: CameraField,
        default_key: &'static str,
        value: String,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let changed = value != default_key;
        let capture = recorder(field.name(), &value)
            .disabled(locked)
            .accept(|chord: &Chord| camera_key(&chord.code).map(|_| ()).ok_or_else(|| text("recordHint").into()))
            .on_change(cx.listener(move |page, chord: &Chord, _, cx| {
                if let Some(key) = camera_key(&chord.code) {
                    page.bind(field, key.to_owned(), cx);
                }
            }))
            .when(value != "off", |capture| {
                capture.on_clear(handler(cx, move |page, _, cx| page.bind(field, "off".into(), cx)))
            });
        capture.when(changed, |capture| {
            capture.on_restore(handler(cx, move |page, _, cx| page.bind(field, default_key.into(), cx)))
        })
    }

    fn set_shortcut(&mut self, shortcut: Shortcut, value: String, cx: &mut Context<Self>) {
        self.efmr.update(cx, |efmr, cx| efmr.set_option(OptionField::Shortcut(shortcut), value, cx));
    }

    fn shortcut(
        &self,
        list: &Arc<KeyList>,
        shortcut: Shortcut,
        value: String,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let standard = shortcut.default_key();
        let changed = value != standard;
        let free = !is_taken(list.shortcuts(), shortcut, standard);
        let known = list.clone();
        let mut capture = recorder(shortcut.name(), &value)
            .disabled(locked)
            .accept(move |chord: &Chord| match shortcut_of(shortcut, chord) {
                None => Err(text("invalidShortcut").into()),
                Some(key) if is_taken(known.shortcuts(), shortcut, &key) => Err(text("taken").into()),
                Some(_) => Ok(()),
            })
            .on_change(cx.listener(move |page, chord: &Chord, _, cx| {
                if let Some(key) = shortcut_of(shortcut, chord) {
                    page.set_shortcut(shortcut, key, cx);
                }
            }));
        // Without a reload key nothing could be reloaded any more.
        if shortcut != Shortcut::ReloadKey && value != "off" {
            capture = capture.on_clear(handler(cx, move |page, _, cx| {
                page.set_shortcut(shortcut, "off".into(), cx);
            }));
        }
        if changed && free {
            capture = capture.on_restore(handler(cx, move |page, _, cx| {
                page.set_shortcut(shortcut, standard.into(), cx);
            }));
        }
        capture
    }

    /// The few keys an older runtime takes.
    fn quick_choices(
        &self,
        list: &Arc<KeyList>,
        shortcut: Shortcut,
        value: String,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = shortcut.legacy_choices().unwrap_or_default();
        let own = (!choices.contains(&value.as_str())).then(|| value.clone());
        choices
            .iter()
            .map(|choice| (*choice).to_owned())
            .chain(own)
            .fold(Segmented::new(shortcut.name(), value), |keys, key| {
                let taken = is_taken(list.shortcuts(), shortcut, &key);
                let name = value_name(&key);
                keys.option(key, name).disabled(locked || taken)
            })
            .small()
            .on_change(cx.listener(move |page, key: &String, _, cx| page.set_shortcut(shortcut, key.clone(), cx)))
            .into_any_element()
    }
}
