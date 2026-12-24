//! Times as the archives write them, in milliseconds since 1970. 0 stands for unknown.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::Value;

/// A time without a zone is UTC.
fn parse(text: &str) -> i64 {
    let text = text.trim();
    let zoned = DateTime::parse_from_rfc3339(text)
        .ok()
        .or_else(|| DateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f%#z").ok())
        .or_else(|| DateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f%#z").ok());
    if let Some(time) = zoned {
        return time.timestamp_millis();
    }
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return date.and_time(NaiveTime::MIN).and_utc().timestamp_millis();
    }
    ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
        .map_or(0, |time| time.and_utc().timestamp_millis())
}

/// A time of the archives' API: text in UTC, or a number of seconds or milliseconds.
pub fn archive(value: &Value) -> i64 {
    let number = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) if text.trim().starts_with(|first: char| first.is_ascii_digit()) => text.trim().parse().ok(),
        _ => None,
    };
    match (number, value) {
        (Some(number), _) if !number.is_finite() || number <= 0. => 0,
        (Some(number), _) if number < 1e12 => (number * 1000.) as i64,
        (Some(number), _) => number as i64,
        (None, Value::String(text)) => parse(text),
        _ => 0,
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The local calendar day, `2026-10-05`. Empty for no time.
pub fn local_day(time: i64) -> String {
    if time == 0 {
        return String::new();
    }
    Local.timestamp_millis_opt(time).single().map(|time| time.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn archive_times_without_a_zone_are_utc() {
        assert_eq!(archive(&json!("2026-08-11T00:25:35")), 1786407935000);
        assert_eq!(archive(&json!("2026-08-11T00:25:35.250Z")), 1786407935250);
        assert_eq!(archive(&json!("2026-08-11T08:25:35+08:00")), 1786407935000);
        assert_eq!(archive(&json!(1786440000)), 1786440000000);
        assert_eq!(archive(&json!("1786440000")), 1786440000000);
        assert_eq!(archive(&json!(1786440000123_i64)), 1786440000123);
        assert_eq!([archive(&json!(null)), archive(&json!("")), archive(&json!("soon")), archive(&json!(-5))], [0; 4]);
        assert_eq!(archive(&json!("2026-08-11")), 1786406400000);
        let evening = Local.with_ymd_and_hms(2026, 8, 11, 23, 59, 0).unwrap().timestamp_millis();
        assert_eq!((local_day(evening), local_day(evening + 60_000)), ("2026-08-11".into(), "2026-08-12".into()));
    }
}
