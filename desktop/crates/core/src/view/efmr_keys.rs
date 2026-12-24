//! The page of EFMR's keys without drawing it: how keys are called, what a row says, which rows a search and a
//! filter leave, and what a conflict means.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use crate::{
    games::endfield::{
        efmr_camera_pad::{CameraPad, PadField},
        efmr_keys::{
            EfmrHotkeys, FixedBy, FrameworkAction, Inactive, KeyConflict, KeyEdit, KeyGroup, KeyRow, KeySource,
            KeySubject, ModKeyKind,
        },
        efmr_shortcuts::{Shortcut, key_by_code},
        native_camera::CameraAction,
    },
    support::js,
    t,
};

fn text(key: &str) -> String {
    t!(format!("settings.efmrKeys.{key}"))
}

/// Names of the runtime (`native/efmr/src/script/virtual_key.cpp`) that a player knows by another one.
#[rustfmt::skip]
const NAMES: [(&str, &str); 74] = [
    ("prior", "Page Up"), ("next", "Page Down"), ("subtract", "Num -"), ("add", "Num +"), ("multiply", "Num *"),
    ("divide", "Num /"), ("decimal", "Num ."), ("numpad_enter", "Num Enter"), ("control", "Ctrl"), ("ctrl", "Ctrl"),
    ("shift", "Shift"), ("alt", "Alt"), ("menu", "Alt"), ("escape", "Esc"), ("return", "Enter"), ("back", "Backspace"),
    ("space", "Space"), ("tab", "Tab"), ("home", "Home"), ("end", "End"), ("insert", "Insert"), ("delete", "Delete"),
    ("up", "↑"), ("down", "↓"), ("left", "←"), ("right", "→"), ("oem_2", "/"), ("oem_5", "\\"),
    ("ps_square", "□"), ("ps_cross", "✕"), ("ps_circle", "○"), ("ps_triangle", "△"), ("ps_l1", "L1"), ("ps_r1", "R1"),
    ("ps_l2", "L2"), ("ps_r2", "R2"), ("ps_share", "Create"), ("ps_create", "Create"), ("ps_options", "Options"),
    ("ps_l3", "L3"), ("ps_r3", "R3"), ("ps_ps", "PS"), ("ps_touchpad", "Touchpad"), ("ps_mute", "Mute"),
    ("xb_a", "A"), ("xb_b", "B"), ("xb_x", "X"), ("xb_y", "Y"), ("xb_left_shoulder", "LB"), ("xb_right_shoulder", "RB"),
    ("xb_left_trigger", "LT"), ("xb_right_trigger", "RT"), ("xb_left_thumb", "LS"), ("xb_right_thumb", "RS"),
    ("xb_start", "Menu"), ("xb_back", "View"), ("xb_guide", "Xbox"),
    ("ns_a", "A"), ("ns_b", "B"), ("ns_x", "X"), ("ns_y", "Y"), ("ns_l", "L"), ("ns_r", "R"), ("ns_zl", "ZL"),
    ("ns_zr", "ZR"), ("ns_minus", "−"), ("ns_plus", "+"), ("ns_left_stick", "L Stick"), ("ns_right_stick", "R Stick"),
    ("ns_home", "Home"), ("ns_capture", "Capture"), ("l3", "LS"), ("r3", "RS"), ("lt", "LT"),
];
const MOUSE: [&str; 9] =
    ["lbutton", "rbutton", "mbutton", "xbutton1", "xbutton2", "wheel_up", "wheel_down", "wheel_left", "wheel_right"];

/// A key of the runtime as it is printed on the keyboard, the mouse or the controller.
pub fn key_name(token: &str) -> String {
    let name = token.strip_prefix("vk_").unwrap_or(token);
    if let Some((_, known)) = NAMES.iter().find(|known| known.0 == name) {
        return (*known).into();
    }
    if MOUSE.contains(&name) {
        return text(&format!("mouse.{name}"));
    }
    if let Some((family, direction)) = name.split_once("_dpad_")
        && matches!(family, "ps" | "xb" | "ns")
    {
        return format!("D-Pad {}", key_name(direction));
    }
    match name.strip_prefix("numpad") {
        Some(digit) if digit.len() == 1 => format!("Num {digit}"),
        _ => name.to_uppercase(),
    }
}

