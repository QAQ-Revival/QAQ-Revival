//! EFMR's free camera, `efmr-camera.ini`: flight and the global field of view, and in later runtimes
//! depth of field and keyframes. Without the file the runtime leaves all of it off.
//!
//! Keys the page does not show, such as other speeds, and comments stay as written. The rules follow
//! `native/efmr/src/game/camera_settings.cpp`.

use std::{collections::BTreeMap, fmt};

use super::{
    efmr_camera_pad::{CameraPad, PadField},
    runtime_version::{Version, at_least},
    settings_file::{self, Contents, Document, Extent},
};
use crate::{
    install::mi_forks::{Replacement, write_atomic},
    prelude::*,
    support::js,
};

const FILE: &str = "efmr-camera.ini";
const SECTION: &str = "[camera]";
/// The keys offered for the two actions that turn the camera on.
const SWITCH_KEYS: &[&str] = &["off", "f6", "f7", "f8", "f9"];

/// Settings that a runtime reads from some version on. A key it does not know makes the whole file
/// invalid there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CameraFeature {
    /// Depth of field.
    Dof,
    /// Keyframes.
    Path,
    Pad,
    /// The dolly zoom between keyframes.
    Dolly,
}

impl CameraFeature {
    pub const ALL: [Self; 4] = [Self::Dof, Self::Path, Self::Pad, Self::Dolly];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Dof => "dof",
            Self::Path => "path",
            Self::Pad => "pad",
            Self::Dolly => "dolly",
        }
    }

    const fn since(self) -> Version {
        match self {
            Self::Dof => [1, 1, 0, 254],
            Self::Path => [1, 1, 0, 255],
            Self::Pad => [1, 1, 0, 261],
            Self::Dolly => [1, 1, 0, 262],
        }
    }

    /// The switch without which its actions have no keys.
    const fn switch(self) -> Option<CameraField> {
        match self {
            Self::Dof => Some(CameraField::Dof),
            Self::Path => Some(CameraField::Path),
            _ => None,
        }
    }
}

/// What a key of the keyboard does. No two actions can share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraAction {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
    RollLeft,
    RollRight,
    Fast,
    Reset,
    Hold,
    Toggle,
    FocusCloser,
    FocusFarther,
    BlurLess,
    BlurMore,
    PathAdd,
    PathPlay,
    PathClear,
}

impl CameraAction {
    pub const ALL: [Self; 19] = [
        Self::Forward,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Up,
        Self::Down,
        Self::RollLeft,
        Self::RollRight,
        Self::Fast,
        Self::Reset,
        Self::Hold,
        Self::Toggle,
        Self::FocusCloser,
        Self::FocusFarther,
        Self::BlurLess,
        Self::BlurMore,
        Self::PathAdd,
        Self::PathPlay,
        Self::PathClear,
    ];

    /// The name in the file, and of its text below `settings.efmrKeys.camera`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Back => "back",
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
            Self::RollLeft => "roll_left",
            Self::RollRight => "roll_right",
            Self::Fast => "fast",
            Self::Reset => "reset",
            Self::Hold => "hold",
            Self::Toggle => "toggle",
            Self::FocusCloser => "focus_closer",
            Self::FocusFarther => "focus_farther",
            Self::BlurLess => "blur_less",
            Self::BlurMore => "blur_more",
            Self::PathAdd => "path_add",
            Self::PathPlay => "path_play",
            Self::PathClear => "path_clear",
        }
    }

    pub const fn default_key(self) -> &'static str {
        match self {
            Self::Forward => "w",
            Self::Back => "s",
            Self::Left => "a",
            Self::Right => "d",
            Self::Up => "space",
            Self::Down => "control",
            Self::RollLeft => "q",
            Self::RollRight => "e",
            Self::Fast => "shift",
            Self::Reset => "home",
            Self::Hold => "f6",
            Self::Toggle => "off",
            Self::FocusCloser => "prior",
            Self::FocusFarther => "next",
            Self::BlurLess => "subtract",
            Self::BlurMore => "add",
            Self::PathAdd => "insert",
            Self::PathPlay => "end",
            Self::PathClear => "delete",
        }
    }

    /// The group that must be on for the action to have its key.
    pub const fn feature(self) -> Option<CameraFeature> {
        match self {
            Self::FocusCloser | Self::FocusFarther | Self::BlurLess | Self::BlurMore => Some(CameraFeature::Dof),
            Self::PathAdd | Self::PathPlay | Self::PathClear => Some(CameraFeature::Path),
            _ => None,
        }
    }

    /// The only keys offered for the actions that turn the camera on. The others take any key.
    pub const fn choices(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Hold | Self::Toggle => Some(SWITCH_KEYS),
            _ => None,
        }
    }

    /// Whether scripts and shortcuts on the same key take it. Movement keys respond beside them.
    pub(super) const fn gives_way(self) -> bool {
        self.feature().is_some() || self.choices().is_some()
    }
}

