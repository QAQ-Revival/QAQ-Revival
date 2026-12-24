//! Which Mods are built with enhanced pictures, chosen for everything, by operator or by part.

use std::sync::LazyLock;

use regex::Regex;

use super::{GAME, resource_groups::selection_key, service};
use crate::{games::settings, prelude::*};

const FIELD: &str = "arknightsQuality";

/// Saved as `arknightsQuality` of the game. The worker reads the same names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub enabled: bool,
    pub disabled_operators: Vec<String>,
    pub disabled_parts: Vec<String>,
}

impl Default for Quality {
    fn default() -> Self {
        Self { enabled: true, disabled_operators: Vec::new(), disabled_parts: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "scope")]
pub enum QualityChange {
    Global { enabled: bool },
    /// The operator of [`QualityRequest::character_name`].
    Operator { enabled: bool },
    Part { enabled: bool, part: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityRequest {
    pub character_name: Option<String>,
    /// Nothing to only read the choice.
    pub change: Option<QualityChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityState {
    #[serde(flatten)]
    pub quality: Quality,
    /// The ids of the operator that was asked about.
    pub operators: Vec<String>,
}

fn sorted(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut values: Vec<_> = values.collect();
    values.sort();
    values.dedup();
    values
}

fn is_operator(id: &str) -> bool {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^char_[0-9]+_[a-z0-9]+$").expect("a valid pattern"));
    ID.is_match(id)
}

/// The choice as saved, without entries that name nothing.
pub fn normalize(saved: &Value) -> Quality {
    let texts = |name: &str, valid: fn(&str) -> bool| {
        let all = saved[name].as_array().into_iter().flatten().filter_map(Value::as_str);
        sorted(all.filter(|text| valid(text)).map(str::to_owned))
    };
    Quality {
        enabled: saved["enabled"] != false,
        disabled_operators: texts("disabledOperators", is_operator),
        disabled_parts: texts("disabledParts", |key| selection_key(key).as_deref() == Some(key)),
    }
}

/// Whether a part is built with enhanced pictures. An empty key asks about everything.
pub fn permits(quality: &Quality, key: &str) -> bool {
    static OPERATOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)char_[0-9]+_[a-z0-9]+").expect("a valid pattern"));
    if !quality.enabled || key.is_empty() {
        return quality.enabled;
    }
    let logical = key.split("::").next().unwrap_or_default();
    let operator = OPERATOR.find(logical).map(|id| id.as_str().to_lowercase());
    !operator.is_some_and(|id| quality.disabled_operators.contains(&id))
        && !quality.disabled_parts.iter().any(|part| part == logical || part == key)
}

fn updated(mut quality: Quality, change: &QualityChange, operators: &[String]) -> Result<Quality> {
    let (list, keys, enabled) = match change {
        QualityChange::Global { enabled } => {
            quality.enabled = *enabled;
            return Ok(quality);
        }
        QualityChange::Operator { enabled } => (&mut quality.disabled_operators, operators.to_vec(), *enabled),
        QualityChange::Part { enabled, part } => {
            (&mut quality.disabled_parts, selection_key(part).into_iter().collect(), *enabled)
        }
    };
    ensure!(!keys.is_empty(), t!("arknights.errors.invalidPath"));
    let left = std::mem::take(list).into_iter().filter(|key| !keys.contains(key));
    *list = if enabled { left.collect() } else { sorted(left.chain(keys.iter().cloned())) };
    Ok(quality)
}

/// The choice in use.
pub fn read() -> Quality {
    settings::game(GAME).map(|game| normalize(game.value(FIELD))).unwrap_or_default()
}

pub fn state(request: &QualityRequest) -> Result<QualityState> {
    let ids = request.character_name.as_deref().map(service::character_ids).unwrap_or_default();
    let operators = sorted(ids.into_iter().map(|id| id.to_lowercase()).filter(|id| is_operator(id)));
    let mut quality = read();
    if let Some(change) = &request.change {
        ensure!(!service::is_busy(), t!("arknights.errors.busy"));
        quality = updated(quality, change, &operators)?;
        settings::update_game(GAME, |game| game.set(FIELD, &quality))?;
    }
    Ok(QualityState { quality, operators })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_narrows_from_everything_to_an_operator_and_a_part() {
        let part = "skinpack/char_249_mlyss.ab::battle::char_249_mlyss_boc#8";
        let saved = json!({ "disabledOperators": ["char_2_b", "nobody", "char_1_a", "char_1_a"], "disabledParts": [part, "x"] });
        let quality = normalize(&saved);
        assert_eq!(quality.disabled_operators, ["char_1_a", "char_2_b"]);
        assert_eq!(quality.disabled_parts, [part]);
        assert!(quality.enabled && permits(&quality, "") && permits(&quality, "avg/images/a.ab"));
        assert!(!permits(&quality, part));
        assert!(permits(&quality, "skinpack/char_249_mlyss.ab::base::char_249_mlyss_boc#8"));
        assert!(!permits(&quality, "arts/dynchars/char_2_b_2.ab::dynamic::char_2_b"));

        let quality = updated(quality, &QualityChange::Part { enabled: true, part: part.into() }, &[]).unwrap();
        assert!(permits(&quality, part));
        assert!(updated(quality.clone(), &QualityChange::Operator { enabled: false }, &[]).is_err());
        let quality = updated(quality, &QualityChange::Global { enabled: false }, &[]).unwrap();
        assert!(!permits(&quality, "") && !permits(&quality, part));
    }
}
