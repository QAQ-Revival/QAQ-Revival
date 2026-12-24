//! The keys a Mod binds, and the names the user gives them.

use std::collections::BTreeMap;

use qaqr_core::{
    api::{
        mods::{Hotkey, HotkeyGroup},
        overlay,
    },
    task,
};
use qaqr_ui::{
    label::{Key, tooltip},
    prelude::*,
};

use super::{ModDetails, section_head};
use crate::mods::say;

/// A key whose name is being typed.
pub(super) struct KeyName {
    /// What the name is stored under.
    id: String,
    text: Entity<InputState>,
}

/// What a key is called in its script, and what it is shown as: the name the user gave it, if any.
pub(super) fn shown_name(
    group: &HotkeyGroup,
    hotkey: &Hotkey,
    own: &BTreeMap<String, String>,
) -> (Option<String>, String) {
    let own = own.get(&name_key(group, hotkey)).or_else(|| own.get(&hotkey.section)).cloned();
    let base = if hotkey.is_menu { t!("mods.hotkeys.menuHeading") } else { hotkey.description.clone() };
    (own.clone(), own.unwrap_or(base))
}

/// Names of keys belong to a section of a script; scripts in folders have the folder in front.
fn name_key(group: &HotkeyGroup, hotkey: &Hotkey) -> String {
    if group.relative_path.is_empty() {
        hotkey.section.clone()
    } else {
        format!("{}/{}", group.relative_path, hotkey.section)
    }
}

