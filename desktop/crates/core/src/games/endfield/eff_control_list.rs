//! EFF's `list` reply as controls of the in-game window. A control without a name, or one that cannot
//! be used from outside the game, is left out.

use super::controls::{ControlGroup, ControlItem, ControlKind, ControlSource, ControlTarget, KeyTrigger, TargetKind};
use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffKey {
    pub index: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub trigger: KeyTrigger,
    pub key: String,
    pub variable: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffAction {
    pub index: u32,
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffValue {
    pub index: u32,
    pub variable: String,
    pub value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub integer: bool,
}

/// One Mod as EFF lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EffModControls {
    pub index: u32,
    pub id: String,
    /// The Mod's folder. Two copies of a Mod share the id.
    pub root: String,
    pub enabled: bool,
    pub keys_enabled: bool,
    pub keys: Vec<EffKey>,
    pub actions: Vec<EffAction>,
    pub values: Vec<EffValue>,
}

fn variable_name(variable: &str) -> &str {
    variable.strip_prefix('$').unwrap_or(variable)
}

fn items(entry: &EffModControls, generation: Option<u32>, hidden: bool) -> Vec<ControlItem> {
    let item = |label: &str, kind, enabled, target, index| ControlItem {
        label: label.to_owned(),
        kind,
        enabled,
        menu: None,
        target: ControlTarget { source: ControlSource::Eff, generation, kind: target, indices: vec![entry.index, index] },
    };
    // An inactive Mod, or one with its keys off, refuses keys and actions; its values only need it active.
    let usable = !hidden && entry.enabled;
    let keys_usable = usable && entry.keys_enabled;
    let keys = entry.keys.iter().filter_map(|key| {
        let label = if key.id.is_empty() { variable_name(&key.variable) } else { &key.id };
        let kind = ControlKind::Key {
            chords: if key.key.is_empty() { Vec::new() } else { vec![key.key.clone()] },
            trigger: key.trigger,
            steps: None,
            current: None,
            on: None,
            back: false,
        };
        (key.trigger != KeyTrigger::Hold && !label.is_empty()).then(|| item(label, kind, keys_usable, TargetKind::Key, key.index))
    });
    let actions = entry.actions.iter().filter(|action| !action.id.is_empty()).map(|action| {
        let kind = ControlKind::Button { detail: String::new(), primary: true, secondary: false, selected: None };
        item(&action.id, kind, keys_usable, TargetKind::Action, action.index)
    });
    let values = entry.values.iter().filter_map(|value| {
        let label = variable_name(&value.variable);
        let step = value.integer.then_some(1.);
        let current = value.value?;
        let kind = match (value.min, value.max) {
            (Some(min), Some(max)) => ControlKind::Slider { value: current, min: min.min(max), max: min.max(max), step },
            (min, max) => ControlKind::Number { value: current, min, max, step },
        };
        (!label.is_empty()).then(|| item(label, kind, usable, TargetKind::Value, value.index))
    });
    keys.chain(actions).chain(values).collect()
}

/// `title` gives a Mod's name. `hidden` greys out everything because hidden Mods take no input.
pub fn organize(
    list: &super::control_pipe::ControlListReply,
    hidden: bool,
    title: impl Fn(&EffModControls) -> String,
) -> Vec<ControlGroup> {
    list.mods
        .iter()
        .map(|entry| ControlGroup {
            id: format!("eff:{}", entry.index),
            title: title(entry),
            items: items(entry, list.generation, hidden),
        })
        .filter(|group| !group.items.is_empty())
        .collect()
}
