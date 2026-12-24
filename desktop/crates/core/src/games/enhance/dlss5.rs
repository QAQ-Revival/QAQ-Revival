//! What can be set on DLSS 5, for the settings page, the overlay and the files the game reads.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dlss5Parameter {
    Strength,
    Colour,
    Scale,
    Style,
    Preset,
    Intensity,
    Structure,
    Tone,
    Skin,
    AutoMask,
    Guard,
    Exposure,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParameterKind {
    Range { min: f64, max: f64, step: f64 },
    Choices(&'static [f64]),
    /// 0 or 1.
    Toggle,
}

#[derive(Clone, Copy, Debug)]
pub struct ParameterInfo {
    pub parameter: Dlss5Parameter,
    /// The name in translation keys, `settings.enhance.parameters.<name>.title`.
    pub name: &'static str,
    /// The name OptiScaler gives the value.
    pub ini: &'static str,
    pub kind: ParameterKind,
    pub fallback: f64,
    /// Shown as a percentage.
    pub percent: bool,
    /// Shown without opening the rest.
    pub basic: bool,
    /// Text keys of the first choices; a choice without one shows its number.
    pub named: &'static [&'static str],
    /// A value outside the range that means "take it from the structure strength".
    pub follow: Option<f64>,
}

const STRENGTH: ParameterKind = ParameterKind::Range { min: 0., max: 2., step: 0.05 };

const fn parameter(
    parameter: Dlss5Parameter,
    name: &'static str,
    ini: &'static str,
    kind: ParameterKind,
    fallback: f64,
) -> ParameterInfo {
    ParameterInfo { parameter, name, ini, kind, fallback, percent: false, basic: false, named: &[], follow: None }
}

/// In the order pages show them.
pub const PARAMETERS: [ParameterInfo; 12] = {
    use Dlss5Parameter::*;
    use ParameterKind::*;
    [
        ParameterInfo { percent: true, basic: true, ..parameter(Strength, "strength", "TransferStrength", STRENGTH, 1.) },
        ParameterInfo { percent: true, basic: true, ..parameter(Colour, "colour", "ColourStrength", STRENGTH, 1.) },
        ParameterInfo {
            percent: true,
            basic: true,
            ..parameter(Scale, "scale", "WorkingScale", Choices(&[0.5, 0.67, 0.75, 1., 1.5]), 0.5)
        },
        ParameterInfo {
            basic: true,
            named: &["standard", "natural", "cinematic"],
            ..parameter(Style, "style", "Style", Choices(&[0., 1., 2.]), 0.)
        },
        ParameterInfo { named: &["automatic"], ..parameter(Preset, "preset", "Preset", Choices(&[0., 1., 2., 3.]), 0.) },
        ParameterInfo { percent: true, ..parameter(Intensity, "intensity", "Intensity", STRENGTH, 1.) },
        ParameterInfo { percent: true, ..parameter(Structure, "structure", "LocalStructure", STRENGTH, 1.) },
        ParameterInfo { percent: true, ..parameter(Tone, "tone", "LocalTone", STRENGTH, 1.) },
        ParameterInfo { percent: true, follow: Some(-1.), ..parameter(Skin, "skin", "SkinStructure", STRENGTH, -1.) },
        parameter(AutoMask, "autoMask", "AutoMask", Toggle, 1.),
        parameter(Guard, "guard", "MaxRatio", Range { min: 1., max: 8., step: 0.5 }, 2.),
        parameter(Exposure, "exposure", "WhitePointTrim", Range { min: 0.25, max: 4., step: 0.05 }, 1.),
    ]
};

impl Dlss5Parameter {
    pub fn info(self) -> &'static ParameterInfo {
        &PARAMETERS[self as usize]
    }
}

impl ParameterInfo {
    pub fn accepts(&self, value: f64) -> bool {
        match self.kind {
            ParameterKind::Toggle => value == 0. || value == 1.,
            ParameterKind::Choices(choices) => choices.contains(&value),
            ParameterKind::Range { min, max, .. } => self.follow == Some(value) || (min..=max).contains(&value),
        }
    }
}

/// One value per parameter. A toggle is 0 or 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dlss5Values([f64; PARAMETERS.len()]);

impl Default for Dlss5Values {
    fn default() -> Self {
        Self(PARAMETERS.map(|info| info.fallback))
    }
}