impl fmt::Display for CameraAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// An entry of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CameraField {
    Enabled,
    Action(CameraAction),
    PadToggle,
    Follow,
    /// `off` for the game's own, or degrees.
    Fov,
    MoveSpeed,
    MouseTurn,
    Dof,
    /// `auto` or metres.
    DofFocus,
    DofNear,
    DofFar,
    DofBand,
    Path,
    PathSegment,
    PathLoop,
    PathEase,
    Pad(PadField),
    /// `normal` or `dolly_zoom`.
    PathMode,
    PathSubjectDistance,
    PathTargetFov,
}

/// The entries of a file without the groups, in the order of a new one.
const BASE: [CameraField; 8] = [
    CameraField::Enabled,
    CameraField::Action(CameraAction::Toggle),
    CameraField::PadToggle,
    CameraField::Action(CameraAction::Hold),
    CameraField::Follow,
    CameraField::Fov,
    CameraField::MoveSpeed,
    CameraField::MouseTurn,
];
const OF_GROUPS: [CameraField; 12] = [
    CameraField::Dof,
    CameraField::DofFocus,
    CameraField::DofNear,
    CameraField::DofFar,
    CameraField::DofBand,
    CameraField::Path,
    CameraField::PathSegment,
    CameraField::PathLoop,
    CameraField::PathEase,
    CameraField::PathMode,
    CameraField::PathSubjectDistance,
    CameraField::PathTargetFov,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CameraValue {
    Number(f64),
    /// A key, `on`, `off` or the like.
    Word(String),
}

impl From<f64> for CameraValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<bool> for CameraValue {
    fn from(on: bool) -> Self {
        Self::Word(if on { "on" } else { "off" }.into())
    }
}

impl From<&str> for CameraValue {
    fn from(word: &str) -> Self {
        Self::Word(word.into())
    }
}

impl CameraValue {
    /// As the file writes it.
    fn text(&self) -> String {
        match self {
            Self::Number(number) => js::number((number * 1000.).round() / 1000.),
            Self::Word(word) => word.clone(),
        }
    }

    /// The number, when it is above `low` and at most `high`.
    fn within(&self, low: f64, high: f64) -> Option<Self> {
        let number = match self {
            Self::Number(number) => *number,
            Self::Word(word) => {
                let decimal = word.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.');
                word.parse().ok().filter(|_| decimal)?
            }
        };
        (number > low && number <= high).then_some(Self::Number(number))
    }

    fn at_least(&self, low: f64, high: f64) -> Option<Self> {
        self.within(0., high).filter(|value| matches!(value, Self::Number(number) if *number >= low))
    }

    fn one_of(&self, words: &[&str]) -> Option<Self> {
        matches!(self, Self::Word(word) if words.contains(&word.as_str())).then(|| self.clone())
    }
}

impl CameraField {
    fn all() -> impl Iterator<Item = Self> {
        let switches = |action: &CameraAction| action.choices().is_some();
        BASE.into_iter()
            .chain(OF_GROUPS)
            .chain(PadField::ALL.map(Self::Pad))
            .chain(CameraAction::ALL.into_iter().filter(move |action| !switches(action)).map(Self::Action))
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().find(|field| field.name() == name)
    }

    /// The name in the file, and of its text below `settings.efmr.camera`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Action(action) => action.name(),
            Self::PadToggle => "pad_toggle",
            Self::Follow => "follow",
            Self::Fov => "fov",
            Self::MoveSpeed => "move_speed",
            Self::MouseTurn => "mouse_turn",
            Self::Dof => "dof",
            Self::DofFocus => "dof_focus",
            Self::DofNear => "dof_near",
            Self::DofFar => "dof_far",
            Self::DofBand => "dof_band",
            Self::Path => "path",
            Self::PathSegment => "path_segment",
            Self::PathLoop => "path_loop",
            Self::PathEase => "path_ease",
            Self::Pad(field) => field.name(),
            Self::PathMode => "path_mode",
            Self::PathSubjectDistance => "path_subject_distance",
            Self::PathTargetFov => "path_target_fov",
        }
    }

    pub const fn feature(self) -> Option<CameraFeature> {
        match self {
            Self::Action(action) => action.feature(),
            Self::Dof | Self::DofFocus | Self::DofNear | Self::DofFar | Self::DofBand => Some(CameraFeature::Dof),
            Self::Path | Self::PathSegment | Self::PathLoop | Self::PathEase => Some(CameraFeature::Path),
            Self::Pad(_) => Some(CameraFeature::Pad),
            Self::PathMode | Self::PathSubjectDistance | Self::PathTargetFov => Some(CameraFeature::Dolly),
            _ => None,
        }
    }

    fn is_read_by(self, version: Option<&str>) -> bool {
        self.feature().is_none_or(|feature| at_least(version, feature.since()))
    }

    /// The runtime's value for an entry a file leaves out.
    fn default_value(self) -> CameraValue {
        match self {
            Self::Enabled | Self::PadToggle | Self::PathEase => true.into(),
            Self::Follow | Self::Fov | Self::Dof | Self::Path | Self::PathLoop => false.into(),
            Self::Action(action) => action.default_key().into(),
            Self::Pad(field) => field.default_value().into(),
            Self::MoveSpeed | Self::PathSegment => 3.0.into(),
            Self::MouseTurn => 0.1.into(),
            Self::DofFocus => "auto".into(),
            Self::DofNear => 0.0.into(),
            Self::DofFar => 4.0.into(),
            Self::DofBand => 0.25.into(),
            Self::PathMode => "normal".into(),
            Self::PathSubjectDistance => 5.0.into(),
            Self::PathTargetFov => 35.0.into(),
        }
    }

    /// An action that takes any key. The names of keys depend on the keyboard layout, so one that is in
    /// the file is taken as written and left to the runtime.
    fn free_action(self) -> Option<CameraAction> {
        match self {
            Self::Action(action) if action.choices().is_none() => Some(action),
            _ => None,
        }
    }

    /// The value as the runtime reads it, or nothing when it would refuse it.
    fn parse(self, value: &CameraValue) -> Option<CameraValue> {
        const SWITCH: [&str; 2] = ["on", "off"];
        match self {
            Self::Enabled | Self::PadToggle | Self::Follow | Self::Dof | Self::Path | Self::PathLoop | Self::PathEase => {
                value.one_of(&SWITCH)
            }
            Self::Action(_) => match value {
                CameraValue::Word(word) if !word.is_empty() && !word.contains(char::is_whitespace) => {
                    Some(key_name(word).into())
                }
                _ => None,
            },
            Self::Fov => value.one_of(&["off"]).or_else(|| value.within(10., 150.)),
            Self::MoveSpeed => value.within(0., 1000.),
            Self::MouseTurn => value.within(0., 10.),
            Self::DofFocus => value.one_of(&["auto"]).or_else(|| value.at_least(0.1, 1000.)),
            // Zero counts here.
            Self::DofNear | Self::DofFar => match value {
                CameraValue::Number(0.) => Some(0.0.into()),
                CameraValue::Word(word) if word == "0" => Some(0.0.into()),
                value => value.within(0., 10.),
            },
            Self::DofBand => value.within(0., 1.),
            Self::PathSegment => value.at_least(0.2, 60.),
            Self::PathMode => value.one_of(&["normal", "dolly_zoom"]),
            Self::PathSubjectDistance => value.at_least(0.1, 1000.),
            Self::PathTargetFov => value.at_least(1., 150.),
            Self::Pad(field) => match value {
                CameraValue::Word(word) if field.accepts(word) => Some(value.clone()),
                _ => None,
            },
        }
    }
}