/// The keys a chord holds down. `no_` tokens only exclude keys.
pub fn chord_name(chord: &str) -> String {
    chord.split_whitespace().filter(|token| !token.starts_with("no_")).map(key_name).collect::<Vec<_>>().join(" + ")
}

/// A saved key, `off` included.
pub fn value_name(value: &str) -> String {
    if value == "off" { text("off") } else { chord_name(value) }
}

/// A button of the camera's gamepad.
pub fn pad_button_name(button: &str) -> String {
    match button {
        "up" | "down" | "left" | "right" => format!("D-Pad {}", key_name(button)),
        _ => key_name(button),
    }
}

pub fn pad_value_name(field: PadField, value: &str) -> String {
    match value {
        "off" => text("off"),
        _ if field.is_stick() => text(&format!("pad.{value}")),
        _ => value.split('+').map(pad_button_name).collect::<Vec<_>>().join(" + "),
    }
}

/// A pressed key as `efmr-camera.ini` names it, one key per action. Nothing for a key the camera cannot use.
pub fn camera_key(code: &str) -> Option<&'static str> {
    match code {
        // The runtime cannot tell it from the other Enter, and F10 reloads.
        "NumpadEnter" | "F10" => None,
        "Space" => Some("space"),
        "Enter" => Some("return"),
        "Backspace" => Some("back"),
        "ShiftLeft" | "ShiftRight" => Some("shift"),
        "ControlLeft" | "ControlRight" => Some("control"),
        "AltLeft" | "AltRight" => Some("alt"),
        "Slash" => Some("oem_2"),
        "Backslash" => Some("oem_5"),
        _ => key_by_code(code),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyFilter {
    #[default]
    All,
    Framework,
    Camera,
    Mod,
    Conflict,
}

impl KeyFilter {
    pub const ALL: [Self; 5] = [Self::All, Self::Framework, Self::Camera, Self::Mod, Self::Conflict];

    /// The name of its text below `settings.efmrKeys.filters`, and the part of the page a link asks for.
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Framework => "framework",
            Self::Camera => "camera",
            Self::Mod => "mod",
            Self::Conflict => "conflict",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.name() == name)
    }
}

/// What a filter and a search leave, as positions in the rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisibleKeys {
    pub framework: Vec<usize>,
    /// The keyboard keys of the camera. Its switches come first, the others work only once it flies.
    pub camera: Vec<usize>,
    pub pad: Vec<usize>,
    pub mods: Vec<(KeyGroup, Vec<usize>)>,
    /// Positions in the conflicts.
    pub conflicts: Vec<usize>,
}

impl VisibleKeys {
    pub fn is_empty(&self) -> bool {
        self.framework.is_empty() && self.camera.is_empty() && self.pad.is_empty() && self.mods.is_empty()
    }
}

/// What a row says beside its name and key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowText {
    /// What the key does.
    pub hint: String,
    /// How it stands in the game.
    pub state: Vec<String>,
    /// What keeps it from doing what the row says.
    pub attention: Vec<String>,
}

pub struct KeyList {
    pub keys: EfmrHotkeys,
    by_id: HashMap<String, usize>,
    conflicted: HashSet<String>,
    /// What a search looks through, in lower case.
    searched: Vec<String>,
}

impl KeyList {
    pub fn new(keys: EfmrHotkeys) -> Self {
        let mut list = Self {
            by_id: keys.rows.iter().enumerate().map(|(index, row)| (row.id.clone(), index)).collect(),
            conflicted: keys.conflicts.iter().flat_map(|conflict| conflict.rows.iter().cloned()).collect(),
            searched: Vec::new(),
            keys,
        };
        list.searched = list.keys.rows.iter().map(|row| list.search_text(row)).collect();
        list
    }

    pub fn row(&self, id: &str) -> Option<&KeyRow> {
        self.by_id.get(id).map(|index| &self.keys.rows[*index])
    }

    pub fn is_in_conflict(&self, row: &KeyRow) -> bool {
        self.conflicted.contains(&row.id)
    }