impl Dlss5Values {
    pub fn get(&self, parameter: Dlss5Parameter) -> f64 {
        self.0[parameter as usize]
    }
    pub fn on(&self, parameter: Dlss5Parameter) -> bool {
        self.get(parameter) != 0.
    }
    pub fn set(&mut self, parameter: Dlss5Parameter, value: f64) {
        self.0[parameter as usize] = value;
    }
}

/// The in-game switch: a Windows virtual key and the keys held with it. Key 0 is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dlss5Hotkey {
    pub key: u32,
    #[serde(default)]
    pub modifiers: u32,
}

pub const CTRL: u32 = 1;
pub const ALT: u32 = 2;
pub const SHIFT: u32 = 4;

impl Default for Dlss5Hotkey {
    fn default() -> Self {
        Self { key: 0x75, modifiers: CTRL }
    }
}

const NAMED: [(u32, &str); 13] = [
    (0x2d, "Insert"),
    (0x2e, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "Page Up"),
    (0x22, "Page Down"),
    (0x13, "Pause"),
    (0x91, "Scroll Lock"),
    (0x6b, "Num +"),
    (0x6d, "Num -"),
    (0x6a, "Num *"),
    (0x6f, "Num /"),
    (0x6e, "Num ."),
];

/// A letter or digit alone would fire while playing or typing, so those need a held key.
fn needs_modifier(key: u32) -> bool {
    matches!(key, 0x30..=0x39 | 0x41..=0x5a)
}

fn key_name(key: u32) -> Option<String> {
    match key {
        0x70..=0x87 => Some(format!("F{}", key - 0x6f)),
        0x30..=0x39 | 0x41..=0x5a => char::from_u32(key).map(String::from),
        0x60..=0x69 => Some(format!("Num {}", key - 0x60)),
        _ => NAMED.iter().find(|item| item.0 == key).map(|item| item.1.to_owned()),
    }
}

impl Dlss5Hotkey {
    pub const NONE: Self = Self { key: 0, modifiers: 0 };

    pub fn is_valid(self) -> bool {
        self.key == 0
            || self.modifiers <= 7
                && key_name(self.key).is_some()
                && (!needs_modifier(self.key) || self.modifiers & (CTRL | ALT) != 0)
    }

    /// The hotkey a key press while recording stands for, nothing for a key that cannot be one.
    pub fn from_press(key: u32, ctrl: bool, alt: bool, shift: bool) -> Option<Self> {
        let modifiers = [(ctrl, CTRL), (alt, ALT), (shift, SHIFT)];
        let modifiers = modifiers.into_iter().filter(|item| item.0).map(|item| item.1).sum();
        Some(Self { key, modifiers }).filter(|hotkey| hotkey.key != 0 && hotkey.is_valid())
    }

    /// `Ctrl + F6`, empty without a key.
    pub fn label(self) -> String {
        if self.key == 0 {
            return String::new();
        }
        [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")]
            .into_iter()
            .filter(|item| self.modifiers & item.0 != 0)
            .map(|item| item.1.to_owned())
            .chain(key_name(self.key))
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_in_the_order_of_the_names() {
        for (index, info) in PARAMETERS.iter().enumerate() {
            assert_eq!(info.parameter as usize, index);
            assert!(info.accepts(info.fallback), "{}", info.name);
            assert_eq!(serde_json::to_value(info.parameter).unwrap(), info.name);
        }
        assert!(!Dlss5Parameter::Skin.info().accepts(-0.5));
        assert!(!Dlss5Parameter::Scale.info().accepts(2.));
    }

    #[test]
    fn shortcuts_for_the_game_name_a_real_key() {
        let press = |key, ctrl, alt, shift| Dlss5Hotkey::from_press(key, ctrl, alt, shift).map(Dlss5Hotkey::label);
        assert_eq!(press(0x75, true, false, false).as_deref(), Some("Ctrl + F6"));
        assert_eq!(press(u32::from(b'G'), false, true, true).as_deref(), Some("Alt + Shift + G"));
        assert_eq!(press(0x65, false, false, false).as_deref(), Some("Num 5"));
        // A bare letter, Shift with a letter, Escape, a held key alone, Enter.
        for (key, shift) in [(u32::from(b'G'), false), (u32::from(b'G'), true), (0x1b, false), (0x11, false), (0x0d, false)] {
            assert_eq!(press(key, false, false, shift), None, "{key:#x}");
        }
        assert!(Dlss5Hotkey::NONE.is_valid() && !Dlss5Hotkey { key: 0x1b, modifiers: 1 }.is_valid());
    }
}