impl fmt::Display for CameraField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl Serialize for CameraField {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for CameraField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown camera setting {name}")))
    }
}

fn key_name(key: &str) -> &str {
    key.strip_prefix("vk_").unwrap_or(key)
}

/// Keys the runtime takes for an action, `native/efmr/src/script/virtual_key.cpp`. F10 is left out
/// because it reloads. Other characters of the keyboard layout are left to those who edit the file.
fn is_accepted_key(key: &str) -> bool {
    const NAMED: &[&str] = &[
        "add", "subtract", "multiply", "divide", "decimal", "up", "down", "left", "right", "prior", "next", "home",
        "end", "insert", "delete", "space", "return", "back", "tab", "escape", "shift", "control", "alt", "oem_2",
        "oem_5", "lbutton", "rbutton", "mbutton", "xbutton1", "xbutton2",
    ];
    let numbered = |prefix: &str, last: u32| (0..=last).any(|number| key == format!("{prefix}{number}"));
    let letter = key.len() == 1 && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    letter || NAMED.contains(&key) || numbered("numpad", 9) || numbered("f", 24) && key != "f0" && key != "f10"
}

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.efmr.{key}")))
}

struct Current {
    values: BTreeMap<CameraField, CameraValue>,
    /// The keys the file gives to actions.
    bound: BTreeMap<CameraAction, String>,
    /// Nothing while the file is missing.
    document: Option<Document>,
}

