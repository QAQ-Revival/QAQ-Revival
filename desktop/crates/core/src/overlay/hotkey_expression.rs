//! Reads the key expressions of Mod scripts (`no_modifiers VK_F6`, `ctrl [`) and turns them into
//! what the interface shows and what is pressed in the game.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Keyboard,
    Mouse,
    Xinput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyToken {
    /// A virtual key name such as `VK_CONTROL`, or `0X..`.
    pub code: String,
    pub display: String,
    pub device: Device,
    pub is_modifier: bool,
    /// How a user's own key command names the key.
    pub command_token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyExpression {
    pub original: String,
    pub pressed: Vec<HotkeyToken>,
    /// Keys the binding wants not held.
    pub released: Vec<HotkeyToken>,
    pub display_keys: Vec<String>,
    pub command_keys: Vec<String>,
    pub unsupported_tokens: Vec<String>,
    pub devices: Vec<Device>,
    pub has_positive: bool,
    /// The manager can press it: keyboard keys only, all of them known.
    pub can_auto_apply: bool,
    pub uses_mouse: bool,
    #[serde(rename = "usesXInput")]
    pub uses_xinput: bool,
    pub display_label: String,
}

/// The part of an expression that is pressed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyPayload {
    pub original: String,
    pub pressed: Vec<HotkeyToken>,
    pub released: Vec<HotkeyToken>,
    pub display_keys: Vec<String>,
    pub command_keys: Vec<String>,
    pub devices: Vec<Device>,
    pub can_auto_apply: bool,
}

const SHIFT: &str = "VK_SHIFT";
/// What `NO_MODIFIERS` stands for.
const MODIFIERS: [&str; 5] = ["VK_CONTROL", SHIFT, "VK_MENU", "VK_LWIN", "VK_RWIN"];

/// Names a script may use, separated by spaces, the first being the virtual key itself; then what
/// is shown and, where it differs, what a user's command receives.
const KEYS: &[(&str, &str, &str)] = &[
    ("VK_CONTROL CTRL CONTROL", "Ctrl", ""),
    ("VK_LCONTROL", "LCtrl", ""),
    ("VK_RCONTROL", "RCtrl", ""),
    ("VK_MENU ALT MENU", "Alt", ""),
    ("VK_LMENU", "LAlt", ""),
    ("VK_RMENU", "RAlt", ""),
    ("VK_SHIFT SHIFT", "Shift", ""),
    ("VK_LSHIFT", "LShift", ""),
    ("VK_RSHIFT", "RShift", ""),
    ("VK_LWIN LWIN", "LWin", ""),
    ("VK_RWIN RWIN", "RWin", ""),
    ("VK_UP UP", "Up", ""),
    ("VK_DOWN DOWN", "Down", ""),
    ("VK_LEFT LEFT", "Left", ""),
    ("VK_RIGHT RIGHT", "Right", ""),
    ("VK_RETURN ENTER RETURN", "Enter", ""),
    ("VK_ESCAPE ESC ESCAPE", "Esc", ""),
    ("VK_TAB TAB", "Tab", ""),
    ("VK_BACK BACK BACKSPACE", "Backspace", ""),
    ("VK_DELETE DELETE DEL", "Delete", ""),
    ("VK_INSERT INSERT INS", "Insert", ""),
    ("VK_HOME HOME", "Home", ""),
    ("VK_END END", "End", ""),
    ("VK_PRIOR PAGEUP PGUP PRIOR", "PageUp", ""),
    ("VK_NEXT PAGEDOWN PGDN NEXT", "PageDown", ""),
    ("VK_SPACE SPACE SPACEBAR", "Space", ""),
    ("VK_OEM_MINUS", "-", ""),
    ("VK_OEM_PLUS", "=", ""),
    ("VK_OEM_COMMA", ",", ""),
    ("VK_OEM_PERIOD", ".", ""),
    ("VK_OEM_1", ";", ""),
    ("VK_OEM_2", "/", ""),
    ("VK_OEM_3", "`", ""),
    ("VK_OEM_4", "[", ""),
    ("VK_OEM_5", "\\", ""),
    ("VK_OEM_6", "]", ""),
    ("VK_OEM_7", "'", ""),
    ("VK_DECIMAL", "NumPad.", "NumPadDecimal"),
    ("VK_ADD", "NumPad+", "NumPadAdd"),
    ("VK_SUBTRACT", "NumPad-", "NumPadSubtract"),
    ("VK_MULTIPLY", "NumPad*", "NumPadMultiply"),
    ("VK_DIVIDE", "NumPad/", "NumPadDivide"),
];

