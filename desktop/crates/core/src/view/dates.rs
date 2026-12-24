//! Points in time as pages write them, in the user's own time zone.

use chrono::{DateTime, Local, Utc};

const MINUTES: &str = "%Y-%m-%d %H:%M";

/// The time of a text like `2026-12-25T03:04:05.678Z`. Another text comes back as it is.
pub fn written(text: &str) -> String {
    DateTime::parse_from_rfc3339(text)
        .map_or_else(|_| text.to_owned(), |time| time.with_timezone(&Local).format(MINUTES).to_string())
}

/// The time so many milliseconds after the beginning of 1970.
pub fn from_millis(millis: i64) -> String {
    let time = DateTime::<Utc>::from_timestamp_millis(millis);
    time.map(|time| time.with_timezone(&Local).format(MINUTES).to_string()).unwrap_or_default()
}
