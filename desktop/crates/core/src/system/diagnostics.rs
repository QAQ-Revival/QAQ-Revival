//! The diagnostic package: the logs and settings of the manager and the loaders and the component
//! manifests, with personal data taken out before anything is written. Nothing from a Mod folder,
//! a save state or the database goes in.

use std::{
    env,
    fs::{self, File},
    io::{Cursor, Read, Seek, SeekFrom, Write},
    sync::LazyLock,
};

use chrono::{SecondsFormat, Utc};
use fancy_regex::Regex as Lookaround;
use regex::{Captures, Regex};
use windows::Win32::{
    Globalization::GetUserDefaultLocaleName,
    System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
};
use zip::write::SimpleFileOptions;

use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::definitions::{BUILTIN_GAMES, current_primary_loader, game_loaders},
    install::component_packages::{Component, active_package, downloads_folder},
    market,
    mods::loaders,
    prelude::*,
    support::{js, logger},
    system::{
        registry::{Hive, Key},
        windows::is_process_elevated,
    },
    textures::gpu_memory::{self, AMD, INTEL, NVIDIA},
};

/// Loader logs grow to tens of MB. The end of the file is where a failure is.
const TAIL_BYTES: u64 = 2 << 20;
const REDACTED: &str = "<redacted>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedDiagnostics {
    pub path: PathBuf,
    pub file_count: usize,
    pub bytes: u64,
}

const SEPARATOR: &str = r"(?:\\{1,2}|/)";
/// Names whose value is a secret or identifies the player.
const SECRET_KEY: &str = concat!(
    r"(?:access[_-]?token|refresh[_-]?token|id[_-]?token|auth[_-]?key|authkey|token|secret|client[_-]?secret|password|passwd|pwd|",
    r"api[_-]?key|apikey|session[_-]?id|session|sid|credential|private[_-]?key|signature|ticket|uid|account[_-]?id|user[_-]?id|email|phone)"
);
/// Headers whose whole value is a secret, up to the end of the line.
const HEADER_KEY: &str = "(?:proxy-authorization|authorization|set-cookie|cookie)";

fn lookaround(pattern: &str) -> Lookaround {
    // Every pattern is fixed but for escaped names.
    Lookaround::new(pattern).unwrap_or_else(|error| panic!("{error}"))
}

/// What identifies this computer and its user.
#[derive(Clone, Debug, Default)]
struct Identity {
    home: String,
    users: Vec<String>,
    hosts: Vec<String>,
    /// Values known to identify this installation, such as its client id.
    secrets: Vec<String>,
}

impl Identity {
    fn read() -> Self {
        let variable = |name: &str| env::var(name).unwrap_or_default();
        let hosts = ["COMPUTERNAME", "USERDOMAIN"].map(variable);
        Self {
            home: variable("USERPROFILE"),
            users: vec![variable("USERNAME")],
            hosts: hosts.into_iter().filter(|host| !["workgroup", "nt authority"].contains(&host.to_lowercase().as_str())).collect(),
            secrets: vec![config::read(|config| config.text("clientId"))],
        }
    }
}

/// Takes personal data out of texts. Every rule applies to logs and settings alike.
struct Redactor {
    secrets: Vec<String>,
    home: Option<Lookaround>,
    names: Vec<(Lookaround, &'static str)>,
}

fn literals(values: &[String], minimum: usize) -> Vec<String> {
    let mut values: Vec<_> =
        values.iter().map(|value| value.trim().to_owned()).filter(|value| value.chars().count() >= minimum).collect();
    values.sort_by_key(|value| std::cmp::Reverse(value.len()));
    values.dedup();
    values
}

impl Redactor {
    fn new(identity: &Identity) -> Self {
        let home: Vec<_> = identity.home.split(['\\', '/']).filter(|part| !part.is_empty()).map(regex::escape).collect();
        let home = Path::new(&identity.home)
            .is_absolute()
            .then(|| lookaround(&format!("(?i){}(?={SEPARATOR}|[^A-Za-z0-9_.-]|$)", home.join(SEPARATOR))));
        // Short names would match ordinary words; a profile path still catches them.
        let name = |value: String, label| {
            (lookaround(&format!("(?i)(?<![A-Za-z0-9_]){}(?![A-Za-z0-9_])", regex::escape(&value))), label)
        };
        let users = literals(&identity.users, 3).into_iter().map(|value| name(value, "<user>"));
        let hosts = literals(&identity.hosts, 3).into_iter().map(|value| name(value, "<host>"));
        Self { secrets: literals(&identity.secrets, 8), home, names: users.chain(hosts).collect() }
    }