/// Names, command token and the text that names the button.
const MOUSE: &[(&str, &str, &str)] = &[
    ("VK_LBUTTON LBUTTON", "MouseLeft", "backend.overlay.hotkeyExpression.leftMouse"),
    ("VK_RBUTTON RBUTTON", "MouseRight", "backend.overlay.hotkeyExpression.rightMouse"),
    ("VK_MBUTTON MBUTTON", "MouseMiddle", "backend.overlay.hotkeyExpression.middleMouse"),
    ("VK_XBUTTON1 XBUTTON1", "MouseX1", "backend.overlay.hotkeyExpression.extraMouseOne"),
    ("VK_XBUTTON2 XBUTTON2", "MouseX2", "backend.overlay.hotkeyExpression.extraMouseTwo"),
];

/// Characters of a US keyboard and the key they are on; the second row needs Shift.
const PLAIN: &str = "[]\\;',./-=`";
const PLAIN_KEYS: [&str; 11] = [
    "VK_OEM_4", "VK_OEM_6", "VK_OEM_5", "VK_OEM_1", "VK_OEM_7", "VK_OEM_COMMA", "VK_OEM_PERIOD", "VK_OEM_2",
    "VK_OEM_MINUS", "VK_OEM_PLUS", "VK_OEM_3",
];
const SHIFTED: &str = "{}|:\"<>?_+~";

fn token(code: impl Into<String>, display: &str, command: &str, device: Device) -> HotkeyToken {
    let code = code.into();
    HotkeyToken {
        is_modifier: modifier_order(&code).is_some(),
        code,
        display: display.to_owned(),
        device,
        command_token: if command.is_empty() { display } else { command }.to_owned(),
    }
}

fn modifier_order(code: &str) -> Option<u8> {
    Some(match code {
        "VK_CONTROL" | "VK_LCONTROL" | "VK_RCONTROL" => 0,
        "VK_SHIFT" | "VK_LSHIFT" | "VK_RSHIFT" => 1,
        "VK_MENU" | "VK_LMENU" | "VK_RMENU" => 2,
        "VK_LWIN" | "VK_RWIN" => 3,
        _ => return None,
    })
}

/// `F1` to `F24` and the like: the number behind `prefix`, without a leading zero.
fn numbered<'a>(name: &'a str, prefix: &str, last: u8) -> Option<&'a str> {
    let digits = name.strip_prefix(prefix)?;
    let number: u8 = digits.parse().ok()?;
    (number <= last && number.to_string() == digits).then_some(digits)
}

