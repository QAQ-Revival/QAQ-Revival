//! What the user did, in the log: every operation that changes something, and every failure.

use std::{sync::LazyLock, time::Instant};

use anyhow::Result;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{
    config,
    logger::{self, Area, Level},
};

/// The fields that say what an operation touched and how it went.
const IDENTIFIERS: &[&str] = &[
    "modName", "characterName", "sourceCharacterName", "targetCharacterName", "oldName", "newName", "name", "id", "path",
    "filePath", "targetPath", "folderPath", "sourcePath", "source", "destination", "modPath", "gameId", "loader", "profile",
    "mode", "sectionId", "enable", "enabled", "key", "keys", "choice", "bundle", "bundleKeys", "parts", "error", "code",
    "message", "warnings", "skipped", "reason", "version", "alreadyInState", "success", "autoReloaded", "reloadError",
    "duplicateOf",
];

/// Catalogs, previews and accounts are left out: only identifying fields are kept, at any depth.
fn context(value: &Value) -> Value {
    match value {
        Value::String(text) => text.split('?').next().unwrap_or_default().chars().take(2048).collect::<String>().into(),
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, _)| IDENTIFIERS.contains(&name.as_str()))
            .map(|(name, value)| {
                let value = match value {
                    Value::Array(items) => items.iter().take(50).map(context).collect(),
                    value => context(value),
                };
                (name.clone(), value)
            })
            .collect::<Map<_, _>>()
            .into(),
        Value::Array(_) => Value::Object(Map::new()),
        value => value.clone(),
    }
}

/// Which part of the log an operation belongs to. Nothing for one that only reads.
fn area(channel: &str) -> Option<Area> {
    static RULES: LazyLock<[Regex; 6]> = LazyLock::new(|| {
        [
            r"(?i)^batch:|^add-mod|^import-|^import:|^(mega|attachment|market):.*(download|import|install)",
            r"^(fix:run|persist-bridge-reset|ini-backup:restore|.*:.*-mod-)",
            r"^(overlay-)?(toggle|rename|delete|move|set|edit|update|save|apply|remove|disable|enable|add)-.*(mod|character)|^arknights:(use-part|reload-mod|use-versions|create-copy|analyze)",
            r"^(preset|presets|mods-root|character-section)[:\-](.*)",
            r"^(settings:|set-|config:|i18n:set|appearance:import|maintenance:clear)",
            r"^launch-game|launch-loader|^game:(set-|switch|activate|update|add|delete|remove)|^select-(game|mods|loader)|^arknights:set-",
        ]
        .map(|rule| Regex::new(rule).unwrap())
    });
    let [import, mods, edits, sets, settings, game] = &*RULES;
    let changes_set = |found: regex::Captures| !found[2].starts_with("list") && !found[2].starts_with("get");
    if import.is_match(channel) && !channel.contains(":get-") {
        Some(Area::Import)
    } else if mods.is_match(channel) || edits.is_match(channel) || sets.captures(channel).is_some_and(changes_set) {
        Some(Area::Mod)
    } else if settings.is_match(channel) {
        Some(Area::Settings)
    } else if game.is_match(channel) {
        Some(Area::Game)
    } else {
        None
    }
}

fn action(channel: &str) -> Option<&'static str> {
    Some(match channel {
        "batch:scan-folder" | "batch:scan-paths" | "batch:select-files" => "scan",
        "batch:decrypt-all" => "analyze",
        "batch:add-mods" | "add-mod" => "install",
        "arknights:use-part" | "arknights:use-versions" => "part",
        "launch-game" => "launch",
        "game:switch" => "switch",
        "toggle-mod" | "overlay-toggle-mod" => "toggle",
        "delete-mod" => "remove",
        "rename-mod" => "rename",
        _ => return None,
    })
}

#[derive(Clone, Copy, Serialize)]
struct Counts {
    total: usize,
    succeeded: usize,
    locked: usize,
    failed: usize,
}

