//! Squad weather as it looks on the characters. The game's character shader draws rain and both kinds
//! of wetness as one layer of water at the strongest of them, and any rain makes its drops run. Snow is
//! a second layer on top.

use super::native_settings::{NativeOptions, OptionField};
use crate::{prelude::*, support::js};

const WATER: [OptionField; 3] = [OptionField::SquadRain, OptionField::SquadWet, OptionField::SquadWetGlobal];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Water {
    /// The game decides.
    Game,
    Dry,
    Still,
    Running,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Snow {
    Game,
    None,
    Snow,
}

impl Water {
    pub const ALL: [Self; 4] = [Self::Game, Self::Dry, Self::Still, Self::Running];

    /// The name of its text below `settings.efmr.options.weather.water`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Dry => "dry",
            Self::Still => "still",
            Self::Running => "running",
        }
    }
}

impl Snow {
    pub const ALL: [Self; 3] = [Self::Game, Self::None, Self::Snow];

    /// The name of its text below `settings.efmr.options.weather.snow`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::None => "none",
            Self::Snow => "snow",
        }
    }
}

/// The strength of a channel. One left to the game counts as nothing.
fn amount(options: &NativeOptions, field: OptionField) -> f64 {
    options.get(field).and_then(|value| value.parse().ok()).unwrap_or(0.)
}

/// The look and its strength, 1 where it has none.
pub fn water(options: &NativeOptions) -> (Water, f64) {
    let rain = amount(options, OptionField::SquadRain);
    if rain > 0. {
        return (Water::Running, rain);
    }
    let wet = amount(options, OptionField::SquadWet).max(amount(options, OptionField::SquadWetGlobal));
    if wet > 0. {
        return (Water::Still, wet);
    }
    let untouched = WATER.into_iter().filter_map(|field| options.get(field)).all(|value| value == "off");
    (if untouched { Water::Game } else { Water::Dry }, 1.)
}

/// The options that give a look. Still drops hold the rain at zero, or the game's own would set them running.
pub fn water_values(options: &NativeOptions, look: Water, strength: f64) -> Vec<(OptionField, String)> {
    let global = options.has(OptionField::SquadWetGlobal);
    let wet = if global { OptionField::SquadWetGlobal } else { OptionField::SquadWet };
    let value = |field| match (look, field) {
        (Water::Running, OptionField::SquadRain) => js::number(strength),
        (Water::Still, field) if field == wet => js::number(strength),
        (Water::Dry, _) | (Water::Still, OptionField::SquadRain) => "0".into(),
        _ => "off".into(),
    };
    WATER.into_iter().filter(|field| options.has(*field)).map(|field| (field, value(field))).collect()
}

pub fn snow(options: &NativeOptions) -> (Snow, f64) {
    let strength = amount(options, OptionField::SquadSnow);
    if strength > 0. {
        return (Snow::Snow, strength);
    }
    let game = options.get(OptionField::SquadSnow) == Some("off");
    (if game { Snow::Game } else { Snow::None }, 1.)
}

pub fn snow_values(look: Snow, strength: f64) -> Vec<(OptionField, String)> {
    let value = match look {
        Snow::Game => "off".into(),
        Snow::None => "0".into(),
        Snow::Snow => js::number(strength),
    };
    vec![(OptionField::SquadSnow, value)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use OptionField::*;

    #[test]
    fn a_look_is_read_back_from_the_options_that_give_it() {
        let current = |values: &[(OptionField, &str)]| NativeOptions::with(values);
        let modern = current(&[(SquadRain, "off"), (SquadWet, "off"), (SquadWetGlobal, "off"), (SquadSnow, "off")]);
        let older = current(&[(SquadRain, "off"), (SquadWet, "off"), (SquadSnow, "off")]);
        assert_eq!((water(&modern), snow(&modern)), ((Water::Game, 1.), (Snow::Game, 1.)));
        for options in [&modern, &older] {
            for look in Water::ALL {
                let values = water_values(options, look, 0.4);
                let values: Vec<_> = values.iter().map(|(field, value)| (*field, value.as_str())).collect();
                let strength = if matches!(look, Water::Still | Water::Running) { 0.4 } else { 1. };
                assert_eq!(water(&current(&values)), (look, strength));
            }
        }
        // Rain at zero and wetness on one channel only.
        assert_eq!(water_values(&modern, Water::Still, 0.5), [
            (SquadRain, "0".into()),
            (SquadWet, "off".into()),
            (SquadWetGlobal, "0.5".into())
        ]);
        assert_eq!(snow(&current(&[(SquadSnow, "0")])), (Snow::None, 1.));
        assert_eq!(snow_values(Snow::Snow, 0.25), [(SquadSnow, "0.25".into())]);
    }
}