type Values = BTreeMap<CameraField, CameraValue>;
type Bound = BTreeMap<CameraAction, String>;

fn pad_of(values: &Values) -> Option<CameraPad> {
    CameraPad::new(|field| values.get(&CameraField::Pad(field)).map(CameraValue::text))
}

/// Nothing when the shown entries or the layout of the file cannot be read back.
fn read(root: &Path) -> Option<Current> {
    let mut values: Values =
        CameraField::all().filter(|field| field.free_action().is_none()).map(|field| (field, field.default_value())).collect();
    let lines = match settings_file::read(&root.join(FILE)) {
        Contents::Missing => {
            values.insert(CameraField::Enabled, false.into());
            // Turning the camera on writes a key for it, or only a gamepad could.
            values.insert(CameraField::Action(CameraAction::Toggle), "f7".into());
            return Some(Current { values, bound: Bound::new(), document: None });
        }
        Contents::Unusable => return None,
        Contents::Lines(lines) => lines,
    };
    let mut document = Document::default();
    let mut bound = Bound::new();
    for entry in settings_file::entries(&lines, SECTION)? {
        let Some(field) = CameraField::from_name(entry.name) else {
            if entry.name.to_lowercase().starts_with("pad_") {
                return None;
            }
            continue;
        };
        if let CameraField::Action(action) = field {
            bound.insert(action, key_name(entry.value).to_owned());
        }
        if field.free_action().is_none() {
            values.insert(field, field.parse(&entry.value.into())?);
        }
        // The runtime refuses a file that names an entry twice.
        if document.positions.insert(entry.name.to_owned(), entry.line).is_some() {
            return None;
        }
    }
    document.lines = lines;
    pad_of(&values)?;
    Some(Current { values, bound, document: Some(document) })
}

fn is_on(values: &Values, field: CameraField) -> bool {
    values.get(&field) == Some(&true.into())
}

/// The keys of the actions that have one. Those of a group count only while it is on.
fn bindings(values: &Values, bound: &Bound) -> Bound {
    let keyed = |action: &CameraAction| {
        action.feature().and_then(CameraFeature::switch).is_none_or(|switch| is_on(values, switch))
    };
    let key = |action: CameraAction| match action.choices() {
        Some(_) => values.get(&CameraField::Action(action)).map(CameraValue::text).unwrap_or_default(),
        None => bound.get(&action).cloned().unwrap_or_else(|| action.default_key().to_owned()),
    };
    CameraAction::ALL.into_iter().filter(keyed).map(|action| (action, key(action))).collect()
}

/// Why a group cannot be turned on: the first of its keys that another action has.
fn feature_conflict(feature: CameraFeature, values: &Values, bound: &Bound) -> Option<String> {
    const LABELS: [(&str, &str); 7] = [
        ("prior", "Page Up"),
        ("next", "Page Down"),
        ("subtract", "Num -"),
        ("add", "Num +"),
        ("insert", "Insert"),
        ("end", "End"),
        ("delete", "Delete"),
    ];
    let mut values = values.clone();
    values.insert(feature.switch()?, true.into());
    let keys = bindings(&values, bound);
    let own = keys.iter().filter(|(action, key)| action.feature() == Some(feature) && *key != "off");
    own.into_iter().find_map(|(action, key)| {
        let (other, _) = keys.iter().find(|(other, taken)| *other != action && *taken == key)?;
        let label = LABELS.iter().find(|label| label.0 == key).map_or_else(|| key.to_uppercase(), |label| label.1.to_owned());
        Some(t!(
            "backend.efmr.cameraFeatureKeyTaken",
            feature = t!(format!("backend.efmr.cameraFeatures.{}", feature.name())),
            key = label,
            action = action,
            other = other,
        ))
    })
}