impl Counts {
    fn of(results: &[Value]) -> Self {
        let is = |result: &Value, name: &str| result.get(name).is_some_and(|value| value == true);
        let succeeded = results.iter().filter(|result| is(result, "success")).count();
        let locked = results.iter().filter(|result| is(result, "needsPassword")).count();
        let failed = results.iter().filter(|result| !is(result, "success") && !is(result, "needsPassword")).count();
        Self { total: results.len(), succeeded, locked, failed }
    }
}

/// Runs an operation of the interface and records how it went.
///
/// `channel` is the name the operation had as an IPC channel, such as `toggle-mod` or
/// `batch:add-mods`: it decides the area and the title, and reading operations are recorded only
/// when they fail. Of `input` and the result, the fields that identify what was touched are kept.
/// A result with a `results` list of `{ success, needsPassword }` is counted. Work the user
/// stopped is a warning.
///
/// ```ignore
/// pub fn delete_mod(request: DeleteMod) -> Result<Deleted> {
///     operation_log::observe("delete-mod", &request.clone(), || mods::remove::delete(request))
/// }
/// ```
pub fn observe<T: Serialize>(channel: &str, input: &impl Serialize, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let area = area(channel);
    let started = Instant::now();
    let result = work();
    if result.is_ok() && area.is_none() {
        return result;
    }
    let value = result.as_ref().ok().and_then(|value| serde_json::to_value(value).ok()).unwrap_or_default();
    let entry = describe(channel, serde_json::to_value(input).unwrap_or_default(), &value, result.as_ref().err());
    if let Some((level, title, mut detail)) = entry.filter(|entry| area.is_some() || entry.0 == Level::Error) {
        detail.insert("durationMs".into(), (started.elapsed().as_millis() as u64).into());
        logger::event(area.unwrap_or_default(), level, title, detail);
    }
    result
}

fn describe(channel: &str, input: Value, value: &Value, error: Option<&anyhow::Error>) -> Option<(Level, String, Map<String, Value>)> {
    let text = |fields: &Value, name: &str| fields.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned);
    let set = |name: &str| value.get(name).is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)));
    let stopped = error.is_some_and(super::error::is_canceled);
    let reason = error.map(|error| format!("{error:#}")).or_else(|| text(value, "error"));
    let failed = !stopped && (reason.is_some() || value.get("success") == Some(&Value::Bool(false)));
    let results = value.get("results").and_then(Value::as_array);
    let counts = results.map(|results| Counts::of(results));
    let level = if failed || counts.is_some_and(|counts| counts.failed > 0) {
        Level::Error
    } else if stopped || counts.is_some_and(|counts| counts.locked > 0) || ["canceled", "skipped", "alreadyInState"].into_iter().any(set) {
        Level::Warn
    } else {
        Level::Info
    };
    let kept = context(&input);
    let who = [text(&kept, "characterName"), ["modName", "name", "oldName"].iter().find_map(|name| text(&kept, name))];
    let title = [
        Some(action(channel).map_or_else(|| channel.to_owned(), |name| crate::t!(format!("settings.logs.{name}")))),
        Some(who.into_iter().flatten().collect::<Vec<_>>().join(" / ")),
        counts.map(|counts| {
            crate::t!("settings.logs.counts", total = counts.total, succeeded = counts.succeeded, locked = counts.locked, failed = counts.failed)
        }),
        reason.as_deref().map(|reason| reason.chars().take(240).collect()),
    ];
    let title = title.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");

    let mut detail = Map::new();
    let mut add = |name: &str, value: Value| {
        let empty = matches!(&value, Value::Null) || value.as_object().is_some_and(Map::is_empty);
        if !empty {
            detail.insert(name.into(), value);
        }
    };
    add("game", json!(config::read(config::Config::active_game_id)));
    add("channel", json!(channel));
    add("counts", json!(counts));
    add("input", kept);
    add("paths", input.get("paths").and_then(Value::as_array).map(|paths| paths.iter().take(100).cloned().collect()).unwrap_or_default());
    add("result", if results.is_none() && value.is_object() { context(value) } else { Value::Null });
    add("error", json!(reason));
    Some((level, title, detail))
}

/// One changed setting, for the log. Containers are described by their size.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Value>,
}

const MOST_CHANGES: usize = 100;