/// The key a word names, and whether it needs Shift held.
fn resolve(word: &str) -> Option<(HotkeyToken, bool)> {
    let mut letters = word.chars();
    if let (Some(letter), None) = (letters.next(), letters.next()) {
        for (row, shifted) in [(PLAIN, false), (SHIFTED, true)] {
            if let Some(index) = row.chars().position(|item| item == letter) {
                return Some((token(PLAIN_KEYS[index], word, "", Device::Keyboard), shifted));
            }
        }
    }
    let name = word.to_uppercase();
    let named = |names: &str| names.split(' ').any(|item| item == name);
    if let Some((names, display, command)) = KEYS.iter().find(|key| named(key.0)) {
        let code = names.split(' ').next().unwrap_or_default();
        return Some((token(code, display, command, Device::Keyboard), false));
    }
    if let Some((names, command, text)) = MOUSE.iter().find(|key| named(key.0)) {
        let code = names.split(' ').next().unwrap_or_default();
        return Some((token(code, &crate::t!(text), command, Device::Mouse), false));
    }
    let keyboard = |code: String, display: &str| Some((token(code, display, "", Device::Keyboard), false));
    if name.strip_prefix("0X").is_some_and(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit())) {
        return keyboard(name.clone(), &name);
    }
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return keyboard(format!("VK_{name}"), &name);
    }
    let bare = name.strip_prefix("VK_").unwrap_or(&name);
    if numbered(bare, "F", 24).is_some_and(|number| number != "0") {
        return keyboard(format!("VK_{bare}"), bare);
    }
    if let Some(digit) = numbered(bare, "NUMPAD", 9) {
        return keyboard(format!("VK_{bare}"), &format!("NumPad{digit}"));
    }
    // XInput: XB_A, XB1_LEFT_SHOULDER.
    let button = name.strip_prefix("XB")?.trim_start_matches(|letter: char| letter.is_ascii_digit()).strip_prefix('_')?;
    if button.is_empty() || !button.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_') {
        return None;
    }
    Some((token(name.clone(), &button.replace('_', " "), &name, Device::Xinput), false))
}

/// Each key once, modifiers first in the order Ctrl, Shift, Alt, Win.
fn ordered(tokens: Vec<HotkeyToken>) -> Vec<HotkeyToken> {
    let mut unique: Vec<HotkeyToken> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if !unique.iter().any(|known| known.device == token.device && known.code == token.code) {
            unique.push(token);
        }
    }
    unique.sort_by_key(|token| modifier_order(&token.code).unwrap_or(100));
    unique
}

pub fn parse(expression: &str) -> HotkeyExpression {
    let original = expression.trim().to_owned();
    let (mut explicit, mut pressed, mut released, mut unsupported_tokens) = (vec![], vec![], vec![], vec![]);
    for word in original.split_whitespace() {
        if word.eq_ignore_ascii_case("NO_MODIFIERS") {
            released.extend(MODIFIERS.iter().filter_map(|code| resolve(code)).map(|key| key.0));
            continue;
        }
        let negated = word.get(..3).filter(|prefix| prefix.eq_ignore_ascii_case("NO_")).map(|_| &word[3..]);
        let Some((key, shifted)) = resolve(negated.unwrap_or(word)) else {
            unsupported_tokens.push(word.to_owned());
            continue;
        };
        if negated.is_some() {
            released.push(key);
            continue;
        }
        explicit.push(key.clone());
        if shifted {
            pressed.extend(resolve(SHIFT).map(|key| key.0));
        }
        pressed.push(key);
    }
    let (explicit, pressed, released) = (ordered(explicit), ordered(pressed), ordered(released));
    let mut devices: Vec<Device> = Vec::new();
    for key in &pressed {
        if !devices.contains(&key.device) {
            devices.push(key.device);
        }
    }
    let display_keys: Vec<String> = explicit.into_iter().map(|key| key.display).collect();
    HotkeyExpression {
        command_keys: pressed.iter().map(|key| key.command_token.clone()).collect(),
        has_positive: !pressed.is_empty(),
        can_auto_apply: devices == [Device::Keyboard] && unsupported_tokens.is_empty(),
        uses_mouse: devices.contains(&Device::Mouse),
        uses_xinput: devices.contains(&Device::Xinput),
        display_label: if display_keys.is_empty() { original.clone() } else { display_keys.join(" + ") },
        original,
        pressed,
        released,
        display_keys,
        unsupported_tokens,
        devices,
    }
}

/// Of a binding's alternatives, the one the manager can press, else mouse before controller.
pub fn preferred(alternatives: &[HotkeyExpression]) -> Option<&HotkeyExpression> {
    alternatives.iter().min_by_key(|item| match item {
        item if item.can_auto_apply => 0,
        item if item.uses_mouse => 1,
        item if item.uses_xinput => 2,
        item if item.has_positive => 3,
        _ => 4,
    })
}

impl HotkeyExpression {
    pub fn payload(&self) -> HotkeyPayload {
        HotkeyPayload {
            original: self.original.clone(),
            pressed: self.pressed.clone(),
            released: self.released.clone(),
            display_keys: self.display_keys.clone(),
            command_keys: self.command_keys.clone(),
            devices: self.devices.clone(),
            can_auto_apply: self.can_auto_apply,
        }
    }
}