    fn text(&self, text: &str) -> String {
        static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(?-u:\b)[a-z][a-z0-9+.\-]*://[^\s"'<>]+"#).unwrap());
        static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(concat!(
                r"(?s-u:-----BEGIN [A-Z ]*PRIVATE KEY-----)(?s:.*?)-----END [A-Z ]*PRIVATE KEY-----|",
                r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{16,}|AIza[0-9A-Za-z_-]{30,}|",
                r"xox[abpr]-[A-Za-z0-9-]{10,}|eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,})"
            ))
            .unwrap()
        });
        static SCHEME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?-u:\b)(Bearer|Basic|Digest)\s+[A-Za-z0-9._~+/=-]{8,}").unwrap());
        static HEADER: LazyLock<Lookaround> =
            LazyLock::new(|| lookaround(&format!(r#"(?i)(?<![A-Za-z0-9])({HEADER_KEY}["']?\s*[:=]\s*)[^\r\n]+"#)));
        static SECRET: LazyLock<Lookaround> = LazyLock::new(|| {
            lookaround(&format!(
                r#"(?i)(?<![A-Za-z0-9])({SECRET_KEY}["']?\s*[:=]\s*)(?:"([^"\r\n]*)"|'([^'\r\n]*)'|([^\s"'&,;<>\]}}]+))"#
            ))
        });
        static EMAIL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}").unwrap());
        static PROFILE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r#"(?i)([A-Z]:{SEPARATOR}(?:Users|Documents and Settings){SEPARATOR})[^\\/\r\n"'<>|:*?]+"#)).unwrap()
        });
        // Addresses first: a marker inserted earlier would end the match before the query does.
        let mut text = ADDRESS.replace_all(text, |found: &Captures| redact_address(&found[0])).into_owned();
        for secret in &self.secrets {
            text = text.replace(secret, REDACTED);
        }
        text = TOKEN.replace_all(&text, REDACTED).into_owned();
        text = SCHEME.replace_all(&text, format!("${{1}} {REDACTED}")).into_owned();
        text = HEADER.replace_all(&text, format!("${{1}}{REDACTED}")).into_owned();
        // A quoted value is taken up to its closing quote, so a password with spaces goes whole.
        text = SECRET
            .replace_all(&text, |found: &fancy_regex::Captures<'_, str>| {
                let (value, quote) = match (found.get(2), found.get(3), found.get(4)) {
                    (Some(value), _, _) => (value.as_str(), "\""),
                    (_, Some(value), _) => (value.as_str(), "'"),
                    (_, _, value) => (value.map_or("", |value| value.as_str()), ""),
                };
                if is_counter(value) || value.starts_with(REDACTED) {
                    found[0].to_owned()
                } else {
                    format!("{}{quote}{REDACTED}{quote}", &found[1])
                }
            })
            .into_owned();
        text = EMAIL.replace_all(&text, "<email>").into_owned();
        if let Some(home) = &self.home {
            text = home.replace_all(&text, "%USERPROFILE%").into_owned();
        }
        text = PROFILE.replace_all(&text, "${1}<user>").into_owned();
        for (name, label) in &self.names {
            text = name.replace_all(&text, *label).into_owned();
        }
        text
    }

    /// Keys as well as values: some settings are maps by path.
    fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => self.text(text).into(),
            Value::Array(items) => items.iter().map(|item| self.value(item)).collect(),
            Value::Object(fields) => fields.iter().map(|(key, item)| (self.text(key), self.value(item))).collect(),
            other => other.clone(),
        }
    }
}