/// What changed between two configurations, without anything secret.
pub fn configuration_diff(before: &Value, after: &Value) -> Vec<Change> {
    let mut changes = Vec::new();
    compare(Some(before), Some(after), "", &mut changes);
    changes
}

fn compare(before: Option<&Value>, after: Option<&Value>, name: &str, changes: &mut Vec<Change>) {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)authorization|cookie|private.?key|api.?key|secret|password|credential|token|session|headers|signature|account|proxy|^(?:lastChecked|lastSeen|updatedAt|characterUsage)").unwrap()
    });
    if before == after || changes.len() >= MOST_CHANGES {
        return;
    }
    let below = |field: &str| if name.is_empty() { field.to_owned() } else { format!("{name}.{field}") };
    let empty = Value::Object(Map::new());
    match (before, after) {
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            for field in a.keys().chain(b.keys().filter(|field| !a.contains_key(*field))).filter(|field| !HIDDEN.is_match(field)) {
                compare(a.get(field), b.get(field), &below(field), changes);
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            for index in 0..a.len().max(b.len()) {
                compare(a.get(index), b.get(index), &below(&index.to_string()), changes);
            }
        }
        // An empty list may become an object and the other way round.
        (Some(Value::Array(items)), Some(Value::Object(_))) if items.is_empty() => compare(Some(&empty), after, name, changes),
        (Some(Value::Object(_)), Some(Value::Array(items))) if items.is_empty() => compare(before, Some(&empty), name, changes),
        _ => changes.push(Change { field: name.to_owned(), from: before.map(sized), to: after.map(sized) }),
    }
}

fn sized(value: &Value) -> Value {
    match value {
        Value::Array(items) => format!("{} items", items.len()).into(),
        Value::Object(fields) => format!("{} fields", fields.len()).into(),
        value => context(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_name_nested_fields_and_leave_out_credentials() {
        let changes = configuration_diff(
            &json!({ "dir": "a", "authToken": "old", "games": [{ "id": "x", "gamePath": "" }], "gone": [1, 2] }),
            &json!({ "dir": "b", "authToken": "new", "games": [{ "id": "x", "gamePath": "C:\\a.exe" }], "added": { "a": 1 } }),
        );
        assert_eq!(
            json!(changes),
            json!([
                { "field": "dir", "from": "a", "to": "b" },
                { "field": "games.0.gamePath", "from": "", "to": "C:\\a.exe" },
                { "field": "gone", "from": "2 items" },
                { "field": "added", "to": "1 fields" }
            ])
        );
    }

    #[test]
    fn operations_are_sorted_into_areas() {
        for (channel, expected) in [
            ("batch:add-mods", Some(Area::Import)),
            ("market:download-install-mod", Some(Area::Import)),
            ("market:get-download-settings", None),
            ("toggle-mod", Some(Area::Mod)),
            ("arknights:use-part", Some(Area::Mod)),
            ("presets:apply", Some(Area::Mod)),
            ("presets:list", None),
            ("set-ui-zoom", Some(Area::Settings)),
            ("launch-game", Some(Area::Game)),
            ("get-mods", None),
        ] {
            assert_eq!(area(channel), expected, "{channel}");
        }
    }

    #[test]
    fn a_batch_is_counted_and_only_identifying_fields_are_kept() {
        let input = json!({ "characterName": "女主", "modName": "a", "password": "x", "paths": ["C:\\a.zip"] });
        let value = json!({ "results": [{ "success": true }, { "needsPassword": true }, { "error": "x" }] });
        let (level, title, detail) = describe("batch:add-mods", input, &value, None).unwrap();
        assert_eq!(level, Level::Error);
        assert_eq!(title, "安装 Mod · 女主 / a · 成功 1 / 3，待补密码 1，失败 1");
        assert_eq!(detail["input"], json!({ "characterName": "女主", "modName": "a" }));
        assert_eq!(detail["paths"], json!(["C:\\a.zip"]));
        assert!(!detail.contains_key("result"));
        let stopped = crate::error::canceled();
        assert_eq!(describe("launch-game", Value::Null, &Value::Null, Some(&stopped)).unwrap().0, Level::Warn);
    }
}
