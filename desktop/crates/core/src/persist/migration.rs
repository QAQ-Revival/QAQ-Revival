//! Reads what older managers and the Mods' scripts say about remembered values.
//!
//! Everything is imported once and the originals stay as they are. A backup file describes an
//! older script, not the one the loader reads now, so it is only kept.

use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use indexmap::IndexMap;
use regex::Regex;
use rusqlite::params;

use super::{
    ini, layout,
    manager::Scope,
    runtime::{Values, is_number},
};
use crate::{
    characters::shelves,
    mods::{metadata::TAGS_SOURCE, preview_gallery, store},
    prelude::*,
    support::{js, json_store},
};

/// Set once the library of a scope was read.
pub(super) const IMPORTED: &str = "imported";

/// Files older managers and repair programs left beside scripts. They are moved to the store and
/// are not part of a package.
static SIDECAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\.qaqm-persistbak|\.qaqm-inibak-\d{8}-\d{6}(?:-[\da-f]+)*|_\d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?:\.\d{3})?\.bak)$|^\.qaqr-preview\.json$|^\.qaqm-dx12-pak\.json$")
        .expect("valid pattern")
});

pub fn is_sidecar(file_name: &str) -> bool {
    SIDECAR.is_match(file_name)
}

fn is_script(file_name: &str) -> bool {
    let extension = file_name.rsplit_once('.').map_or("", |(_, extension)| extension);
    ["ini", "vkini", "efvk", "efpart"].iter().any(|known| extension.eq_ignore_ascii_case(known))
}

/// A script's path as states name it: without `DISABLED_`, with backslashes, in lower case.
fn canonical(path: &str) -> String {
    ini::normalize_relative_path(path).to_lowercase()
}

/// A script's path once its Mod is enabled.
pub(super) fn without_prefixes(source: &str) -> String {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|/)DISABLED_").expect("valid pattern"));
    PREFIX.replace_all(source, "$1").into_owned()
}

fn bridge_id(file_name: &str) -> String {
    format!("bridge:{}", file_name.to_lowercase())
}

/// Entries of a folder, none when it does not exist. A link in the place of a folder is refused.
fn children(dir: &Path) -> Result<Vec<fs::DirEntry>> {
    let missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    match fs::symlink_metadata(dir) {
        Err(error) if missing(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| dir.display().to_string()),
        Ok(data) => ensure!(!data.file_type().is_symlink(), "Linked state directory: {}", dir.display()),
    }
    let entries = fs::read_dir(dir).and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
    entries.with_context(|| dir.display().to_string())
}

/// Visits every file below a folder.
fn walk(dir: &Path, visit: &mut dyn FnMut(PathBuf, String)) -> Result<()> {
    for entry in children(dir)? {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), visit)?;
        } else if kind.is_file() {
            visit(entry.path(), entry.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(())
}

fn defaults(script: &str) -> Values {
    ini::parse_declarations(script).into_iter().map(|item| (item.normalized_name, item.default_value.into())).collect()
}

fn modified_ms(file: &Path) -> i64 {
    let time = fs::metadata(file).and_then(|data| data.modified()).unwrap_or(UNIX_EPOCH);
    let since = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    i64::try_from((since.as_micros() + 500) / 1000).unwrap_or_default()
}

struct State<'a> {
    id: &'a str,
    kind: &'a str,
    name: &'a str,
    namespace: &'a str,
    values: &'a Value,
    modified: i64,
}

/// Adds a state. One a Mod declares takes the defaults of its new version.
fn insert(scope: &Scope, state: State) -> Result<()> {
    let State { id, kind, name, namespace, values, modified } = state;
    store::with(|db| {
        db.prepare_cached(
            "INSERT INTO states(scope,id,kind,name,ns,defaults,modified) VALUES(?,?,?,?,?,?,?)
             ON CONFLICT(scope,id) DO UPDATE SET defaults=excluded.defaults,modified=excluded.modified
             WHERE states.defaults<>excluded.defaults AND states.kind='local'",
        )?
        .execute(params![scope.key, id, kind, name, namespace, js::stringify(values), modified])?;
        Ok(())
    })
}

pub(super) fn conflict_field(id: &str) -> String {
    format!("conflict:{id}")
}

