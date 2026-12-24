//! The gamepad on the keys page: the picture, the chord that switches the camera, and what a button can do.

use std::sync::Arc;

use qaqr_core::{
    api::endfield::{CameraField, CameraPad, KeyRow, KeySubject, PadField, efmr_camera_pad::BUTTONS},
    view::efmr_keys::{KeyList, VisibleKeys, pad_button_name},
};
use qaqr_ui::prelude::*;

use super::{
    KeysPage,
    controller::Input,
    gamepad::{Gamepad, action_name, action_of, input_name},
    text,
};

impl KeysPage {
    fn rebind(&mut self, changes: Vec<(PadField, String)>, cx: &mut Context<Self>) {
        let changes = changes.into_iter().map(|(field, value)| (CameraField::Pad(field), value.as_str().into()));
        let changes: Vec<(CameraField, qaqr_core::api::endfield::CameraValue)> = changes.collect();
        self.efmr.update(cx, |efmr, cx| efmr.set_camera(changes, cx));
    }

    /// What an input can do. An action that another input has changes places with this one's.
    fn pad_menu(pad: &CameraPad, input: Input, cx: &mut Context<Self>) -> Menu {
        let (name, stick) = match input {
            Input::Button(name) => (name, false),
            Input::Stick(name) => (name, true),
        };
        let current = action_of(pad, input);
        let fields =
            PadField::ALL.into_iter().filter(|field| *field != PadField::PadChord && field.is_stick() == stick);
        let mut menu = Menu::new().title(input_name(input));
        for field in fields {
            let value = pad.get(field);
            let place = match value {
                "off" => text("off"),
                _ if stick => input_name(Input::Stick(if value == "left" { "left" } else { "right" })),
                _ => pad_button_name(value),
            };
            let changes = pad.change(field, name);
            let chosen = current == Some(field);
            menu = menu.item(
                MenuItem::choice(action_name(field), chosen)
                    .trailing(if chosen { String::new() } else { place })
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if !chosen {
                            page.rebind(changes.clone(), cx);
                        }
                    })),
            );
        }
        if let Some(field) = current {
            menu = menu.separator().item(
                MenuItem::new(text("unbind"))
                    .icon(Lucide::CircleOff)
                    .on_click(cx.listener(move |page, _, _, cx| page.rebind(vec![(field, "off".into())], cx))),
            );
        }
        menu
    }

    /// One of the two buttons of the chord.
    fn chord_part(pad: &CameraPad, index: usize, locked: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chord = pad.get(PadField::PadChord).to_owned();
        let parts: Vec<String> = chord.split('+').map(str::to_owned).collect();
        let (own, other) =
            (parts.get(index).cloned().unwrap_or_default(), parts.get(1 - index).cloned().unwrap_or_default());
        BUTTONS
            .into_iter()
            .fold(Select::new(("chord", index), own).small().width(px(96.)).locked(locked), |select, button| {
                select.option(button.to_owned(), pad_button_name(button)).disabled(button == other)
            })
            .on_change(cx.listener(move |page, button: &String, _, cx| {
                let pair = if index == 0 { [button.clone(), other.clone()] } else { [other.clone(), button.clone()] };
                page.rebind(vec![(PadField::PadChord, pair.join("+"))], cx);
            }))
    }

    pub(super) fn gamepad(
        &self,
        list: &Arc<KeyList>,
        visible: &VisibleKeys,
        cx: &mut Context<Self>,
    ) -> Option<SettingGroup> {
        if visible.pad.is_empty() {
            return None;
        }
        let rows = &list.keys.rows;
        let find = |wanted: fn(&KeySubject) -> bool| rows.iter().find(|row| wanted(&row.subject));
        let switch = find(|subject| matches!(subject, KeySubject::PadSwitch));
        let on = switch.and_then(|row| row.edit.as_ref()).is_some_and(|edit| edit.value() == "on");
        let locked = list.keys.camera_read_only;
        let saved = list.pad();
        // A runtime with fixed bindings still shows which they are.
        let shown = saved.clone().unwrap_or_else(|| {
            let value = |field: PadField| {
                let row =
                    rows.iter().find(|row| matches!(row.subject, KeySubject::Pad { field: own, .. } if own == field));
                row.and_then(|row| row.key.clone()).unwrap_or_else(|| field.default_value().to_owned())
            };
            CameraPad::new(|field| Some(value(field))).unwrap_or_default()
        });
        let mut picture = Gamepad::new(shown.clone()).chord(on);
        if saved.is_some() && !locked {
            let (view, pad) = (cx.weak_entity(), shown.clone());
            picture = picture.on_pick(move |input, position, window, cx| {
                let (view, pad) = (view.clone(), pad.clone());
                let build = move |_: &mut Window, cx: &mut App| {
                    view.update(cx, |_, cx| Self::pad_menu(&pad, input, cx)).unwrap_or_default()
                };
                open_menu_at(position, build, window, cx);
            });
        }
        let mut group = SettingGroup::new(text("sources.cameraPad"));
        if saved.is_some() {
            group = group.description(text("pad.hint"));
        }
        if saved.as_ref().is_some_and(|pad| !pad.is_default()) && !locked {
            group =
                group.action(Button::new("reset-pad", text("pad.reset")).small().ghost().icon(Lucide::Undo2).on_click(
                    cx.listener(|page, _, _, cx| {
                        let all = PadField::ALL.into_iter().map(|field| (field, field.default_value().to_owned()));
                        page.rebind(all.collect(), cx);
                    }),
                ));
        }
        // What the running game does otherwise, once for all buttons that say so.
        let mut attention: Vec<String> = Vec::new();
        let words = |row: &KeyRow| list.describe(row).attention;
        for row in rows.iter().filter(|row| matches!(row.subject, KeySubject::Pad { .. } | KeySubject::PadSwitch)) {
            for line in words(row) {
                let line = format!("{}：{line}", list.title(row));
                if !attention.contains(&line) {
                    attention.push(line);
                }
            }
        }
        let chord = saved.as_ref().map(|pad| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(Self::chord_part(pad, 0, locked, cx))
                .child("+")
                .child(Self::chord_part(pad, 1, locked, cx))
        });
        let switch = switch.map(|row| {
            let mut element = SettingRow::new("pad-switch", list.title(row).into_owned())
                .description(t!("desktop.gamepad.switchHint"));
            if let Some(chord) = chord {
                element = element.control(chord);
            }
            element.control(Switch::new("pad-switch", on).disabled(locked).on_change(cx.listener(
                |page, on: &bool, _, cx| {
                    page.efmr.update(cx, |efmr, cx| efmr.set_camera([(CameraField::PadToggle, *on)], cx));
                },
            )))
        });
        let unbound: Vec<String> =
            PadField::ALL.into_iter().filter(|field| shown.get(*field) == "off").map(action_name).collect();
        Some(
            group
                .child(div().py(px(14.)).child(picture))
                .when(!unbound.is_empty(), |group| {
                    let names = unbound.join(&t!("common.listSeparator"));
                    group.child(Notice::new(Tone::Neutral, t!("desktop.gamepad.unboundActions", names = names)))
                })
                .children(switch)
                .children((!attention.is_empty()).then(|| Notice::new(Tone::Warning, attention.join("\n")))),
        )
    }
}
