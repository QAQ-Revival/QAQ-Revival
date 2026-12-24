//! The files a loader keeps its variables in: reading what the game saved, and handing back what
//! the loader dropped.
//!
//! 3DMigoto forgets the variables of disabled Mods the next time it saves. What it forgot is kept
//! as the *dormant* layer. EFMR's own values are the *native* layer; one it does not have falls
//! through to the shared one.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write as _,
    sync::{LazyLock, Mutex, PoisonError},
};

use regex::Regex;
use rusqlite::{OptionalExtension as _, params};

use super::{layout, manager::Scope, migration};
use crate::{
    mods::{source_links, store},
    prelude::*,
    support::js,
};

/// The values of one namespace by variable, in the order they were read.
pub(super) type Values = Map<String, Value>;

/// Where a value was saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Layer {
    /// The file every loader reads.
    Shared,
    /// EFMR's own file.
    Native,
    /// What the shared file no longer has.
    Dormant,
}

impl Layer {
    pub const ALL: [Self; 3] = [Self::Shared, Self::Native, Self::Dormant];

    pub fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Native => "native",
            Self::Dormant => "dormant",
        }
    }
}

/// The error of files or values that changed under the manager's hands.
pub(super) fn conflict() -> Error {
    Error::msg(t!("backend.persistManager.conflict"))
}

/// Tells one state of a file from another, as the Electron manager does: `ino:size:mtimeNs:ctimeNs`.
/// Empty when there is no file.
pub(super) fn version(file: &Path) -> Result<String> {
    match fs::symlink_metadata(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error).with_context(|| file.display().to_string()),
        Ok(data) => ensure!(data.is_file(), "Invalid loader file: {}", file.display()),
    }
    // A file that cannot be told apart must not pass for a missing one, which may be written anew.
    let stamp = source_links::file_stamp(file).ok_or_else(conflict)?;
    Ok(stamp.split_once(':').ok_or_else(conflict)?.1.to_owned())
}

/// The files the loader of this library saves variables in.
pub(super) fn runtime_files(scope: &Scope) -> Result<Vec<(Layer, PathBuf)>> {
    let Some(root) = &scope.root else { return Ok(Vec::new()) };
    let user = user_config(&root.join("d3dx.ini"))?;
    // A path from the loader's settings must not turn a reset into a write to a Mod or any other file.
    let lower = user.to_lowercase();
    let is_plain = Path::new(&user).file_name().is_some_and(|name| name == user.as_str()) && !user.contains(':');
    if !is_plain || !lower.ends_with(".ini") || lower == "d3dx.ini" || lower == "efmr-user.ini" {
        return Err(conflict());
    }
    let mut files = vec![(Layer::Shared, root.join(user))];
    // Only EFMR's own folder has this file. Elsewhere the native values stay as they were.
    if scope.game_id == crate::games::definitions::ENDFIELD && root.join("efmr.dll").exists() {
        files.push((Layer::Native, root.join("efmr-user.ini")));
    }
    Ok(files)
}

/// The name of the file variables are saved in, `user_config` of `d3dx.ini`.
fn user_config(ini: &Path) -> Result<String> {
    type Known = HashMap<PathBuf, (String, String)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    static USER_CONFIG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?im)^[ \t]*user_config[ \t]*=[ \t]*([^;\r\n]+)").expect("valid pattern"));
    let stamp = version(ini)?;
    if let Some((known, user)) = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).get(ini)
        && *known == stamp
    {
        return Ok(user.clone());
    }
    let configured = if stamp.is_empty() {
        None
    } else {
        let bytes = fs::read(ini)?;
        USER_CONFIG.captures(&String::from_utf8_lossy(&bytes)).map(|found| found[1].trim().to_owned())
    };
    let user = configured.filter(|name| !name.is_empty()).unwrap_or_else(|| "d3dx_user.ini".to_owned());
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner).insert(ini.to_owned(), (stamp, user.clone()));
    Ok(user)
}

/// The text of a file and the version it was read in.
pub(super) struct Stable {
    pub before: String,
    pub text: String,
}