/// Reads the state files of older managers. The newest folder counts; both versions of a file
/// that differs between them are kept.
fn import_bridges(scope: &Scope, root: &Path) -> Result<()> {
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut namespaces: HashMap<String, String> = HashMap::new();
    let mark = |id: &str, name: &str| store::set(&scope.key, &conflict_field(id), name);
    for dir in [layout::state_dir(root), root.join("qaqm_cache"), root.to_owned()] {
        for entry in children(&dir)? {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if !entry.file_type()?.is_file() || !layout::is_state_file(&file_name) {
                continue;
            }
            let file = entry.path();
            let bytes = fs::read(&file)?;
            let id = bridge_id(&file_name);
            let name = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().into_owned();
            let hash = store::archive(&scope.key, &name, &bytes)?;
            if let Some(first) = seen.get(&id) {
                if *first != hash {
                    mark(&id, &name)?;
                }
                continue;
            }
            seen.insert(id.clone(), hash);
            let content = String::from_utf8_lossy(&bytes);
            let namespace = ini::parse_namespace(&content).unwrap_or_default().to_lowercase();
            if !namespace.starts_with("qaqm\\persist\\") {
                mark(&id, &name)?;
                continue;
            }
            if let Some(other) = namespaces.get(&namespace) {
                mark(&id, &name)?;
                mark(other, &name)?;
                continue;
            }
            namespaces.insert(namespace.clone(), id.clone());
            let values = Value::Object(defaults(&content));
            let modified = modified_ms(&file);
            insert(scope, State { id: &id, kind: "bridge", name: &name, namespace: &namespace, values: &values, modified })?;
        }
    }
    Ok(())
}

/// The first managers kept values by Mod name in one JSON file of the profile.
fn import_legacy(scope: &Scope) -> Result<()> {
    let file = scope.profile.join("mod-persist-state.json");
    let copying = scope.profile.join("mod-persist-state.json.copying").exists();
    if file.exists() || copying {
        let source: Value = json_store::read(&file)?;
        let bytes = if copying { js::stringify(&source).into_bytes() } else { fs::read(&file)? };
        store::archive(&scope.key, "legacy/mod-persist-state.json", &bytes)?;
        for legacy in &scope.legacy_scopes {
            for (name, record) in source["scopes"][legacy].as_object().into_iter().flatten() {
                let time = ["updatedAt", "savedAt", "lastRestoredAt"].iter().find_map(|field| record[field].as_str());
                let modified = time.and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok());
                insert(scope, State {
                    id: &format!("legacy:{}", js::stringify(&[legacy, name])),
                    kind: "legacy",
                    name,
                    namespace: "",
                    values: record,
                    modified: modified.map_or(0, |time| time.timestamp_millis()),
                })?;
            }
        }
    }
    if store::get("profile", "backups")?.is_none() {
        let previous = scope.profile.join("persist-state-backups");
        let mut files = Vec::new();
        walk(&previous, &mut |file, _| files.push(file))?;
        for file in files {
            let name = file.strip_prefix(&previous).unwrap_or(&file).to_string_lossy().into_owned();
            store::archive("profile", &name, &fs::read(&file)?)?;
        }
        store::set("profile", "backups", 1)?;
    }
    Ok(())
}

/// A file of a Mod that says something about its variables, or that is kept.
struct Indexed {
    file: PathBuf,
    /// Path parts below the library.
    parts: Vec<String>,
    /// How many of them lead to the Mod's folder.
    depth: usize,
    content: Content,
}

enum Content {
    Script(ScriptInfo),
    /// Kept in the store.
    Kept(Vec<u8>),
}

struct ScriptInfo {
    declared: Values,
    namespace: Option<String>,
    /// State files the script says it is hosted by.
    hosts: Vec<String>,
    /// State files it reads values from.
    references: Vec<String>,
    modified: i64,
}

fn read_script(file: &Path) -> Result<ScriptInfo> {
    static HOST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^[ \t]*;[ \t]*Persisted state is hosted by[ \t]+(qaqm_state_[A-Za-z0-9_.-]+\.ini)").expect("valid pattern")
    });
    static REFERENCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\$\\QAQM\\Persist\\Bridge_([\da-f]+)\\").expect("valid pattern"));
    let bytes = fs::read(file).with_context(|| file.display().to_string())?;
    let content = String::from_utf8_lossy(&bytes);
    Ok(ScriptInfo {
        declared: defaults(&content),
        namespace: ini::parse_namespace(&content),
        hosts: HOST.captures_iter(&content).map(|found| bridge_id(&found[1])).collect(),
        references: REFERENCE.captures_iter(&content).map(|found| bridge_id(&format!("qaqm_state_{}.ini", &found[1]))).collect(),
        modified: modified_ms(file),
    })
}

