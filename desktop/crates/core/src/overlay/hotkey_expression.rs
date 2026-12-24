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

pub fn parse(_expression: &str) -> HotkeyExpression {
    todo!()
}

/// Of a binding's alternatives, the one the manager can press, else mouse before controller.
pub fn preferred(_alternatives: &[HotkeyExpression]) -> Option<&HotkeyExpression> {
    todo!()
}

impl HotkeyExpression {
    pub fn payload(&self) -> HotkeyPayload {
        todo!()
    }
}

impl HotkeyPayload {
    /// The payload of an expression given as text, as `mods.ini` writes it.
    pub fn from_expression(_expression: &str) -> Self {
        todo!()
    }
    pub fn is_applicable(&self) -> bool {
        todo!()
    }
    /// Why the manager cannot press this binding.
    pub fn unsupported_message(&self) -> String {
        todo!()
    }
    /// `Ctrl+F6`, the `{keys}` of a user's own command.
    pub fn command_text(&self) -> String {
        todo!()
    }
}