/// Reads a file nobody writes to meanwhile. One that is not UTF-8 is refused, because writing it
/// back would change it. A missing file is empty.
pub(super) fn read_stable(file: &Path) -> Result<Stable> {
    let before = version(file)?;
    let bytes = if before.is_empty() { Vec::new() } else { fs::read(file)? };
    if version(file)? != before {
        return Err(conflict());
    }
    Ok(Stable { before, text: String::from_utf8(bytes).map_err(|_| conflict())? })
}

/// Replaces a file in one step, unless it changed since `expected`.
pub(super) fn replace(file: &Path, text: &str, expected: &str) -> Result<()> {
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(name);
    let result = (|| {
        let mut output = OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        output.write_all(text.as_bytes())?;
        output.sync_all()?;
        drop(output);
        if version(file)? != expected {
            return Err(conflict());
        }
        Ok(fs::rename(&temporary, file)?)
    })();
    let _ = fs::remove_file(&temporary);
    result.with_context(|| file.display().to_string())
}

/// JavaScript counts a byte order mark as white space, and the first line may start with one.
fn is_space(letter: char) -> bool {
    letter.is_whitespace() || letter == '\u{feff}'
}

/// A saved value, `$\namespace\name = value`.
pub(super) struct Assignment {
    pub namespace: String,
    pub name: String,
    pub value: String,
}

pub(super) fn assignment(line: &str) -> Option<Assignment> {
    static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\s*\$\\(.+)\\([a-z_][A-Za-z0-9_]*)[ \t]*=[ \t]*([^;\r\n]+?)[ \t]*(?:;.*)?$").expect("valid pattern")
    });
    let found = ASSIGNMENT.captures(line.trim_start_matches(is_space))?;
    Some(Assignment {
        namespace: found[1].to_lowercase(),
        name: found[2].to_lowercase(),
        value: found[3].trim().to_owned(),
    })
}

/// Whether the lines after this one hold constants, when the line starts a section.
pub(super) fn starts_section(line: &str) -> Option<bool> {
    let header = line.trim_start_matches(is_space);
    header.starts_with('[').then(|| header.get(..11).is_some_and(|start| start.eq_ignore_ascii_case("[Constants]")))
}

fn parse(text: &str) -> HashMap<String, Values> {
    let mut groups: HashMap<String, Values> = HashMap::new();
    let mut active = true;
    for line in text.lines() {
        active = starts_section(line).unwrap_or(active);
        if let Some(found) = assignment(line).filter(|_| active) {
            groups.entry(found.namespace).or_default().insert(found.name, found.value.into());
        }
    }
    groups
}

pub(super) fn save_layer(scope: &Scope, layer: Layer, namespace: &str, values: &Values, now: i64) -> Result<()> {
    store::with(|db| {
        if values.is_empty() {
            db.prepare_cached("DELETE FROM layers WHERE scope=? AND layer=? AND ns=?")?
                .execute([&scope.key, layer.name(), namespace])?;
        } else {
            db.prepare_cached(
                "INSERT INTO layers VALUES (?,?,?,?,?) ON CONFLICT(scope,layer,ns) DO UPDATE SET
                 content=excluded.content,modified=excluded.modified WHERE content<>excluded.content",
            )?
            .execute(params![scope.key, layer.name(), namespace, js::stringify(values), now])?;
        }
        Ok(())
    })
}

pub(super) fn layer_values(scope: &Scope, layer: Layer, namespace: &str) -> Result<Values> {
    let content: Option<String> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT content FROM layers WHERE scope=? AND layer=? AND ns=?")?
            .query_row([&scope.key, layer.name(), namespace], |row| row.get(0))
            .optional()?)
    })?;
    Ok(content.map(|text| serde_json::from_str(&text)).transpose()?.unwrap_or_default())
}

fn marker(layer: Layer) -> String {
    format!("file:{}", layer.name())
}

fn fingerprint(file: &Path, version: &str) -> String {
    format!("{}|{version}", file.to_string_lossy())
}