impl HotkeyPayload {
    /// The payload of an expression given as text, as a Mod's script writes it.
    pub fn from_expression(expression: &str) -> Self {
        parse(expression).payload()
    }

    pub fn is_applicable(&self) -> bool {
        self.can_auto_apply && !self.pressed.is_empty() && self.pressed.iter().all(|key| key.device == Device::Keyboard)
    }

    /// Why the manager cannot press this binding.
    pub fn unsupported_message(&self) -> String {
        let uses = |device| self.pressed.iter().any(|key| key.device == device);
        if self.pressed.is_empty() {
            crate::t!("backend.overlay.hotkeyExpression.applicableHotkeyMissing")
        } else if uses(Device::Mouse) {
            crate::t!("backend.overlay.hotkeyExpression.mouseHotkeyUnsupported")
        } else if uses(Device::Xinput) {
            crate::t!("backend.overlay.hotkeyExpression.controllerHotkeyUnsupported")
        } else {
            crate::t!("backend.overlay.hotkeyExpression.hotkeyUnsupported")
        }
    }

    /// `Ctrl+F6`, the `{keys}` of a user's own command.
    pub fn command_text(&self) -> String {
        let keys = if self.command_keys.is_empty() { &self.display_keys } else { &self.command_keys };
        keys.join("+")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_come_first_and_shifted_characters_hold_shift() {
        let parsed = parse("  x alt CTRL no_shift ? ");
        assert_eq!(parsed.display_keys, ["Ctrl", "Alt", "X", "?"]);
        assert_eq!(parsed.command_keys, ["Ctrl", "Shift", "Alt", "X", "?"]);
        assert_eq!(parsed.released.iter().map(|key| key.code.as_str()).collect::<Vec<_>>(), ["VK_SHIFT"]);
        assert_eq!(parsed.display_label, "Ctrl + Alt + X + ?");
        assert!(parsed.can_auto_apply);
        assert_eq!(parse("no_modifiers VK_F6").released.len(), 5);
        assert_eq!(parse("no_modifiers VK_F6").pressed[0].display, "F6");
    }

    #[test]
    fn every_spelling_names_its_key() {
        for (word, code) in [
            ("a", "VK_A"), ("7", "VK_7"), ("f24", "VK_F24"), ("vk_f1", "VK_F1"), ("NumPad5", "VK_NUMPAD5"),
            ("VK_NUMPAD0", "VK_NUMPAD0"), ("0x7b", "0X7B"), ("pgdn", "VK_NEXT"), ("\\", "VK_OEM_5"), ("|", "VK_OEM_5"),
            ("vk_oem_7", "VK_OEM_7"), ("xb2_left_shoulder", "XB2_LEFT_SHOULDER"),
        ] {
            assert_eq!(parse(word).pressed.last().map(|key| key.code.as_str()), Some(code), "{word}");
        }
        // 3DMigoto does not read VK_A either.
        for word in ["VK_A", "F25", "F0", "F01", "NUMPAD10", "XB_", "0x", "什么"] {
            assert_eq!(parse(word).unsupported_tokens, [word], "{word}");
        }
        assert_eq!(parse("XB_LEFT_SHOULDER").display_label, "LEFT SHOULDER");
    }

    #[test]
    fn only_a_complete_keyboard_binding_is_pressed() {
        let options: Vec<_> = ["VK_LBUTTON", "XB_A", "no_ctrl", "ctrl y", "ctrl whatever"].map(parse).into();
        assert_eq!(options.iter().map(|item| item.can_auto_apply).collect::<Vec<_>>(), [false, false, false, true, false]);
        assert_eq!(preferred(&options).unwrap().original, "ctrl y");
        assert_eq!(preferred(&options[..2]).unwrap().original, "VK_LBUTTON");
        assert!(!options[4].payload().is_applicable());
        assert_eq!(options[3].payload().command_text(), "Ctrl+Y");
    }
}