/// Reads the scripts below a folder of the library and binds the states they use to their Mods.
pub(super) fn index_directory(scope: &Scope, dir: &Path) -> Result<()> {
    let Some(mods) = scope.mods.as_deref().filter(|_| dir.exists()) else { return Ok(()) };
    let mut files = Vec::new();
    walk(dir, &mut |file, name| {
        if is_script(&name) || is_sidecar(&name) || name.eq_ignore_ascii_case("tags.json") {
            files.push((file, name));
        }
    })?;
    let sorted = shelves::is_sorted(mods);
    let mut index = Index { scope, mods, sorted, mapped: HashSet::new(), locals: IndexMap::new(), references: IndexMap::new(), seen: HashSet::new() };
    // Many files, but not all of a library in memory.
    for chunk in files.chunks(512) {
        let readers: Vec<_> = chunk
            .iter()
            .filter_map(|(file, name)| {
                let relative = file.strip_prefix(mods).ok()?;
                let parts: Vec<String> = relative.iter().map(|part| part.to_string_lossy().into_owned()).collect();
                let depth = shelves::mod_depth(&parts, sorted);
                (parts.len() > depth).then_some((file, name, parts, depth))
            })
            .map(|(file, name, parts, depth)| {
                move || -> Result<Indexed> {
                    let content =
                        if is_script(name) { Content::Script(read_script(file)?) } else { Content::Kept(fs::read(file)?) };
                    Ok(Indexed { file: file.clone(), parts, depth, content })
                }
            })
            .collect();
        for indexed in task::parallel(readers, 8) {
            index.add(indexed?)?;
        }
    }
    index.finish()
}

/// Variables the scripts of one namespace declare.
struct Declared {
    logical: String,
    namespace: String,
    values: Values,
    modified: i64,
}

struct Index<'a> {
    scope: &'a Scope,
    mods: &'a Path,
    /// The library has tabs.
    sorted: bool,
    /// States that belong to a script.
    mapped: HashSet<String>,
    locals: IndexMap<String, Declared>,
    /// A menu can read values of hundreds of other scripts. The script that declares or hosts
    /// a state owns it; a reader does only when there is none, see [`Self::finish`].
    references: IndexMap<String, (String, String)>,
    /// Mods whose earlier bindings were dropped.
    seen: HashSet<String>,
}

impl Index<'_> {
    fn bind(&self, owner: &str, id: &str, source: &str) -> Result<()> {
        store::with(|db| {
            db.prepare_cached("INSERT OR IGNORE INTO bindings VALUES(?,?,?,?)")?.execute([&self.scope.key, owner, id, source])?;
            Ok(())
        })
    }

    fn add(&mut self, indexed: Indexed) -> Result<()> {
        let Indexed { file, parts, depth, content } = indexed;
        let folder = parts[..depth].iter().fold(self.mods.to_owned(), |path, part| path.join(part));
        let owner = store::owner(&folder);
        if self.seen.insert(owner.clone()) {
            store::with(|db| {
                db.prepare_cached("DELETE FROM bindings WHERE scope=? AND owner=?")?.execute([&self.scope.key, &owner])?;
                Ok(())
            })?;
        }
        let script = match content {
            Content::Script(script) => script,
            Content::Kept(bytes) => return keep(&owner, &parts[depth..], &bytes),
        };
        let source = parts.join("/");
        // Bridges were named after the path a script had before there were tabs. That still tells whose
        // they are.
        let former = parts[depth - 2..].iter().fold(self.mods.to_owned(), |path, part| path.join(part));
        for place in std::iter::once(file.as_path()).chain(self.sorted.then_some(former.as_path())) {
            let primary = bridge_id(&ini::bridge_descriptor(self.mods, place).state_file_name);
            let is_known = store::with(|db| {
                let mut statement = db.prepare_cached("SELECT 1 FROM states WHERE scope=? AND id=?")?;
                Ok(statement.exists([&self.scope.key, &primary])?)
            })?;
            if is_known {
                self.bind(&owner, &primary, &source)?;
                self.mapped.insert(primary);
            }
        }
        for id in script.hosts {
            self.bind(&owner, &id, &source)?;
            self.mapped.insert(id);
        }
        for id in script.references {
            self.references.entry(id).or_insert_with(|| (owner.clone(), source.clone()));
        }
        if script.declared.is_empty() {
            return Ok(());
        }
        let mut logical = canonical(&source);
        for native in [".efvk", ".vkini"] {
            if let Some(stem) = logical.strip_suffix(native) {
                logical = format!("{stem}.ini");
            }
        }
        let library = self.mods.file_name().unwrap_or_default().to_string_lossy();
        let namespace = script.namespace.unwrap_or_else(|| format!("{library}\\{logical}")).to_lowercase();
        let id = format!("local:{namespace}");
        self.bind(&owner, &id, &source)?;
        self.mapped.insert(id.clone());
        let empty = || Declared { logical, namespace, values: Values::new(), modified: 0 };
        let group = self.locals.entry(id).or_insert_with(empty);
        // A native entry may declare variables its INI counterpart does not have. The INI file's
        // defaults win where both do.
        let is_ini = file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ini"));
        if is_ini {
            group.values.extend(script.declared);
        } else {
            let known = std::mem::replace(&mut group.values, script.declared);
            group.values.extend(known);
        }
        group.modified = group.modified.max(script.modified);
        Ok(())
    }

    fn finish(self) -> Result<()> {
        for (id, group) in &self.locals {
            insert(self.scope, State {
                id,
                kind: "local",
                name: &group.logical,
                namespace: &group.namespace,
                values: &Value::Object(group.values.clone()),
                modified: group.modified,
            })?;
        }
        for (id, (owner, source)) in &self.references {
            let is_bound = self.mapped.contains(id)
                || store::with(|db| {
                    let mut statement = db.prepare_cached("SELECT 1 FROM bindings WHERE scope=? AND id=?")?;
                    Ok(statement.exists([&self.scope.key, id])?)
                })?;
            if !is_bound {
                self.bind(owner, id, source)?;
            }
        }
        Ok(())
    }
}