/// On a new installation the camera is available from the keyboard and gamepad.
pub(super) fn initial_settings() -> Replacement {
    let entries = BASE.map(|field| {
        let value = match field {
            CameraField::Action(CameraAction::Toggle) => "f7".into(),
            CameraField::MoveSpeed => "10".into(),
            _ => field.default_value().text(),
        };
        (field.name(), value)
    });
    Replacement::write(FILE, settings_file::new_text(SECTION, entries).into_bytes())
}

/// The camera as the installed runtime reads it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraSettings {
    /// The file holds something the manager does not know. There are no values and none can be written.
    pub read_only: bool,
    /// Without the file only `Enabled` can be changed.
    pub exists: bool,
    values: Values,
    /// The groups the runtime reads, with why one that is off cannot be turned on.
    features: BTreeMap<CameraFeature, Option<String>>,
}

impl CameraSettings {
    /// Nothing for an entry of a newer runtime.
    pub fn get(&self, field: CameraField) -> Option<&CameraValue> {
        self.values.get(&field)
    }
    pub fn is_on(&self, field: CameraField) -> bool {
        is_on(&self.values, field)
    }
    /// The value of an entry that is a number now, not `off` or `auto`.
    pub fn number(&self, field: CameraField) -> Option<f64> {
        match self.get(field) {
            Some(CameraValue::Number(number)) => Some(*number),
            _ => None,
        }
    }
    pub fn word(&self, field: CameraField) -> Option<&str> {
        match self.get(field) {
            Some(CameraValue::Word(word)) => Some(word),
            _ => None,
        }
    }
    pub fn has(&self, feature: CameraFeature) -> bool {
        self.features.contains_key(&feature)
    }
    /// Why a group cannot be turned on.
    pub fn blocked(&self, feature: CameraFeature) -> Option<&str> {
        self.features.get(&feature)?.as_deref()
    }
}

pub fn camera_settings(root: &Path, version: Option<&str>) -> CameraSettings {
    let Some(Current { mut values, bound, document }) = read(root) else {
        return CameraSettings { read_only: true, ..Default::default() };
    };
    let features = CameraFeature::ALL.into_iter().filter(|feature| at_least(version, feature.since())).map(|feature| {
        let off = feature.switch().is_some_and(|switch| !is_on(&values, switch));
        (feature, off.then(|| feature_conflict(feature, &values, &bound)).flatten())
    });
    let features = features.collect();
    values.retain(|field, _| field.is_read_by(version));
    CameraSettings { read_only: false, exists: document.is_some(), values, features }
}

/// The key of an action, and whether its group is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CameraKey {
    pub key: String,
    pub active: bool,
}

/// The camera as the page of all keys needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CameraKeys {
    pub read_only: bool,
    pub exists: bool,
    pub enabled: bool,
    pub pad_toggle: bool,
    /// The actions the runtime knows.
    pub actions: BTreeMap<CameraAction, CameraKey>,
    /// Nothing for a runtime whose gamepad bindings are fixed.
    pub pad: Option<CameraPad>,
}

pub(super) fn camera_keys(root: &Path, version: Option<&str>) -> CameraKeys {
    let Some(Current { values, bound, document }) = read(root) else {
        return CameraKeys { read_only: true, ..Default::default() };
    };
    let key = |action: CameraAction| {
        let key = match action.choices() {
            Some(_) => values.get(&CameraField::Action(action)).map(CameraValue::text).unwrap_or_default(),
            None => bound.get(&action).cloned().unwrap_or_else(|| action.default_key().to_owned()),
        };
        let switch = action.feature().and_then(CameraFeature::switch);
        CameraKey { key, active: switch.is_none_or(|switch| is_on(&values, switch)) }
    };
    let known = |action: &CameraAction| CameraField::Action(*action).is_read_by(version);
    CameraKeys {
        read_only: false,
        exists: document.is_some(),
        enabled: is_on(&values, CameraField::Enabled),
        pad_toggle: is_on(&values, CameraField::PadToggle),
        actions: CameraAction::ALL.into_iter().filter(known).map(|action| (action, key(action))).collect(),
        pad: at_least(version, CameraFeature::Pad.since()).then(|| pad_of(&values)).flatten(),
    }
}

