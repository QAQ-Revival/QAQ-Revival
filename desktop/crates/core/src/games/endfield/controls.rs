//! The controls that loaded Mods declare, in the form the in-game window shows them. EFMR and EFF fill
//! the same shape. Every text comes from Mod authors and is shown as plain text.

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlSource {
    Efmr,
    Eff,
}

/// What a control is to its runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetKind {
    Key,
    /// A button or slider of a menu of EFMR.
    Button,
    Slider,
    /// An action or value of a Mod of EFF.
    Action,
    Value,
}

impl TargetKind {
    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Button => "button",
            Self::Slider => "slider",
            Self::Action => "action",
            Self::Value => "value",
        }
    }
}

/// How the runtime finds a control again. Valid until its Mods are reloaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlTarget {
    pub source: ControlSource,
    pub(super) generation: Option<u32>,
    pub(super) kind: TargetKind,
    /// The menu or Mod before the control within it.
    pub(super) indices: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UseKind {
    Press,
    /// Steps a cycle backwards.
    Back,
    /// The second action of a button.
    Secondary,
    Set(f64),
}

/// One use of a control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlUse {
    pub target: ControlTarget,
    pub how: UseKind,
}

/// What a key does when pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyTrigger {
    #[default]
    Activate,
    Press,
    /// Works while it is held, so it cannot be used from outside the game.
    Hold,
    Toggle,
    Cycle,
    #[serde(other)]
    Other,
}

impl KeyTrigger {
    /// The name of its text below `settings.efmrKeys.types`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Activate => "activate",
            Self::Press => "press",
            Self::Hold => "hold",
            Self::Toggle => "toggle",
            Self::Cycle => "cycle",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ControlKind {
    #[serde(rename_all = "camelCase")]
    Key {
        /// The keys that do the same in the game.
        chords: Vec<String>,
        trigger: KeyTrigger,
        steps: Option<u32>,
        /// The step last used.
        current: Option<u32>,
        /// Nothing when the runtime does not tell.
        on: Option<bool>,
        /// It can also step back.
        back: bool,
    },
    #[serde(rename_all = "camelCase")]
    Button {
        /// `= 2` for one that assigns a value and has no name of its own.
        detail: String,
        primary: bool,
        secondary: bool,
        /// Every value it would assign is in place. Nothing when it assigns none.
        selected: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    Slider { value: f64, min: f64, max: f64, step: Option<f64> },
    /// A value without both bounds.
    #[serde(rename_all = "camelCase")]
    Number { value: f64, min: Option<f64>, max: Option<f64>, step: Option<f64> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlItem {
    pub label: String,
    #[serde(flatten)]
    pub kind: ControlKind,
    /// Not while its Mod is inactive or every Mod is hidden.
    pub enabled: bool,
    /// The menu of EFMR it is in.
    pub menu: Option<String>,
    pub target: ControlTarget,
}

impl ControlItem {
    pub fn using(&self, how: UseKind) -> ControlUse {
        ControlUse { target: self.target.clone(), how }
    }
}

/// The controls of one Mod.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlGroup {
    pub id: String,
    pub title: String,
    pub items: Vec<ControlItem>,
}
