//! EFMR's keyboard shortcuts, the keys of `efmr-options.ini`. The settings writer and every page
//! that edits a shortcut follow the same rules.

use std::fmt;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shortcut {
    HudKey,
    ModsKey,
    OutlineKey,
    ReloadKey,
    CaptureKey,
    SkipKey,
}

impl Shortcut {
    pub const ALL: [Self; 6] =
        [Self::HudKey, Self::ModsKey, Self::OutlineKey, Self::ReloadKey, Self::CaptureKey, Self::SkipKey];

    /// The name in the file, and of its texts below `settings.efmrKeys`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::HudKey => "hud_key",
            Self::ModsKey => "mods_key",
            Self::OutlineKey => "outline_key",
            Self::ReloadKey => "reload_key",
            Self::CaptureKey => "capture_key",
            Self::SkipKey => "skip_key",
        }
    }

    pub const fn default_key(self) -> &'static str {
        match self {
            Self::HudKey | Self::OutlineKey => "off",
            Self::ModsKey => "f11",
            Self::ReloadKey => "f10",
            Self::CaptureKey => "ctrl f8",
            Self::SkipKey => "ctrl f9",
        }
    }

    /// The keys a runtime before 1.1.0.260 takes, still the quick choices of a page. The last three
    /// shortcuts were fixed then.
    pub const fn legacy_choices(self) -> Option<&'static [&'static str]> {
        match self {
            Self::HudKey | Self::OutlineKey => Some(&["off", "f6", "f7", "f8", "f9"]),
            Self::ModsKey => Some(&["off", "f6", "f7", "f8", "f9", "f11"]),
            _ => None,
        }
    }

    pub const fn allows_ctrl(self) -> bool {
        matches!(self, Self::CaptureKey | Self::SkipKey)
    }

    /// Whether the runtime takes `value` here. `extended` is a runtime of 1.1.0.260 or later.
    pub fn accepts(self, value: &str, extended: bool) -> bool {
        if !extended {
            return self.legacy_choices().is_some_and(|choices| choices.contains(&value));
        }
        if value == "off" {
            return self != Self::ReloadKey;
        }
        let key = value.strip_prefix("ctrl ").filter(|_| self.allows_ctrl()).unwrap_or(value);
        is_key(key) && (key != "f10" || self == Self::ReloadKey)
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// A key a shortcut can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyName {
    /// `KeyboardEvent.code`.
    pub code: &'static str,
    /// The Windows virtual key. Enter on the keypad shares its with the other Enter.
    pub virtual_key: u16,
    /// The runtime's name.
    pub name: &'static str,
}

macro_rules! key_names {
    ($($code:literal $virtual_key:literal $name:literal,)*) => {
        &[$(KeyName { code: $code, virtual_key: $virtual_key, name: $name }),*]
    };
}

#[rustfmt::skip]
pub const KEYS: &[KeyName] = key_names![
    "KeyA" 0x41 "a", "KeyB" 0x42 "b", "KeyC" 0x43 "c", "KeyD" 0x44 "d", "KeyE" 0x45 "e", "KeyF" 0x46 "f",
    "KeyG" 0x47 "g", "KeyH" 0x48 "h", "KeyI" 0x49 "i", "KeyJ" 0x4a "j", "KeyK" 0x4b "k", "KeyL" 0x4c "l",
    "KeyM" 0x4d "m", "KeyN" 0x4e "n", "KeyO" 0x4f "o", "KeyP" 0x50 "p", "KeyQ" 0x51 "q", "KeyR" 0x52 "r",
    "KeyS" 0x53 "s", "KeyT" 0x54 "t", "KeyU" 0x55 "u", "KeyV" 0x56 "v", "KeyW" 0x57 "w", "KeyX" 0x58 "x",
    "KeyY" 0x59 "y", "KeyZ" 0x5a "z",
    "Digit0" 0x30 "0", "Digit1" 0x31 "1", "Digit2" 0x32 "2", "Digit3" 0x33 "3", "Digit4" 0x34 "4",
    "Digit5" 0x35 "5", "Digit6" 0x36 "6", "Digit7" 0x37 "7", "Digit8" 0x38 "8", "Digit9" 0x39 "9",
    "Numpad0" 0x60 "numpad0", "Numpad1" 0x61 "numpad1", "Numpad2" 0x62 "numpad2", "Numpad3" 0x63 "numpad3",
    "Numpad4" 0x64 "numpad4", "Numpad5" 0x65 "numpad5", "Numpad6" 0x66 "numpad6", "Numpad7" 0x67 "numpad7",
    "Numpad8" 0x68 "numpad8", "Numpad9" 0x69 "numpad9",
    "F1" 0x70 "f1", "F2" 0x71 "f2", "F3" 0x72 "f3", "F4" 0x73 "f4", "F5" 0x74 "f5", "F6" 0x75 "f6",
    "F7" 0x76 "f7", "F8" 0x77 "f8", "F9" 0x78 "f9", "F10" 0x79 "f10", "F11" 0x7a "f11", "F12" 0x7b "f12",
    "F13" 0x7c "f13", "F14" 0x7d "f14", "F15" 0x7e "f15", "F16" 0x7f "f16", "F17" 0x80 "f17", "F18" 0x81 "f18",
    "F19" 0x82 "f19", "F20" 0x83 "f20", "F21" 0x84 "f21", "F22" 0x85 "f22", "F23" 0x86 "f23", "F24" 0x87 "f24",
    "NumpadAdd" 0x6b "add", "NumpadSubtract" 0x6d "subtract", "NumpadMultiply" 0x6a "multiply",
    "NumpadDivide" 0x6f "divide", "NumpadDecimal" 0x6e "decimal", "NumpadEnter" 0x0d "numpad_enter",
    "ArrowUp" 0x26 "up", "ArrowDown" 0x28 "down", "ArrowLeft" 0x25 "left", "ArrowRight" 0x27 "right",
    "PageUp" 0x21 "prior", "PageDown" 0x22 "next", "Home" 0x24 "home", "End" 0x23 "end",
    "Insert" 0x2d "insert", "Delete" 0x2e "delete",
];