/// A change in the form it is written, or nothing when the runtime of this version would refuse it.
fn checked(field: CameraField, value: &CameraValue, version: Option<&str>) -> Option<CameraValue> {
    if !field.is_read_by(version) {
        return None;
    }
    if field.free_action().is_some() {
        let CameraValue::Word(key) = value else { return None };
        let key = key_name(key);
        return (key == "off" || is_accepted_key(key)).then(|| key.into());
    }
    let parsed = field.parse(value)?;
    // What is left of a number once it is written must still be one the runtime takes.
    let written = if let CameraValue::Number(_) = parsed { field.parse(&parsed.text().as_str().into())? } else { parsed };
    let offered = match (field, &written) {
        (CameraField::Action(_), CameraValue::Word(key)) => SWITCH_KEYS.contains(&key.as_str()),
        _ => true,
    };
    offered.then_some(written)
}

/// Writes entries in a single replacement of the file.
pub fn set_camera(root: &Path, changes: &[(CameraField, CameraValue)], version: Option<&str>) -> Result<()> {
    let changes: Option<Vec<_>> =
        changes.iter().map(|(field, value)| Some((*field, checked(*field, value, version)?))).collect();
    let changes = changes.filter(|changes| !changes.is_empty()).ok_or_else(|| failure("invalidValue"))?;
    let Current { mut values, mut bound, document } = read(root).ok_or_else(|| failure("cameraProtected"))?;
    let turned_on = changes.iter().any(|(field, value)| *field == CameraField::Enabled && *value == true.into());
    if document.is_none() && !turned_on {
        // Only turning the camera on makes the file; a missing one already means off.
        let off = changes.iter().all(|(field, _)| *field == CameraField::Enabled);
        return if off { Ok(()) } else { Err(failure("invalidValue")) };
    }
    let current = |values: &Values, bound: &Bound, field: CameraField| match field.free_action() {
        Some(action) => bound.get(&action).cloned().unwrap_or_else(|| action.default_key().into()).as_str().into(),
        None => values.get(&field).cloned().unwrap_or_else(|| field.default_value()),
    };
    let changed: Vec<_> =
        changes.into_iter().filter(|(field, value)| current(&values, &bound, *field) != *value).collect();
    if changed.is_empty() {
        return Ok(());
    }
    for (field, value) in &changed {
        match field.free_action() {
            Some(action) => drop(bound.insert(action, value.text())),
            None => drop(values.insert(*field, value.clone())),
        }
    }
    if pad_of(&values).is_none() {
        return Err(failure("cameraKeyTaken"));
    }
    let keys = bindings(&values, &bound);
    for (field, value) in &changed {
        // The key of a group that is off is not bound, so it takes nothing.
        if let CameraField::Action(action) = field
            && let Some(key) = keys.get(action).filter(|key| *key != "off")
            && keys.iter().any(|(other, taken)| other != action && taken == key)
        {
            return Err(failure("cameraKeyTaken"));
        }
        let feature = [CameraFeature::Dof, CameraFeature::Path].into_iter().find(|feature| feature.switch() == Some(*field));
        if let Some(feature) = feature.filter(|_| *value == true.into())
            && let Some(conflict) = feature_conflict(feature, &values, &bound)
        {
            bail!(conflict);
        }
    }
    let text = if let Some(mut document) = document {
        for (field, value) in &changed {
            document.set(field.name(), &value.text(), Extent::Word);
        }
        document.text()
    } else {
        let added = changed.iter().map(|change| change.0).filter(|field| !BASE.contains(field));
        let entries = BASE.into_iter().chain(added).map(|field| (field.name(), current(&values, &bound, field).text()));
        settings_file::new_text(SECTION, entries)
    };
    if text.len() > settings_file::MAX_BYTES {
        return Err(failure("cameraTooLarge"));
    }
    write_atomic(&root.join(FILE), Some(text.as_bytes())).map_err(|error| {
        warn!("{FILE}: {error:#}");
        failure("cameraWriteFailed")
    })
}

#[cfg(test)]
mod tests;