/// Whether every file is as it was when it was last read.
pub(super) fn is_synced(scope: &Scope) -> Result<bool> {
    for (layer, file) in runtime_files(scope)? {
        if store::text(&scope.key, &marker(layer))? != Some(fingerprint(&file, &version(&file)?)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Reads what the game saved since. The files are not changed.
pub(super) fn sync(scope: &Scope) -> Result<()> {
    for (layer, file) in runtime_files(scope)? {
        if store::text(&scope.key, &marker(layer))? == Some(fingerprint(&file, &version(&file)?)) {
            continue;
        }
        let Stable { before, text } = read_stable(&file)?;
        let mut groups = parse(&text);
        let now = chrono::Utc::now().timestamp_millis();
        store::transaction(|| {
            if version(&file)? != before {
                return Err(conflict());
            }
            keep_dropped(scope, layer, &mut groups, now)?;
            for (namespace, values) in &groups {
                save_layer(scope, layer, namespace, values, now)?;
                revive(scope, namespace, values)?;
            }
            store::set(&scope.key, &marker(layer), fingerprint(&file, &before))
        })?;
    }
    Ok(())
}

/// Compares the saved layer with the file. Values the shared file lost go to the dormant layer;
/// namespaces without a change are taken out of `groups`.
fn keep_dropped(scope: &Scope, layer: Layer, groups: &mut HashMap<String, Values>, now: i64) -> Result<()> {
    let known: Vec<(String, String)> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT ns,content FROM layers WHERE scope=? AND layer=?")?
            .query_map([&scope.key, layer.name()], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    for (namespace, content) in known {
        let next = groups.get(&namespace);
        if next.is_some_and(|next| js::stringify(next) == content) {
            groups.remove(&namespace);
            continue;
        }
        if layer == Layer::Shared {
            let mut lost: Values = serde_json::from_str(&content)?;
            lost.retain(|name, _| next.is_none_or(|next| !next.contains_key(name)));
            if !lost.is_empty() {
                let mut dormant = layer_values(scope, Layer::Dormant, &namespace)?;
                dormant.extend(lost);
                save_layer(scope, Layer::Dormant, &namespace, &dormant, now)?;
            }
        }
        if next.is_none() {
            save_layer(scope, layer, &namespace, &Values::new(), now)?;
        }
    }
    Ok(())
}

/// A state the user removed comes back once the game saved a value it declares.
fn revive(scope: &Scope, namespace: &str, values: &Values) -> Result<()> {
    store::with(|db| {
        let removed: Vec<(String, String)> = db
            .prepare_cached("SELECT id,defaults FROM states WHERE scope=? AND ns=? AND removed<>0")?
            .query_map([&scope.key, namespace], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, defaults) in removed {
            let defaults: Values = serde_json::from_str(&defaults)?;
            if defaults.keys().any(|name| values.contains_key(name)) {
                db.prepare_cached("UPDATE states SET removed=0 WHERE scope=? AND id=?")?.execute([&scope.key, &id])?;
            }
        }
        Ok(())
    })
}

/// Writes what the loader includes: the files of older managers, and the values of enabled Mods
/// it dropped while they were off.
pub(super) fn publish(scope: &Scope, enabled: bool) -> Result<()> {
    let (Some(root), Some(mods)) = (&scope.root, &scope.mods) else { return Ok(()) };
    let folder = layout::bridge_dir(root);
    if !mods.exists() || !root.join("d3dx.ini").exists() && !folder.exists() {
        return Ok(());
    }
    if fs::symlink_metadata(&folder).is_ok_and(|data| data.file_type().is_symlink()) {
        return Err(conflict());
    }
    layout::ensure_bridge_dir(root)?;
    let target = folder.join(layout::ACTIVE_INCLUDE_FILE);
    let current = read_stable(&target)?;
    // Old Mods rely on the declarations of these files. Their order, unknown lines and even files
    // no Mod uses any more stay.
    let mut content = current.text.clone();
    let file_name = |path: &str| path.trim().rsplit(['\\', '/']).next().unwrap_or_default().to_owned();
    let included: HashSet<String> =
        content.lines().filter_map(layout::included).map(|name| file_name(name).to_lowercase()).collect();
    let bridges: Vec<String> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT name FROM states WHERE scope=? AND kind='bridge' ORDER BY name")?
            .query_map([&scope.key], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    for name in bridges {
        let base = file_name(&name);
        if included.contains(&base.to_lowercase()) || !root.join(&name).exists() {
            continue;
        }
        let relative = relative_to_bridge_dir(&name);
        content.push_str(&format!("\n[{}]\ninclude = {relative}\n", layout::state_include_section(&base)));
    }
    // One more file is enough for the variables Mods declare themselves. Names the loader saved
    // are never written there.
    let supplemental = folder.join("qaqr_saved.ini");
    let mut values = if enabled { dormant_values(scope, mods)? } else { Vec::new() };
    values.sort_by_key(|line| line.encode_utf16().collect::<Vec<_>>());
    let old = read_stable(&supplemental)?;
    let next = if values.is_empty() { String::new() } else { format!("[Constants]\n{}\n", values.join("\n")) };
    if old.text != next {
        replace(&supplemental, &next, &old.before)?;
    }
    let names_it = |line| layout::included(line).is_some_and(|name| name.eq_ignore_ascii_case("qaqr_saved.ini"));
    if !next.is_empty() && !content.lines().any(names_it) {
        content = layout::ensure_include_entry(&content, "IncludeQAQRSaved", "qaqr_saved.ini");
    }
    if current.before.is_empty() || current.text != content {
        replace(&target, &content, &current.before)?;
    }
    Ok(())
}

/// The path of a file below the loader's folder, seen from the manager's folder in it.
fn relative_to_bridge_dir(name: &str) -> String {
    let name = name.replace('/', "\\");
    match name.split_once('\\') {
        Some((first, rest)) if first.eq_ignore_ascii_case(layout::BRIDGE_DIR) => rest.to_owned(),
        _ => format!("..\\{name}"),
    }
}

/// The lines for variables of enabled Mods whose value the loader does not have.
fn dormant_values(scope: &Scope, mods: &Path) -> Result<Vec<String>> {
    struct Row {
        namespace: String,
        name: String,
        defaults: String,
        dormant: Option<String>,
        source: String,
    }
    let legacy = migration::legacy_fallbacks(scope)?;
    let rows: Vec<Row> = store::with(|db| {
        Ok(db
            .prepare_cached(
                "SELECT s.ns,s.name,s.defaults,d.content,b.source FROM states s LEFT JOIN layers d ON
                 d.scope=s.scope AND d.layer='dormant' AND d.ns=s.ns JOIN bindings b ON b.scope=s.scope AND b.id=s.id
                 WHERE s.scope=? AND s.removed=0 AND s.kind='local'",
            )?
            .query_map([&scope.key], |row| {
                Ok(Row {
                    namespace: row.get(0)?,
                    name: row.get(1)?,
                    defaults: row.get(2)?,
                    dormant: row.get(3)?,
                    source: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    for row in rows {
        let fallback = legacy.get(&row.name);
        if row.dormant.is_none() && fallback.is_none() || !mods.join(migration::without_prefixes(&row.source)).exists() {
            continue;
        }
        let live = layer_values(scope, Layer::Shared, &row.namespace)?;
        let declared: Values = serde_json::from_str(&row.defaults)?;
        let mut values = fallback.cloned().unwrap_or_default();
        values.extend(row.dormant.map(|text| serde_json::from_str::<Values>(&text)).transpose()?.unwrap_or_default());
        for (name, value) in values {
            let key = format!("$\\{}\\{name}", row.namespace);
            let Some(value) = value.as_str().filter(|value| is_number(value)) else { continue };
            let is_plain = !key.contains(['\r', '\n', ';', '=', '[', ']']);
            if is_plain && declared.contains_key(&name) && !live.contains_key(&name) && seen.insert(key.clone()) {
                lines.push(format!("{key} = {value}"));
            }
        }
    }
    Ok(lines)
}

/// Whether JavaScript's `Number` reads a finite number, which is what may be written to the loader.
pub(super) fn is_number(value: &str) -> bool {
    let value = value.trim();
    let decimal = value.bytes().all(|letter| letter.is_ascii_digit() || b"+-.eE".contains(&letter));
    !value.is_empty() && decimal && value.parse::<f64>().is_ok_and(f64::is_finite)
}