fn is_key(name: &str) -> bool {
    KEYS.iter().any(|key| key.name == name)
}

/// The runtime's name of a pressed key, by its `KeyboardEvent.code`.
pub fn key_by_code(code: &str) -> Option<&'static str> {
    KEYS.iter().find(|key| key.code == code).map(|key| key.name)
}

/// Keys held while another one is pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// The value of a shortcut recorded from a key press, if it can be used for that shortcut.
pub fn recorded(shortcut: Shortcut, key: &str, held: Modifiers) -> Option<String> {
    if held.alt || held.shift || held.meta {
        return None;
    }
    let value = if held.ctrl { format!("ctrl {key}") } else { key.to_owned() };
    shortcut.accepts(&value, true).then_some(value)
}

/// Whether another of the `saved` shortcuts uses the key.
pub fn is_taken<'a>(saved: impl IntoIterator<Item = (Shortcut, &'a str)>, shortcut: Shortcut, value: &str) -> bool {
    value != "off" && saved.into_iter().any(|(other, key)| other != shortcut && key == value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shortcut_takes_the_keys_its_runtime_reads() {
        use Shortcut::*;
        for (shortcut, value, extended, expected) in [
            (HudKey, "f8", false, true),
            (HudKey, "f11", false, false),
            (ModsKey, "f11", false, true),
            (ReloadKey, "f10", false, false),
            (HudKey, "numpad_enter", true, true),
            (HudKey, "f10", true, false),
            (HudKey, "ctrl f8", true, false),
            (HudKey, "off", true, true),
            (ReloadKey, "off", true, false),
            (ReloadKey, "f10", true, true),
            (CaptureKey, "ctrl f8", true, true),
            (CaptureKey, "ctrl f10", true, false),
            (CaptureKey, "space", true, false),
        ] {
            assert_eq!(shortcut.accepts(value, extended), expected, "{shortcut} {value} {extended}");
        }
        for shortcut in Shortcut::ALL {
            assert!(shortcut.accepts(shortcut.default_key(), true));
        }
    }

    #[test]
    fn a_key_press_becomes_a_value_only_where_it_fits() {
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        assert_eq!(recorded(Shortcut::CaptureKey, key_by_code("F8").unwrap(), ctrl).as_deref(), Some("ctrl f8"));
        assert_eq!(recorded(Shortcut::HudKey, "f8", ctrl), None);
        assert_eq!(recorded(Shortcut::HudKey, "f8", Modifiers { shift: true, ..Default::default() }), None);
        assert_eq!(key_by_code("NumpadEnter"), Some("numpad_enter"));
        assert_eq!(key_by_code("Space"), None);
        let saved = [(Shortcut::HudKey, "f8"), (Shortcut::ModsKey, "off")];
        assert!(is_taken(saved, Shortcut::ModsKey, "f8"));
        assert!(!is_taken(saved, Shortcut::HudKey, "f8"));
        assert!(!is_taken(saved, Shortcut::HudKey, "off"));
    }
}