/// Short counters such as `token=15` in EFF's log stay readable.
fn is_counter(value: &str) -> bool {
    (1..=6).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
        || ["true", "false", "null", "none", "on", "off"].contains(&value.to_lowercase().as_str())
}

fn redact_address(address: &str) -> String {
    static USER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^([a-z][a-z0-9+.\-]*://)[^/?#@\s]*@").unwrap());
    static QUERY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([?&][^=&#\s]*=)[^&#\s]*").unwrap());
    let text = USER.replace(address, format!("${{1}}{REDACTED}@"));
    let text = QUERY.replace_all(&text, format!("${{1}}{REDACTED}")).into_owned();
    match text.split_once('#') {
        Some((before, _)) => format!("{before}#{REDACTED}"),
        None => text,
    }
}

/// The settings a diagnosis needs. Everything else is left out by name, so a setting added later
/// never slips in.
const CONFIG_FIELDS: [&str; 20] = [
    "language",
    "activeGameId",
    "closeBehavior",
    "uiZoom",
    "modMarketCardSize",
    "modDownloadImageRatio",
    "compatibilityMode",
    "compatibilityLevel",
    "overlayAutoReloadEnabled",
    "overlayPresetAutoReloadEnabled",
    "overlayClickableHotkeysEnabled",
    "overlayHotkey",
    "overlayWindowScale",
    "persistBridgeEnabled",
    "persistBridgeByGame",
    "persistBridgeSettingsVersion",
    "persistBridgeCacheSize",
    "randomLaunch",
    "modsPath",
    "gamePath",
];
const GAME_FIELDS: [&str; 15] = [
    "id",
    "name",
    "isBuiltIn",
    "hidden",
    "gamePath",
    "pakLoaderPath",
    "modFolderPath",
    "officialLauncherPath",
    "launchMode",
    "supportedLaunchModes",
    "primaryLoader",
    "disabledLoaders",
    "loaderPicked",
    "efmrMigrated",
    "marketGameId",
];
/// Large maps are reduced to how many entries they hold.
const COUNTED_FIELDS: [&str; 5] =
    ["characterUsage", "pinnedMods", "hiddenCharactersByGame", "modAddedAt", "persistBridgeTracking"];

fn size(value: &Value) -> usize {
    value.as_array().map(Vec::len).or(value.as_object().map(Map::len)).unwrap_or_default()
}

fn counts(value: &Value, depth: usize) -> Value {
    match value {
        Value::Object(fields) if depth > 0 => fields.iter().map(|(key, item)| (key.clone(), counts(item, depth - 1))).collect(),
        _ => size(value).into(),
    }
}

/// Launch arguments may carry a value someone pasted in; only bare switches are kept.
fn launch_switches(arguments: &str) -> Vec<&str> {
    static SWITCH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^--?[A-Za-z][A-Za-z0-9_-]*$").unwrap());
    arguments.split_whitespace().filter(|part| SWITCH.is_match(part)).collect()
}

fn describe_config(config: &Map<String, Value>) -> Value {
    let pick = |fields: &Map<String, Value>, names: &[&str]| -> Map<String, Value> {
        names.iter().filter_map(|name| Some(((*name).to_owned(), fields.get(*name)?.clone()))).collect()
    };
    let mut result = pick(config, &CONFIG_FIELDS);
    let games = config.get("games").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
    let games = games.map(|game| {
        let mut entry = pick(game, &GAME_FIELDS);
        if let Some(arguments) = game.get("launchArgs").and_then(Value::as_str).filter(|arguments| !arguments.is_empty()) {
            entry.insert("launchSwitches".into(), launch_switches(arguments).into());
        }
        let omitted: Vec<_> = game.keys().filter(|key| !GAME_FIELDS.contains(&key.as_str()) && *key != "launchArgs").cloned().collect();
        if !omitted.is_empty() {
            entry.insert("omittedFields".into(), omitted.into());
        }
        Value::Object(entry)
    });
    result.insert("games".into(), games.collect());
    let counted = COUNTED_FIELDS.iter().filter_map(|field| {
        let depth = match *field {
            "characterUsage" | "pinnedMods" => 0,
            "persistBridgeTracking" => 2,
            _ => 1,
        };
        Some(((*field).to_owned(), counts(config.get(*field)?, depth)))
    });
    result.insert("counts".into(), counted.collect());
    let known = |key: &str| CONFIG_FIELDS.contains(&key) || COUNTED_FIELDS.contains(&key) || key == "games";
    result.insert("omittedFields".into(), config.keys().filter(|key| !known(key)).cloned().collect());
    result.into()
}

struct Tail {
    text: String,
    size: u64,
    truncated: bool,
}

/// The last `limit` bytes of a text file, from a whole line on. A file with the mark of UTF-16 is
/// read as such.
fn read_tail(path: &Path, limit: u64) -> std::io::Result<Tail> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut mark = [0; 2];
    let wide = size >= 2 && file.read_exact(&mut mark).is_ok() && mark == [0xff, 0xfe];
    let mut start = size.saturating_sub(limit);
    if wide {
        start = start.next_multiple_of(2);
    }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(size - start).read_to_end(&mut bytes)?;
    let encoding = if wide { encoding_rs::UTF_16LE } else { encoding_rs::UTF_8 };
    let mut text = encoding.decode_with_bom_removal(&bytes).0.into_owned();
    if start > 0 {
        text = text.split_once('\n').map(|(_, rest)| rest.to_owned()).unwrap_or_default();
    }
    Ok(Tail { text, size, truncated: start > 0 })
}

enum Content {
    /// A file, which may be missing.
    File(PathBuf),
    Json(Value),
}

struct Source {
    name: String,
    content: Content,
}

struct Package {
    bytes: Vec<u8>,
    /// The names of what is in it.
    files: Vec<String>,
}

/// Writes the package. Missing files are listed, not fatal. `summary` goes in last, with the list
/// of what was included.
fn build(sources: Vec<Source>, mut summary: Map<String, Value>, redactor: &Redactor, limit: u64) -> Result<Package> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let (mut included, mut missing, mut files) = (Vec::new(), Vec::new(), Vec::new());
    let mut add = |name: &str, text: &str| -> Result<()> {
        archive.start_file(name, SimpleFileOptions::default())?;
        archive.write_all(text.as_bytes())?;
        files.push(name.to_owned());
        Ok(())
    };
    // Redacting takes longer than reading, and the logs are independent.
    let texts = sources.into_iter().map(|Source { name, content }| {
        move || {
            let text = match content {
                Content::Json(value) => Ok((format!("{:#}\n", redactor.value(&value)), None)),
                Content::File(path) if !path.is_file() => Err(None),
                Content::File(path) => match read_tail(&path, limit) {
                    Err(error) => Err(Some(error)),
                    Ok(tail) if tail.truncated => {
                        let note = format!("[Only the last {limit} bytes of {} are included]\n", tail.size);
                        Ok((note + &redactor.text(&tail.text), Some(tail.size)))
                    }
                    Ok(tail) => Ok((redactor.text(&tail.text), None)),
                },
            };
            (name, text)
        }
    });
    for (name, text) in task::parallel(texts.collect(), 8) {
        match text {
            Ok((text, truncated_from)) => {
                add(&name, &text)?;
                let mut entry = json!({ "name": name, "bytes": text.len() });
                if let Some(size) = truncated_from {
                    entry["truncatedFrom"] = size.into();
                }
                included.push(entry);
            }
            Err(None) => missing.push(name),
            Err(Some(error)) => missing.push(format!("{name} ({error})")),
        }
    }
    summary.insert("files".into(), included.into());
    summary.insert("missing".into(), missing.into());
    add("summary.json", &format!("{:#}\n", redactor.value(&summary.into())))?;
    Ok(Package { bytes: archive.finish()?.into_inner(), files })
}

fn names_in(folder: &Path, folders: bool) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let right = entries.filter(|entry| entry.file_type().is_ok_and(|kind| if folders { kind.is_dir() } else { kind.is_file() }));
    let mut names: Vec<_> = right.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// Each loader's own logs, state and settings. Optional ones are listed only when they are there.
fn loader_sources() -> Vec<Source> {
    let mut sources = Vec::new();
    let mut add = |name: String, file: PathBuf, optional: bool| {
        if !optional || file.exists() {
            sources.push(Source { name, content: Content::File(file) });
        }
    };
    let data = paths::data_root();
    let efmr = data.join("EFMR");
    for file in ["efmr.log", "efmr.previous.log", "loader-status.json"] {
        add(format!("loaders/EFMR/{file}"), efmr.join(file), false);
    }
    add("loaders/EFMR/d3dx.ini".into(), efmr.join("d3dx.ini"), true);
    for file in names_in(&efmr, false) {
        let lower = file.to_lowercase();
        if lower.starts_with("efmr-") && lower.ends_with(".ini") {
            add(format!("loaders/EFMR/{file}"), efmr.join(&file), false);
        }
    }
    for file in ["d3d11_log.txt", "com_log.txt", "d3dx.ini", "loader-status.json"] {
        add(format!("loaders/APMI/{file}"), data.join("APMI").join(file), true);
    }
    let eff = data.join("EFF");
    add("loaders/EFF/eff_log.txt".into(), eff.join("eff_log.txt"), false);
    for file in ["eff_log.previous.txt", "loader-status.json", "eff.ini", "state.json"] {
        add(format!("loaders/EFF/{file}"), eff.join(file), true);
    }
    // Each importer's own log, in the default folder and in the one the game's Mods are in.
    for game in &BUILTIN_GAMES {
        let Some(name) = game.importer else { continue };
        let mut folders = vec![data.join("XXMI").join(name)];
        let mods = loaders::loader_mods_root(game.id, &name.to_lowercase());
        folders.extend(mods.parent().filter(|folder| !paths::same(folder, &folders[0])).map(Path::to_path_buf));
        for (index, folder) in folders.iter().enumerate() {
            let base = format!("loaders/{name}{}", if index > 0 { "-2" } else { "" });
            for file in ["d3d11_log.txt", "loader-status.json"] {
                add(format!("{base}/{file}"), folder.join(file), true);
            }
        }
    }
    for name in names_in(&data.join("RenoDX"), true) {
        add(format!("loaders/RenoDX/{name}/ReShade.log"), data.join("RenoDX").join(&name).join("ReShade.log"), true);
    }
    let check = data.join("Arknights").join("Runtime").join("binding-check.json");
    add("loaders/Arknights/binding-check.json".into(), check, true);
    sources
}

/// Every component manifest: the copies shipped with the manager and the releases downloaded since.
fn component_sources() -> Vec<Source> {
    let mut sources = Vec::new();
    let mut add = |name: String, folder: PathBuf| {
        let file = folder.join("component.json");
        if file.exists() {
            sources.push(Source { name: format!("components/{name}/component.json"), content: Content::File(file) });
        }
    };
    for name in names_in(paths::components_dir(), true) {
        add(format!("bundled/{name}"), paths::components_dir().join(&name));
    }
    let store = downloads_folder();
    for name in names_in(&store, true) {
        for commit in names_in(&store.join(&name), true) {
            add(format!("downloaded/{name}/{commit}"), store.join(&name).join(&commit));
        }
    }
    sources
}

/// The last week of the manager's own log.
fn manager_logs() -> Vec<Source> {
    let folder = logger::directory();
    let mut names = names_in(&folder, false);
    names.retain(|name| name.starts_with("manager-") && name.ends_with(".log"));
    let recent = names.split_off(names.len().saturating_sub(7));
    recent.into_iter().map(|name| Source { content: Content::File(folder.join(&name)), name: format!("manager/logs/{name}") }).collect()
}

/// The package each loader reads now, or why it cannot be read.
fn active_components() -> Map<String, Value> {
    let describe = |component: &Component| {
        let state = match active_package(*component) {
            Ok((bundle, is_downloaded)) => json!({
                "version": bundle.manifest.version,
                "sourceCommit": bundle.manifest.source_commit,
                "origin": if is_downloaded { "downloaded" } else { "bundled" },
            }),
            Err(error) => json!({ "error": error_code(&error).map_or_else(|| format!("{error:#}"), str::to_owned) }),
        };
        (component.package_name().to_owned(), state)
    };
    Component::ALL.iter().map(describe).collect()
}

fn graphics_cards() -> Vec<Value> {
    let hex = |id: u32| format!("0x{id:04x}");
    let cards = gpu_memory::adapters().into_iter().enumerate();
    cards
        .map(|(index, card)| {
            let vendor = match card.vendor_id {
                NVIDIA => "NVIDIA".to_owned(),
                AMD => "AMD".into(),
                INTEL => "Intel".into(),
                other => hex(other),
            };
            json!({ "vendor": vendor, "name": card.name, "deviceId": hex(card.device_id), "driverVersion": card.driver_version, "active": index == 0 })
        })
        .collect()
}

fn system() -> Value {
    let mut locale = [0; 85];
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: both structures are ours, and the second has its size set.
    let length = unsafe {
        let _ = GlobalMemoryStatusEx(&mut memory);
        GetUserDefaultLocaleName(&mut locale)
    };
    let windows = Key::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let text = |name: &str| windows.as_ref().and_then(|key| key.string(name)).unwrap_or_default();
    let revision = windows.as_ref().and_then(|key| key.number("UBR")).unwrap_or_default();
    json!({
        "platform": "win32",
        "release": format!("10.0.{}.{revision}", text("CurrentBuildNumber")),
        "version": format!("{} {}", text("ProductName"), text("DisplayVersion")),
        "arch": env::consts::ARCH,
        "locale": String::from_utf16_lossy(&locale[..(length.max(1) - 1) as usize]),
        "memoryGB": (memory.ullTotalPhys as f64 / f64::from(1 << 30)).round() as u64,
        "elevated": is_process_elevated(),
    })
}

fn summary() -> Map<String, Value> {
    let config = config::current();
    let games: Vec<Value> = config
        .games()
        .iter()
        .map(|game| {
            json!({
                "id": game.id(),
                "loaders": game_loaders(&game.id()).iter().map(|loader| loader.id).collect::<Vec<_>>(),
                "currentLoader": current_primary_loader(game).map(|loader| loader.id),
                "disabledLoaders": game.get::<Vec<String>>("disabledLoaders"),
                "launchMode": game.value("launchMode"),
            })
        })
        .collect();
    let summary = json!({
        "generatedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        "app": { "version": env!("CARGO_PKG_VERSION"), "packaged": paths::repository().is_none(), "interface": "gpui" },
        "system": system(),
        "gpu": graphics_cards(),
        "activeGameId": config.active_game_id(),
        "games": games,
        "components": active_components(),
        "paths": {
            "dataRoot": paths::data_root(),
            "userData": paths::profile_dir(),
            "downloadCache": market::settings::cache_dir(),
            "executable": env::current_exe().unwrap_or_default(),
        },
    });
    match summary {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// Asks where to save the package and writes it. Nothing when the dialog was closed.
pub fn export() -> Result<Option<ExportedDiagnostics>> {
    let name = format!("{}-diagnostics-{}.zip", crate::APP_NAME, Utc::now().format("%Y%m%d-%H%M%S"));
    let options = PickOptions {
        title: t!("settings.maintenance.diagnosticsSaveTitle"),
        default_path: Some(super::windows::downloads_folder().join(name)),
        filters: vec![FileFilter { name: "ZIP".into(), extensions: vec!["zip".into()] }],
    };
    let Some(path) = dialogs::save_file(&options) else { return Ok(None) };
    let redactor = Redactor::new(&Identity::read());
    let config = describe_config(config::current().fields());
    let mut sources = vec![Source { name: "manager/config.json".into(), content: Content::Json(config) }];
    logger::history().flush();
    sources.extend(manager_logs());
    sources.extend(loader_sources());
    sources.extend(component_sources());
    let package = build(sources, summary(), &redactor, TAIL_BYTES)?;
    fs::write(&path, &package.bytes).with_context(|| path.display().to_string())?;
    info!("[Diagnostics] Exported {} files", package.files.len());
    Ok(Some(ExportedDiagnostics { path, file_count: package.files.len(), bytes: package.bytes.len() as u64 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redactor() -> Redactor {
        Redactor::new(&Identity {
            home: r"C:\Users\Alice Wong".into(),
            users: vec!["Alice Wong".into(), "alicew".into()],
            hosts: vec!["DESKTOP-7F3K2Q".into()],
            secrets: vec!["6c1d0f4e-9a2b-4c3d-8e7f-001122334455".into()],
        })
    }

    #[test]
    fn personal_data_goes_and_loader_counters_stay() {
        let input = [
            r"Loading C:\Users\Alice Wong\AppData\Roaming\QAQ-Revival\config.json and c:/users/alice wong/Desktop/mod.zip",
            r#"{"modsPath": "C:\\Users\\Alice Wong\\Mods", "other": "D:\\Users\\bob\\x"}"#,
            "machine DESKTOP-7F3K2Q user alicew mail alice.wong@example.com",
            "GET https://qaqm.top/api/startup-notice?client=6c1d0f4e-9a2b-4c3d-8e7f-001122334455&lang=zh",
            "proxy http://bob:hunter2@10.0.0.2:8080/ and https://mega.nz/file/AbCd#k3yMaterial",
            "Authorization: Bearer abcdefghijklmnop",
            "Cookie: session=abc; cf_clearance=xyz",
            "token=15 async=1 request=00000 token=ghp_0123456789abcdefghijABCDEFGHIJ",
            r#"api_key = "sk-live-0123456789abcdef" "password":"p@ss word" uid=1234567890 UID controls requested=31"#,
            "clientId 6c1d0f4e-9a2b-4c3d-8e7f-001122334455",
            "-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY----- 'phone': '555 0100'",
        ]
        .join("\n");
        let output = redactor().text(&input);
        for secret in [
            "Alice", "alice", "bob", "DESKTOP-7F3K2Q", "example.com", "hunter2", "k3yMaterial", "abcdefghijklmnop", "cf_clearance=xyz",
            "ghp_", "sk-live", "p@ss", "1234567890", "6c1d0f4e", "lang=zh", "abc\n", "555",
        ] {
            assert!(!output.contains(secret), "{secret} survived:\n{output}");
        }
        for kept in [
            r"%USERPROFILE%\AppData\Roaming\QAQ-Revival\config.json",
            r"D:\\Users\\<user>\\x",
            "machine <host> user <user> mail <email>",
            "token=15 async=1 request=00000",
            "UID controls requested=31",
            "https://qaqm.top/api/startup-notice?client=<redacted>",
        ] {
            assert!(output.contains(kept), "{kept} is gone:\n{output}");
        }
    }

    #[test]
    fn settings_are_kept_by_name_and_large_maps_counted() {
        let config = json!({
            "language": "zh-CN", "clientId": "secret-client", "serverUrl": "https://user:pw@example.com", "newSecretSetting": "abc",
            "modsPath": r"C:\Users\Alice Wong\Mods",
            "games": [{ "id": "endfield", "primaryLoader": "efmr", "launchArgs": "-force-d3d11 -token abcdef --popupwindow", "future": 1 }],
            "characterUsage": { "a": 1, "b": 2 },
            "modAddedAt": { "game:endfield": { "x/y": 1, "x/z": 2 } },
            "persistBridgeTracking": { r"c:\users\alice wong\efmi": { "enabledStateFiles": ["a", "b"], "recentStateFiles": ["a"] } }
        });
        let result = redactor().value(&describe_config(config.as_object().unwrap()));
        assert_eq!(result["modsPath"], r"%USERPROFILE%\Mods");
        assert_eq!(result["games"][0]["launchSwitches"], json!(["-force-d3d11", "-token", "--popupwindow"]));
        assert_eq!(result["games"][0]["omittedFields"], json!(["future"]));
        assert_eq!(result["counts"]["characterUsage"], 2);
        assert_eq!(result["counts"]["modAddedAt"], json!({ "game:endfield": 2 }));
        assert_eq!(
            result["counts"]["persistBridgeTracking"].as_object().unwrap().values().next(),
            Some(&json!({ "enabledStateFiles": 2, "recentStateFiles": 1 }))
        );
        assert_eq!(result["omittedFields"], json!(["clientId", "serverUrl", "newSecretSetting"]));
        let text = js::stringify(&result);
        for secret in ["secret-client", "pw@", "abcdef", "lice", "x/y"] {
            assert!(!text.contains(secret), "{secret} survived");
        }
    }

    #[test]
    fn the_system_is_described() {
        let system = system();
        let release: Vec<_> = system["release"].as_str().unwrap().split('.').map(str::parse::<u32>).collect();
        assert!(release.len() == 4 && release.iter().all(Result::is_ok) && release[2].as_ref().is_ok_and(|build| *build >= 10240));
        assert!(system["memoryGB"].as_u64().unwrap() > 0 && system["version"].as_str().unwrap().starts_with("Windows"));
    }

    #[test]
    fn a_large_log_gives_its_last_whole_lines() {
        let folder = tempfile::tempdir().unwrap();
        let lines: Vec<String> = (0..4000).map(|index| format!("line {index} 日志")).collect();
        let file = folder.path().join("big.log");
        fs::write(&file, lines.join("\n") + "\n").unwrap();
        let tail = read_tail(&file, 4096).unwrap();
        assert!(tail.truncated && tail.text.len() <= 4096 && tail.text.starts_with("line ") && tail.text.ends_with("line 3999 日志\n"));
        let wide: Vec<u8> = format!("\u{feff}{}", lines.join("\r\n")).encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(&file, wide).unwrap();
        let tail = read_tail(&file, 1001).unwrap();
        assert!(tail.truncated && tail.text.starts_with("line ") && tail.text.ends_with("line 3999 日志"));
        fs::write(&file, "\u{feff}whole\n").unwrap();
        assert_eq!(read_tail(&file, 4096).unwrap().text, "whole\n");
    }

    #[test]
    fn the_package_notes_what_is_cut_or_missing() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("efmr.log");
        fs::write(&log, format!("EFMR ready\n{}\nopened C:\\Users\\Alice Wong\\efmr.log\n", "x".repeat(200))).unwrap();
        let sources = vec![
            Source { name: "loaders/EFMR/efmr.log".into(), content: Content::File(log.clone()) },
            Source { name: "loaders/EFF/eff_log.txt".into(), content: Content::File(folder.path().join("missing.txt")) },
            Source { name: "manager/config.json".into(), content: Content::Json(json!({ "modsPath": r"C:\Users\Alice Wong\Mods" })) },
        ];
        let package = build(sources, Map::new(), &redactor(), 64).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(package.bytes)).unwrap();
        let mut read = |name: &str| std::io::read_to_string(archive.by_name(name).unwrap()).unwrap();
        let cut = fs::metadata(&log).unwrap().len();
        assert_eq!(
            read("loaders/EFMR/efmr.log"),
            format!("[Only the last 64 bytes of {cut} are included]\nopened %USERPROFILE%\\efmr.log\n")
        );
        assert!(read("manager/config.json").contains(r"%USERPROFILE%\\Mods"));
        let summary: Value = serde_json::from_str(&read("summary.json")).unwrap();
        assert_eq!(summary["files"][0]["truncatedFrom"], cut);
        assert_eq!(summary["missing"], json!(["loaders/EFF/eff_log.txt"]));
        assert_eq!(package.files, ["loaders/EFMR/efmr.log", "manager/config.json", "summary.json"]);
    }
}
