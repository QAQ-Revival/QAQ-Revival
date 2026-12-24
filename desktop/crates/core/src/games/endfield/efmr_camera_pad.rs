//! The gamepad bindings of the free camera, the `pad_` keys of `efmr-camera.ini`. Buttons have the
//! names of an Xbox controller and stand for their place on any other.
//!
//! The two sticks and the eight actions have separate sets of bindings. The chord that switches the
//! camera can share either of its buttons with an action.

use std::{collections::BTreeMap, fmt};

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PadField {
    PadChord,
    PadMove,
    PadTurn,
    PadRise,
    PadSink,
    PadRollLeft,
    PadRollRight,
    PadZoomIn,
    PadZoomOut,
    PadFast,
    PadReset,
}

pub const BUTTONS: [&str; 14] =
    ["a", "b", "x", "y", "lb", "rb", "lt", "rt", "l3", "r3", "up", "down", "left", "right"];
pub const STICKS: [&str; 2] = ["left", "right"];

impl PadField {
    pub const ALL: [Self; 11] = [
        Self::PadChord,
        Self::PadMove,
        Self::PadTurn,
        Self::PadRise,
        Self::PadSink,
        Self::PadRollLeft,
        Self::PadRollRight,
        Self::PadZoomIn,
        Self::PadZoomOut,
        Self::PadFast,
        Self::PadReset,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::PadChord => "pad_chord",
            Self::PadMove => "pad_move",
            Self::PadTurn => "pad_turn",
            Self::PadRise => "pad_rise",
            Self::PadSink => "pad_sink",
            Self::PadRollLeft => "pad_roll_left",
            Self::PadRollRight => "pad_roll_right",
            Self::PadZoomIn => "pad_zoom_in",
            Self::PadZoomOut => "pad_zoom_out",
            Self::PadFast => "pad_fast",
            Self::PadReset => "pad_reset",
        }
    }

    pub const fn default_value(self) -> &'static str {
        match self {
            Self::PadChord => "l3+r3",
            Self::PadMove => "left",
            Self::PadTurn => "right",
            Self::PadRise => "rt",
            Self::PadSink => "lt",
            Self::PadRollLeft => "lb",
            Self::PadRollRight => "rb",
            Self::PadZoomIn => "up",
            Self::PadZoomOut => "down",
            Self::PadFast => "l3",
            Self::PadReset => "r3",
        }
    }

    pub fn is_stick(self) -> bool {
        matches!(self, Self::PadMove | Self::PadTurn)
    }

    pub fn accepts(self, value: &str) -> bool {
        if self == Self::PadChord {
            let mut buttons = value.split('+');
            let (first, second) = (buttons.next(), buttons.next());
            return first != second
                && buttons.next().is_none()
                && [first, second].iter().all(|button| button.is_some_and(|button| BUTTONS.contains(&button)));
        }
        value == "off" || if self.is_stick() { STICKS.contains(&value) } else { BUTTONS.contains(&value) }
    }

    /// Whether two fields cannot have the same value.
    fn shares_bindings_with(self, other: Self) -> bool {
        self != Self::PadChord && other != Self::PadChord && self.is_stick() == other.is_stick()
    }
}

impl fmt::Display for PadField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// A value for every field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CameraPad(BTreeMap<PadField, String>);

impl Default for CameraPad {
    fn default() -> Self {
        Self(PadField::ALL.into_iter().map(|field| (field, field.default_value().to_owned())).collect())
    }
}

impl CameraPad {
    /// The bindings, unless a value is missing, unknown or used twice within a set.
    pub fn new(value: impl Fn(PadField) -> Option<String>) -> Option<Self> {
        let values: BTreeMap<_, _> =
            PadField::ALL.into_iter().filter_map(|field| Some((field, value(field)?))).collect();
        let valid = values.len() == PadField::ALL.len()
            && values.iter().all(|(field, value)| field.accepts(value))
            && !values.iter().any(|(field, value)| {
                value != "off"
                    && values.iter().any(|(other, taken)| {
                        other > field && field.shares_bindings_with(*other) && taken == value
                    })
            });
        valid.then_some(Self(values))
    }

    pub fn get(&self, field: PadField) -> &str {
        self.0.get(&field).map_or(field.default_value(), String::as_str)
    }

    /// The changes that give `field` a value. The field that has it now takes the old one in return.
    /// Write all of them at once: the file is checked as a whole.
    pub fn change(&self, field: PadField, value: &str) -> Vec<(PadField, String)> {
        let mut change = vec![(field, value.to_owned())];
        if field != PadField::PadChord && value != "off" {
            let owner = PadField::ALL
                .into_iter()
                .find(|other| *other != field && field.shares_bindings_with(*other) && self.get(*other) == value);
            change.extend(owner.map(|owner| (owner, self.get(field).to_owned())));
        }
        change
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_of_bindings_holds_each_button_once() {
        let pad = CameraPad::default();
        let with = |changes: &[(PadField, &str)]| {
            CameraPad::new(|field| {
                let changed = changes.iter().find(|change| change.0 == field).map(|change| change.1);
                Some(changed.unwrap_or(pad.get(field)).to_owned())
            })
        };
        assert_eq!(with(&[]), Some(pad.clone()));
        assert!(with(&[(PadField::PadRise, "lt")]).is_none());
        assert!(with(&[(PadField::PadRise, "off"), (PadField::PadSink, "off")]).is_some());
        // The D-pad's left is no stick, and the chord shares its buttons with the actions.
        assert!(with(&[(PadField::PadRise, "left")]).is_some());
        assert!(with(&[(PadField::PadChord, "l3+rt")]).is_some());
        for invalid in ["l3", "l3+l3", "l3+r3+a", "l3+off", ""] {
            assert!(!PadField::PadChord.accepts(invalid), "{invalid}");
        }
        assert!(!PadField::PadMove.accepts("a"));
        assert!(CameraPad::new(|_| None).is_none());
    }

    #[test]
    fn taking_a_button_swaps_it_with_its_owner() {
        let pad = CameraPad::default();
        assert_eq!(pad.change(PadField::PadRise, "lt"), [(PadField::PadRise, "lt".into()), (PadField::PadSink, "rt".into())]);
        assert_eq!(pad.change(PadField::PadMove, "right"), [
            (PadField::PadMove, "right".into()),
            (PadField::PadTurn, "left".into())
        ]);
        assert_eq!(pad.change(PadField::PadRise, "off").len(), 1);
        assert_eq!(pad.change(PadField::PadChord, "a+b").len(), 1);
    }
}
