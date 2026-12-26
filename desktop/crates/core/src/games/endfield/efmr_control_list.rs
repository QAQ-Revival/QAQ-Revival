//! EFMR's `list` reply as controls of the in-game window: the script keys and native menus of each Mod,
//! with a name a player can recognise. A control without one, or one that cannot be used from outside
//! the game, is left out.

use super::controls::{
    ControlGroup, ControlItem, ControlKind, ControlSource, ControlTarget, KeyTrigger, TargetKind,
};
use crate::{prelude::*, support::js};

/// A `[Key…]` section of a loaded script.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptKey {
    pub index: u32,
    /// The file's namespace, or its path below the runtime's folder in lower case.
    pub scope: String,
    pub section: String,
    #[serde(rename = "type")]
    pub trigger: KeyTrigger,
    pub keys: Vec<String>,
    pub back: Vec<String>,
    pub steps: Option<u32>,
    pub current: Option<u32>,
    pub on: bool,
    /// The place of its file in the snapshot's list.
    pub file: Option<usize>,
}

/// An assignment a button makes.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuWrite {
    pub variable: String,
    /// `set`, `cycle`, `copy` or `other`.
    pub kind: String,
    pub operand: Option<f64>,
    pub value: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuAction {
    pub writes: Vec<MenuWrite>,
    /// It calls a command list.
    pub run: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuControl {
    pub id: u32,
    /// `button` or `slider`.
    pub kind: String,
    pub image: Option<String>,
    pub enabled: bool,
    pub primary: Option<MenuAction>,
    pub secondary: Option<MenuAction>,
    pub variable: Option<String>,
    pub value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MenuControls {
    pub index: u32,
    pub scope: String,
    pub section: String,
    pub active: bool,
    pub open: bool,
    pub controls: Vec<MenuControl>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AnimationTrack {
    pub index: u32,
    pub source: String,
    pub name: String,
    pub group: String,
    pub active: bool,
    pub paused: bool,
    pub speed: f64,
}

/// The Mod a script belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptGroup {
    pub id: String,
    /// The character and the Mod in lower case. Nothing for a script with a namespace of its own.
    pub folders: Option<Vec<String>>,
}

fn parts(path: &str) -> Vec<&str> {
    path.split('\\').filter(|part| !part.is_empty()).collect()
}

/// `$\mods\a\b.ini\coat` is `coat`.
fn variable_name(variable: &str) -> &str {
    let last = parts(variable).last().copied().unwrap_or_default();
    last.strip_prefix('$').unwrap_or(last)
}

/// `resource\panel\outfit` and `resourceoutfit` are `outfit`.
fn image_name(image: &str) -> &str {
    let last = parts(image).last().copied().unwrap_or_default();
    last.strip_prefix("resource").unwrap_or(last)
}

fn without_prefix<'a>(section: &'a str, prefix: &str) -> &'a str {
    section.strip_prefix(prefix).filter(|rest| !rest.is_empty()).unwrap_or(section)
}

/// Scripts below the Mods folder belong to the folders down to their Mod's, `depth(levels)` of them, and
/// those with a namespace to the namespace. Other files are the runtime's own library and have no group.
pub fn group_of(scope: &str, depth: impl Fn(&[&str]) -> usize) -> Option<ScriptGroup> {
    let parts = parts(scope);
    if !parts.last()?.ends_with(".ini") {
        return Some(ScriptGroup { id: parts.join("\\"), folders: None });
    }
    if parts[0] != "mods" || parts.len() < 3 {
        return None;
    }
    let folders: Vec<String> = parts[1..parts.len() - 1].iter().take(depth(&parts[1..])).map(|part| (*part).to_owned()).collect();
    Some(ScriptGroup { id: format!("mods\\{}", folders.join("\\")), folders: Some(folders) })
}

impl MenuAction {
    /// Turning pages and closing the menu does nothing outside of it.
    fn is_useful(&self) -> bool {
        !self.writes.is_empty() || self.run
    }

    fn is_selected(&self) -> Option<bool> {
        let mut fixed = self.writes.iter().filter(|write| write.kind == "set").peekable();
        fixed.peek()?;
        Some(fixed.all(|write| write.value == write.operand))
    }
}