impl ModDetails {
    fn edit_key(&mut self, id: String, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = SharedString::from(name.to_owned());
        let text = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(name, window, cx);
            state
        });
        window.focus(&text.focus_handle(cx), cx);
        self.key_name = Some(KeyName { id, text });
        cx.notify();
    }

    fn save_key(&mut self, cx: &mut Context<Self>) {
        let (Some(edit), Some(name)) = (self.key_name.take(), self.name.clone()) else { return };
        let title = edit.text.read(cx).value().to_string();
        let is_reset = title.trim().is_empty();
        let saved = self.mods.update(cx, |mods, cx| mods.set_key_name(&name, edit.id, title, cx));
        cx.spawn(async move |_, cx| {
            let result = saved.await;
            cx.update(|cx| match result {
                Ok(()) if is_reset => say::success(t!("mods.hotkeys.defaultNameRestored"), cx),
                Ok(()) => say::success(t!("mods.hotkeys.nameSaved"), cx),
                Err(error) => say::error(t!("mods.hotkeys.saveNameFailed", error = error), cx),
            });
        })
        .detach();
        cx.notify();
    }

    /// Presses a key in the running game, as the in-game window does.
    fn press(&mut self, hotkey: &Hotkey, cx: &mut Context<Self>) {
        let Some(payload) = hotkey.apply_payload.clone() else { return };
        cx.spawn(async move |_, cx| {
            if let Err(error) = task::attempt(move || overlay::apply_hotkey(&payload)).await {
                cx.update(|cx| say::error(error.to_string(), cx));
            }
        })
        .detach();
    }

    pub(super) fn keys(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let groups = self.read.as_ref()?.hotkey_groups.clone();
        let groups: Vec<HotkeyGroup> = groups.into_iter().filter(|group| !group.hotkeys.is_empty()).collect();
        let tokens = cx.tokens().clone();
        let refresh = IconButton::new("rescan", Lucide::RefreshCw, t!("mods.hotkeys.rescan"))
            .small()
            .loading(self.rescanning)
            .on_click(cx.listener(|this, _, _, cx| this.load(true, cx)));
        let is_empty = groups.is_empty();
        let mut rows = 0..;
        let named = groups.len() > 1;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    section_head(t!("mods.hotkeys.title"), &tokens)
                        .when(!is_empty, |head| head.child(self.translate_button(cx)))
                        .child(refresh),
                )
                .when(is_empty, |keys| {
                    keys.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("mods.hotkeys.empty")))
                })
                .children(groups.iter().enumerate().map(|(index, group)| {
                    div()
                        .flex()
                        .flex_col()
                        .when(named, |block| {
                            block.child(
                                div()
                                    .id(("group", index))
                                    .pt(px(6.))
                                    .pb(px(2.))
                                    .truncate()
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .tooltip(tooltip(if group.relative_path.is_empty() {
                                        group.name.clone()
                                    } else {
                                        group.relative_path.clone()
                                    }))
                                    .child(group.name.clone()),
                            )
                        })
                        .children(group.hotkeys.iter().enumerate().map(|(row, hotkey)| {
                            let translated = self.translation.as_ref().zip(rows.next());
                            let translated = translated.and_then(|(translation, row)| translation.of(row)).cloned();
                            self.key_row(format!("key-{index}-{row}").into(), group, hotkey, translated, cx)
                        }).collect::<Vec<_>>())
                }).collect::<Vec<_>>()),
        )
    }

    fn key_row(
        &self,
        id: SharedString,
        group: &HotkeyGroup,
        hotkey: &Hotkey,
        translated: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let overlay = mods.is_overlay();
        let key = name_key(group, hotkey);
        let names = mods.selected().map(|item| item.hotkey_aliases.clone()).unwrap_or_default();
        let (own, _) = shown_name(group, hotkey, &names);
        let base = shown_name(group, hotkey, &BTreeMap::new()).1;
        let row = div()
            .id(id.clone())
            .group(id.clone())
            .min_h(if overlay { px(38.) } else { px(34.) })
            .mx(px(-8.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(radius::CONTROL);

        if let Some(edit) = self.key_name.as_ref().filter(|edit| edit.id == key) {
            let button = |id: &'static str, icon: Lucide, label: &str| IconButton::new(id, icon, t!(label)).small();
            return row
                .child(
                    div().flex_1().min_w_0().on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        match event.keystroke.key.as_str() {
                            "enter" => this.save_key(cx),
                            "escape" => {
                                this.key_name = None;
                                cx.notify();
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(TextField::of(&edit.text).small().placeholder(base).max_length(40)),
                )
                .child(
                    button("save", Lucide::Check, "mods.hotkeys.saveLabelHint")
                        .on_click(cx.listener(|this, _, _, cx| this.save_key(cx))),
                )
                .child(button("cancel", Lucide::X, "common.actions.cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.key_name = None;
                    cx.notify();
                })))
                .into_any_element();
        }

        let mut hint = match (&own, &translated) {
            (None, None) => hotkey.section.clone(),
            _ => t!("mods.hotkeys.originalNameHint", base = base, section = hotkey.section),
        };
        // From outside the game only keys of the keyboard can be pressed.
        let pressable = self.keys_can_be_pressed && hotkey.can_apply && hotkey.apply_payload.is_some();
        if self.keys_can_be_pressed && !pressable {
            hint = format!("{hint}\n{}", t!("overlay.hotkeys.manualHint"));
        }
        let label = own.clone().or(translated).unwrap_or(base);
        let alternatives: Vec<Vec<String>> = if hotkey.alternatives.is_empty() {
            vec![hotkey.keys.clone()]
        } else {
            hotkey.alternatives.iter().map(|alternative| alternative.display_keys.clone()).collect()
        };
        let mut keys = Vec::new();
        for (index, alternative) in alternatives.into_iter().enumerate() {
            if index > 0 {
                let or = div().text_size(text::TINY).text_color(tokens.fg3).child(t!("common.words.or"));
                keys.push(or.into_any_element());
            }
            keys.extend(alternative.into_iter().map(|key| Key::new(key).into_any_element()));
        }
        let edit = {
            let (key, name) = (key.clone(), own.clone().unwrap_or_default());
            IconButton::new("name", Lucide::Pencil, t!("mods.hotkeys.customLabelHint"))
                .small()
                .on_click(cx.listener(move |this, _, window, cx| this.edit_key(key.clone(), &name, window, cx)))
        };
        let pressed = hotkey.clone();
        row.hover(|style| style.bg(tokens.hover))
            .when(pressable, |row| {
                row.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.press(&pressed, cx)))
            })
            .child(
                div()
                    .id("label")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if own.is_some() || hotkey.is_menu { tokens.fg } else { tokens.fg2 })
                    .when(hotkey.is_menu, |label| label.font_weight(FontWeight::SEMIBOLD))
                    .tooltip(tooltip(hint))
                    .child(label),
            )
            .child(div().invisible().group_hover(id, |style| style.visible()).child(edit))
            .child(div().flex().flex_none().max_w(relative(0.6)).flex_wrap().justify_end().items_center().gap(px(4.)).children(keys))
            .into_any_element()
    }
}