    /// The saved shortcuts of the runtime, to tell whether a key is taken.
    pub fn shortcuts(&self) -> Vec<(Shortcut, &str)> {
        let shortcut = |row: &'_ KeyRow| match &row.edit {
            Some(KeyEdit::Option { shortcut, .. }) => Some(*shortcut),
            _ => None,
        };
        self.keys.rows.iter().filter_map(|row| Some((shortcut(row)?, row.edit.as_ref()?.value()))).collect()
    }

    /// The saved bindings of the gamepad. Nothing for a runtime that keeps them fixed.
    pub fn pad(&self) -> Option<CameraPad> {
        CameraPad::new(|field| {
            self.keys.rows.iter().find_map(|row| match &row.edit {
                Some(KeyEdit::Pad { field: own, value }) if *own == field => Some(value.clone()),
                _ => None,
            })
        })
    }

    pub fn title<'a>(&self, row: &'a KeyRow) -> Cow<'a, str> {
        match &row.subject {
            KeySubject::Mod { label, .. } => label.into(),
            KeySubject::Framework { action, .. } => text(&format!("actions.{}", action.name())).into(),
            KeySubject::Camera { action, .. } => text(&format!("camera.{}", action.name())).into(),
            KeySubject::PadSwitch => text("camera.pad_pad_toggle").into(),
            KeySubject::Pad { field, .. } => text(&format!("camera.{}", field.name())).into(),
        }
    }

    fn menu_event(row: &KeyRow) -> Option<String> {
        let KeySubject::Mod { key: ModKeyKind::Menu { event, page, step, .. }, .. } = &row.subject else { return None };
        Some(match step {
            Some((dx, dy)) if event == "move" => {
                t!("settings.efmrKeys.moveBy", dx = js::number(*dx), dy = js::number(*dy))
            }
            _ => t!(format!("settings.efmrKeys.menuEvents.{event}"), page = page.as_deref().unwrap_or_default()),
        })
    }

    /// The row as a sentence names it, with where it belongs.
    pub fn item_name(&self, row: &KeyRow) -> String {
        let title = self.title(row);
        let name = Self::menu_event(row).map_or_else(|| title.to_string(), |event| format!("{title} · {event}"));
        let group = match &row.subject {
            KeySubject::Mod { group, .. } => group.title.clone(),
            KeySubject::Framework { .. } => text("sources.framework"),
            _ => text("sources.camera"),
        };
        t!("settings.efmrKeys.conflict.item", name = name, group = group)
    }

    fn search_text(&self, row: &KeyRow) -> String {
        let mut words = vec![self.item_name(row)];
        if let KeySubject::Mod { file: Some(file), .. } = &row.subject {
            words.push(file.clone());
        }
        words.extend(row.edit.as_ref().map(|edit| edit.value().to_owned()));
        words.extend(row.layout.all().map(|chord| chord_name(chord)));
        if let KeySubject::Pad { field, .. } = &row.subject {
            words.extend(row.key.as_deref().map(|value| pad_value_name(*field, value)));
        }
        words.join("\n").to_lowercase()
    }

    pub fn visible(&self, filter: KeyFilter, query: &str) -> VisibleKeys {
        let query = query.trim().to_lowercase();
        let mut visible = VisibleKeys::default();
        let mut shown = HashSet::new();
        for (index, row) in self.keys.rows.iter().enumerate() {
            let source = row.source();
            let wanted = match filter {
                KeyFilter::All => true,
                KeyFilter::Framework => source == KeySource::Framework,
                KeyFilter::Camera => source == KeySource::Camera,
                KeyFilter::Mod => source == KeySource::Mod,
                KeyFilter::Conflict => self.is_in_conflict(row),
            };
            if !wanted || !self.searched[index].contains(&query) {
                continue;
            }
            shown.insert(row.id.as_str());
            match &row.subject {
                KeySubject::Framework { .. } => visible.framework.push(index),
                KeySubject::Camera { .. } => visible.camera.push(index),
                KeySubject::PadSwitch | KeySubject::Pad { .. } => visible.pad.push(index),
                KeySubject::Mod { group, .. } => match visible.mods.iter_mut().find(|known| known.0.id == group.id) {
                    Some((_, rows)) => rows.push(index),
                    None => visible.mods.push((group.clone(), vec![index])),
                },
            }
        }
        visible.camera.sort_by_key(|index| match self.keys.rows[*index].subject {
            KeySubject::Camera { action: CameraAction::Toggle, .. } => 0,
            KeySubject::Camera { action: CameraAction::Hold, .. } => 1,
            _ => 2,
        });
        if matches!(filter, KeyFilter::All | KeyFilter::Conflict) {
            let involved = |conflict: &KeyConflict| conflict.rows.iter().any(|id| shown.contains(id.as_str()));
            visible.conflicts =
                (0..self.keys.conflicts.len()).filter(|index| involved(&self.keys.conflicts[*index])).collect();
        }
        visible
    }

    /// The key in effect, which a saved change replaces only with the next reload.
    fn current<'a>(row: &'a KeyRow) -> &'a str {
        let first = || row.chords.first().and_then(|chord| chord.split_whitespace().next());
        row.key.as_deref().or_else(first).unwrap_or("off")
    }

    fn game_still_uses(&self, row: &KeyRow) -> Option<String> {
        let current = Self::current(row);
        let saved = row.edit.as_ref()?.value();
        if current == saved {
            return None;
        }
        match &row.subject {
            KeySubject::Pad { field, legacy: true } => {
                Some(t!("settings.efmrKeys.pad.legacy", key = pad_value_name(*field, current)))
            }
            KeySubject::Pad { field, .. } if row.reported => {
                Some(t!("settings.efmrKeys.currentKey", key = pad_value_name(*field, current)))
            }
            KeySubject::PadSwitch => None,
            _ if row.reported && !matches!(row.inactive, Some(Inactive::Dof | Inactive::Path)) => {
                Some(t!("settings.efmrKeys.currentKey", key = value_name(current)))
            }
            _ => None,
        }
    }

    /// Who has the key instead of this row.
    fn yields_to(&self, row: &KeyRow) -> Option<String> {
        let id = row.disabled_by.as_deref()?;
        let winner = self.row(id);
        let name = winner.map_or_else(|| id.to_owned(), |winner| self.item_name(winner));
        let key = if row.reported { "disabledBy" } else { "estimatedDisabledBy" };
        let mut sentence = t!(format!("settings.efmrKeys.{key}"), name = name);
        // Another file of the same Mod can declare a key of the same name.
        if let Some(KeySubject::Mod { group, file: Some(file), label, .. }) = winner.map(|winner| &winner.subject) {
            let twin = self.keys.rows.iter().any(|other| {
                matches!(&other.subject, KeySubject::Mod { group: own, file: Some(from), label: name, .. }
                    if own.id == group.id && name == label && from != file)
            });
            if twin {
                sentence = format!("{sentence} · {file}");
            }
        }
        Some(sentence)
    }

    pub fn describe(&self, row: &KeyRow) -> RowText {
        let mut words = RowText::default();
        match &row.subject {
            KeySubject::Mod { key: ModKeyKind::Script { trigger, state, .. }, .. } => {
                let key = format!("settings.efmrKeys.types.{}", trigger.name());
                words.hint = if crate::i18n::exists(&key) { t!(key) } else { text("types.activate") };
                if let Some(state) = state {
                    match (state.current, state.steps) {
                        (Some(current), Some(steps)) if steps > 0 => {
                            words.state.push(t!("settings.efmrKeys.state.step", current = current + 1, steps = steps))
                        }
                        _ if trigger.name() == "toggle" => {
                            words.state.push(text(if state.on { "state.on" } else { "state.off" }));
                        }
                        _ => {}
                    }
                }
            }
            KeySubject::Mod { key: ModKeyKind::Menu { state, .. }, .. } => {
                words.hint = Self::menu_event(row).unwrap_or_default();
                if let Some(state) = state.as_ref().filter(|_| row.is_active()) {
                    words.state.push(match state.page {
                        _ if !state.active => text("state.menuInactive"),
                        Some(page) if state.open => t!("settings.efmrKeys.state.menuOpen", page = page),
                        _ => text("state.menuClosed"),
                    });
                    if let Some(enabled) = state.enabled {
                        words.state.push(text(if enabled { "state.enabled" } else { "state.disabled" }));
                    }
                }
            }
            KeySubject::Framework { action, persists } => {
                let saved = if *persists && *action == FrameworkAction::OutlineKey { "_saved" } else { "" };
                words.hint = text(&format!("hints.{}{saved}", action.name()));
            }
            KeySubject::Camera { action: CameraAction::Toggle, .. } => words.hint = text("hints.toggle"),
            KeySubject::Camera { action: CameraAction::Hold, .. } => words.hint = text("hints.hold"),
            KeySubject::PadSwitch => words.hint = text("hints.pad_pad_toggle"),
            KeySubject::Pad { field: PadField::PadChord, .. } => words.hint = text("pad.chord"),
            KeySubject::Camera { .. } | KeySubject::Pad { .. } => {}
        }
        words.state.extend(row.inactive.map(|inactive| text(&format!("inactive.{}", inactive.name()))));
        words.state.extend(row.fixed.map(|fixed: FixedBy| text(&format!("fixed.{}", fixed.name()))));
        words.attention.extend(self.game_still_uses(row));
        words.attention.extend(self.yields_to(row));
        words
    }

    /// The chords of each family of controllers that has some, by its name.
    pub fn controllers(row: &KeyRow) -> impl Iterator<Item = (&'static str, String)> {
        [("PS", &row.layout.ps), ("Xbox", &row.layout.xb), ("Switch", &row.layout.ns)]
            .into_iter()
            .filter(|family| !family.1.is_empty())
            .map(|(name, chords)| (name, chords.iter().map(|chord| chord_name(chord)).collect::<Vec<_>>().join(" / ")))
    }

    fn names(&self, ids: &[String]) -> String {
        const SHOWN: usize = 4;
        let names: Vec<_> = ids
            .iter()
            .take(SHOWN)
            .map(|id| self.row(id).map_or_else(|| id.clone(), |row| self.item_name(row)))
            .collect();
        let names = names.join(&t!("common.listSeparator"));
        if ids.len() > SHOWN { t!("settings.efmrKeys.conflict.more", names = names, count = ids.len()) } else { names }
    }

    /// Who has a key that several rows press, and who lost it.
    pub fn explain(&self, conflict: &KeyConflict) -> String {
        let mut sentences = Vec::new();
        if !conflict.disabled.is_empty() {
            let known = conflict.disabled.iter().all(|id| self.row(id).is_some_and(|row| row.reported));
            let key = if known { "disabled" } else { "estimated" };
            sentences.push(t!(format!("settings.efmrKeys.conflict.{key}"), names = self.names(&conflict.disabled)));
        }
        if !conflict.together.is_empty() {
            let key = if conflict.together.len() > 1 { "together" } else { "wins" };
            sentences.push(t!(format!("settings.efmrKeys.conflict.{key}"), names = self.names(&conflict.together)));
        }
        sentences.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_called_what_is_printed_on_them() {
        for (token, name) in [
            ("vk_prior", "Page Up"),
            ("numpad5", "Num 5"),
            ("5", "5"),
            ("f8", "F8"),
            ("ps_dpad_up", "D-Pad ↑"),
            ("xb_left_thumb", "LS"),
            ("ns_minus", "−"),
        ] {
            assert_eq!(key_name(token), name);
        }
        assert_eq!(chord_name("ctrl no_alt f8 no_modifiers"), "Ctrl + F8");
        assert_eq!(pad_value_name(PadField::PadChord, "l3+r3"), "LS + RS");
        assert_eq!(pad_value_name(PadField::PadZoomIn, "up"), "D-Pad ↑");
        assert_ne!(pad_value_name(PadField::PadMove, "left"), "D-Pad ←");
    }

    #[test]
    fn the_camera_takes_keys_that_shortcuts_do_not() {
        assert_eq!(camera_key("Space"), Some("space"));
        assert_eq!(camera_key("ShiftRight"), Some("shift"));
        assert_eq!(camera_key("PageUp"), Some("prior"));
        for code in ["NumpadEnter", "F10", "Escape", "MetaLeft"] {
            assert_eq!(camera_key(code), None, "{code}");
        }
    }
}