fn key_item(key: &ScriptKey) -> Option<(String, ControlKind)> {
    // A key without a chord is not one the player knows.
    if key.trigger == KeyTrigger::Hold || key.keys.is_empty() {
        return None;
    }
    let kind = ControlKind::Key {
        chords: key.keys.clone(),
        trigger: key.trigger,
        steps: key.steps,
        current: key.current,
        on: Some(key.on),
        back: key.trigger == KeyTrigger::Cycle,
    };
    Some((without_prefix(&key.section, "key").to_owned(), kind))
}

fn button_item(control: &MenuControl) -> Option<(String, ControlKind)> {
    let primary = control.primary.as_ref().filter(|action| action.is_useful());
    let secondary = control.secondary.as_ref().filter(|action| action.is_useful());
    let action = primary.or(secondary)?;
    let mut label = control.image.as_deref().map(image_name).unwrap_or_default();
    let mut detail = String::new();
    if label.is_empty()
        && let Some(write) = action.writes.first().filter(|write| !write.variable.is_empty())
    {
        label = variable_name(&write.variable);
        if let ("set", Some(operand)) = (write.kind.as_str(), write.operand) {
            detail = format!("= {}", js::number(operand));
        }
    }
    let kind = ControlKind::Button {
        detail,
        primary: primary.is_some(),
        secondary: secondary.is_some(),
        selected: primary.and_then(MenuAction::is_selected),
    };
    (!label.is_empty()).then(|| (label.to_owned(), kind))
}

fn slider_item(control: &MenuControl) -> Option<(String, ControlKind)> {
    let variable = control.variable.as_deref().map(variable_name).filter(|name| !name.is_empty());
    let label = variable.or(control.image.as_deref().map(image_name)).filter(|name| !name.is_empty())?;
    let (min, max) = (control.min?, control.max?);
    Some((label.to_owned(), ControlKind::Slider { value: control.value?, min: min.min(max), max: min.max(max), step: None }))
}

/// `depth` is how many levels a path in the library has down to its Mod and `title` gives a group's
/// name. `hidden` greys out everything because hidden Mods take no input.
pub fn organize(
    list: &super::control_pipe::ControlListReply,
    hidden: bool,
    depth: impl Fn(&[&str]) -> usize,
    title: impl Fn(&ScriptGroup) -> String,
) -> Vec<ControlGroup> {
    let mut groups: Vec<ControlGroup> = Vec::new();
    let mut add = |scope: &str, named: Option<(String, ControlKind)>, enabled: bool, menu: Option<String>, target, indices| {
        let (Some((label, kind)), Some(group)) = (named, group_of(scope, &depth)) else { return };
        let target = ControlTarget { source: ControlSource::Efmr, generation: list.generation, kind: target, indices };
        let item = ControlItem { label, kind, enabled: enabled && !hidden, menu, target };
        match groups.iter_mut().find(|known| known.id == group.id) {
            Some(known) => known.items.push(item),
            None => groups.push(ControlGroup { title: title(&group), id: group.id, items: vec![item] }),
        }
    };
    for track in &list.animations {
        // Native entries and legacy scripts share the same folder grouping.
        let mut source = track.source.replace('/', "\\").to_lowercase();
        if source.ends_with(".efvk") || source.ends_with(".vkini") {
            source.truncate(source.rfind('.').unwrap_or(source.len()));
            source.push_str(".ini");
        }
        let kind = ControlKind::Animation {
            active: track.active,
            paused: track.paused,
            speed: track.speed,
            group: track.group.clone(),
        };
        add(&source, Some((track.name.clone(), kind)), true, None, TargetKind::Animation, vec![track.index]);
    }
    for key in list.keys.iter().flatten() {
        add(&key.scope, key_item(key), true, None, TargetKind::Key, vec![key.index]);
    }
    for menu in &list.menus {
        let name = without_prefix(&menu.section, "nativemenu").to_owned();
        for control in &menu.controls {
            let (named, target) = match control.kind.as_str() {
                "button" => (button_item(control), TargetKind::Button),
                "slider" => (slider_item(control), TargetKind::Slider),
                _ => continue,
            };
            let enabled = menu.active && control.enabled;
            add(&menu.scope, named, enabled, Some(name.clone()), target, vec![menu.index, control.id]);
        }
    }
    groups
}