/// Keeps a file of a Mod that is no script. `parts` lead to it from the Mod's folder.
fn keep(owner: &str, parts: &[String], bytes: &[u8]) -> Result<()> {
    let hash = store::archive(owner, &parts.join("/"), bytes)?;
    let [name] = parts else { return Ok(()) };
    if name.eq_ignore_ascii_case("tags.json") {
        store::set(owner, TAGS_SOURCE, hash)?;
    } else if name.eq_ignore_ascii_case(preview_gallery::STATE_FILE) {
        // A broken file is only kept.
        let choice: Value = serde_json::from_slice(bytes).unwrap_or_default();
        if choice["version"] == 1
            && let Some(image) = choice["image"].as_str()
            && store::get(owner, "selection")?.is_none()
        {
            store::set(owner, "selection", image)?;
        }
    }
    Ok(())
}

/// Values of the first managers, by the script's path. One counts only where the installed script
/// declares the variable and the old records agree on it.
pub(super) fn legacy_fallbacks(scope: &Scope) -> Result<HashMap<String, Values>> {
    let records: Vec<(String, String)> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT name,defaults FROM states WHERE scope=? AND kind='legacy' AND removed=0")?
            .query_map([&scope.key], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    let mut found: HashMap<String, Values> = HashMap::new();
    for (name, record) in records {
        let record: Value = serde_json::from_str(&record)?;
        for file in record["files"].as_array().into_iter().flatten() {
            let path = file["relativeIniPath"].as_str().unwrap_or_default();
            let Some(saved) = file["variables"].as_object().filter(|_| !path.is_empty()) else { continue };
            let script = canonical(&format!("{name}/{path}"));
            let variables = found.entry(script.clone()).or_default();
            for (name, value) in saved {
                let field = name.strip_prefix('$').unwrap_or(name).to_lowercase();
                let text = text_of(value);
                let is_name = field.starts_with(|first: char| first.is_ascii_lowercase() || first == '_')
                    && field.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
                if !is_name || !is_number(&text) {
                    continue;
                }
                let differs = variables.get(&field).is_some_and(|known| known.as_str() != Some(&text));
                if differs {
                    store::set(&scope.key, &conflict_field(&format!("legacy-{script}")), field.as_str())?;
                }
                variables.insert(field, if differs { Value::Null } else { text.into() });
            }
        }
    }
    Ok(found)
}

/// A saved value as text; the first managers wrote numbers as well.
pub(super) fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().map(js::number).unwrap_or_default(),
        other => other.to_string(),
    }
}

/// Imports the library of a scope the first time. True when it did.
pub(super) fn migrate(scope: &Scope) -> Result<bool> {
    let is_imported = || Ok::<_, Error>(store::get(&scope.key, IMPORTED)?.is_some());
    if is_imported()? {
        return Ok(false);
    }
    store::transaction(|| {
        if is_imported()? {
            return Ok(false);
        }
        import_legacy(scope)?;
        if let (Some(mods), Some(root)) = (&scope.mods, &scope.root)
            && mods.exists()
        {
            import_bridges(scope, root)?;
            index_directory(scope, mods)?;
            store::set(&scope.key, IMPORTED, 1)?;
        }
        Ok(true)
    })
}
