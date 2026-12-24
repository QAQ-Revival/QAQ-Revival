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
            .filter(|(name, value)| IDENTIFIERS.contains(&name.as_str()) && !value.is_null())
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

/// An operation of the interface that was started. [`observe`] and [`run`] cover the usual case;
/// use this for one that ends with several results.
pub struct Operation {
    channel: &'static str,
    started: Instant,
}

impl Operation {
    /// `channel` is the name the operation had as an IPC channel, such as `toggle-mod` or
    /// `batch:add-mods`. It decides the area and the title. Operations that only read or only
    /// look something up have no area and are recorded when they fail.
    pub fn start(channel: &'static str) -> Self {
        Self { channel, started: Instant::now() }
    }

    /// Records one result. Of `input` and of what `outcome` makes of the result, the fields that
    /// identify what was touched are kept.
    pub fn note<T>(&self, input: impl Serialize, result: &Result<T>, outcome: impl FnOnce(&T) -> Value) {
        let area = area(self.channel);
        if area.is_none() && result.is_ok() {
            return;
        }
        let value = result.as_ref().map(outcome).unwrap_or_default();
        let input = serde_json::to_value(input).unwrap_or_default();
        let (level, title, mut detail) = describe(self.channel, input, &value, result.as_ref().err());
        if area.is_some() || level == Level::Error {
            detail.insert("durationMs".into(), (self.started.elapsed().as_millis() as u64).into());
            logger::event(area.unwrap_or_default(), level, title, detail);
        }
    }
}

/// Runs an operation of the interface and records how it went, with the identifying fields of
/// its input and its result. `channel` is explained at [`Operation::start`].
///
/// A result with a `results` list of `{ success, needsPassword }` is counted. One with `skipped`,
/// `alreadyInState` or `canceled` is a warning, as is work the user stopped. Never pass a
/// password or a key as the input itself; as fields of it they are left out.
///
/// ```ignore
/// pub fn delete_mod(character_name: &str, mod_name: &str) -> Result<Deleted> {
///     operation_log::observe("delete-mod", &json!({ "characterName": character_name, "modName": mod_name }), || {
///         remove::delete(character_name, mod_name)
///     })
/// }
/// ```
pub fn observe<T: Serialize>(channel: &'static str, input: &impl Serialize, work: impl FnOnce() -> Result<T>) -> Result<T> {
    observe_as(channel, input, |value| serde_json::to_value(value).unwrap_or_default(), work)
}

/// Like [`observe`] for a result with nothing worth keeping.
pub fn run<T>(channel: &'static str, input: impl Serialize, work: impl FnOnce() -> Result<T>) -> Result<T> {
    observe_as(channel, input, |_| Value::Null, work)
}

/// Like [`run`] for a choice the user makes in a dialog. Closing it is a warning.
pub fn choose<T>(channel: &'static str, input: impl Serialize, work: impl FnOnce() -> Result<Option<T>>) -> Result<Option<T>> {
    observe_as(channel, input, |chosen| json!({ "canceled": chosen.is_none() }), work)
}

/// Like [`observe`], with `outcome` telling what the result says in the log.
pub fn observe_as<T>(
    channel: &'static str,
    input: impl Serialize,
    outcome: impl FnOnce(&T) -> Value,
    work: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let operation = Operation::start(channel);
    let result = work();
    operation.note(input, &result, outcome);
    result
}

fn describe(channel: &str, input: Value, value: &Value, error: Option<&anyhow::Error>) -> (Level, String, Map<String, Value>) {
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
    (level, title, detail)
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
    fn changes_and_failures_reach_the_log_and_reading_does_not() {
        let name = uuid::Uuid::new_v4().to_string();
        let input = json!({ "characterName": name, "password": "geheim" });
        run("get-mods", &input, || Ok(())).unwrap();
        run("rename-mod", &input, || Ok(())).unwrap();
        choose::<()>("select-game-path", &input, || Ok(None)).unwrap();
        run("get-mod-details", &input, || anyhow::bail!("broken") as Result<()>).unwrap_err();
        run("get-mod-details", &input, || Err(crate::error::canceled()) as Result<()>).unwrap_err();
        let filter = logger::history().list(&super::super::history::LogFilter { query: name.clone(), ..Default::default() });
        let rows = filter.unwrap().rows;
        let seen: Vec<_> = rows.iter().map(|row| (row.title.as_str(), row.area, row.level)).collect();
        let (failed, chosen, renamed) =
            (format!("get-mod-details · {name} · broken"), format!("select-game-path · {name}"), format!("重命名 Mod · {name}"));
        let expected = [(failed.as_str(), Area::System, Level::Error), (&chosen, Area::Game, Level::Warn), (&renamed, Area::Mod, Level::Info)];
        assert_eq!(seen, expected);
        assert!(rows.iter().all(|row| !row.detail.contains("geheim")));
    }

    #[test]
    fn a_batch_is_counted_and_only_identifying_fields_are_kept() {
        let input = json!({ "characterName": "女主", "modName": "a", "password": "x", "paths": ["C:\\a.zip"] });
        let value = json!({ "results": [{ "success": true }, { "needsPassword": true }, { "error": "x" }] });
        let (level, title, detail) = describe("batch:add-mods", input, &value, None);
        assert_eq!(level, Level::Error);
        assert_eq!(title, "安装 Mod · 女主 / a · 成功 1 / 3，待补密码 1，失败 1");
        assert_eq!(detail["input"], json!({ "characterName": "女主", "modName": "a" }));
        assert_eq!(detail["paths"], json!(["C:\\a.zip"]));
        assert!(!detail.contains_key("result"));
        let stopped = crate::error::canceled();
        assert_eq!(describe("launch-game", Value::Null, &Value::Null, Some(&stopped)).0, Level::Warn);
        let (level, _, detail) = describe("toggle-mod", Value::Null, &json!({ "alreadyInState": true, "loader": null }), None);
        assert_eq!((level, &detail["result"]), (Level::Warn, &json!({ "alreadyInState": true })));
    }
}
