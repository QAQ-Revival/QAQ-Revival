//! Reading JSON written by others, who are not strict about the type of a field.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// `String(value)` for texts and numbers, empty for everything else.
pub fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// `Number(value)` as a count: 0 for everything that is none.
pub fn as_count(value: &Value) -> u64 {
    as_number(value).filter(|number| *number > 0.).map_or(0, |number| number as u64)
}

/// `Number(value)`, or nothing where that is not a finite number. `null` and an empty text are 0.
pub fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.),
        Value::Bool(value) => Some(f64::from(u8::from(*value))),
        Value::Number(number) => number.as_f64(),
        Value::String(text) if text.trim().is_empty() => Some(0.),
        Value::String(text) => text.trim().parse().ok().filter(|number: &f64| number.is_finite()),
        _ => None,
    }
}

pub fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    Ok(as_count(&Value::deserialize(deserializer)?))
}

pub fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(as_text(&Value::deserialize(deserializer)?))
}
