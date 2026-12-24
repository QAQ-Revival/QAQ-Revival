//! `data\Manager\mods.sqlite`: what the manager keeps about each Mod outside its folder.
//!
//! Rows belong to an *owner*, the Mod's folder without `DISABLED_` (see [`owner`]), so switching a
//! Mod changes nothing here. The Electron manager reads and writes the same file.
//!
//! Every thread may call these functions. Calls made inside [`transaction`] on the same thread
//! belong to it, whichever module makes them.

use std::{
    cell::RefCell,
    fmt::Write as _,
    io::{Read as _, Write as _},
    rc::Rc,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rusqlite::{
    Connection, OptionalExtension as _, ToSql, params,
    types::{Assign, ValueRef},
};
use sha2::{Digest as _, Sha256};

use crate::{prelude::*, support::js};

/// A value of the `preferences` table. Numbers are stored as SQLite reals.
#[derive(Clone, Debug, PartialEq)]
pub enum StoreValue {
    /// Setting this removes the field.
    Null,
    Text(String),
    Number(f64),
    Bytes(Vec<u8>),
}

/// The folder of the database, `data\Manager`.
pub fn directory() -> PathBuf {
    paths::data_root().join("Manager")
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS preferences (
      owner TEXT, field TEXT, value ANY NOT NULL, PRIMARY KEY(owner,field)
    ) STRICT;
    CREATE TABLE IF NOT EXISTS blobs (
      hash TEXT PRIMARY KEY, bytes BLOB NOT NULL
    );
    CREATE TABLE IF NOT EXISTS archive (
      owner TEXT, name TEXT, hash TEXT REFERENCES blobs, created INTEGER,
      PRIMARY KEY(owner,name,hash)
    );
    CREATE TABLE IF NOT EXISTS states (
      scope TEXT, id TEXT, kind TEXT, name TEXT, ns TEXT, defaults TEXT,
      modified INTEGER, removed INTEGER DEFAULT 0, PRIMARY KEY(scope,id)
    );
    CREATE INDEX IF NOT EXISTS by_kind ON states(scope,kind);
    CREATE INDEX IF NOT EXISTS by_namespace ON states(scope,ns);
    CREATE TABLE IF NOT EXISTS bindings (
      scope TEXT, owner TEXT, id TEXT, source TEXT, PRIMARY KEY(scope,owner,id,source)
    );
    CREATE INDEX IF NOT EXISTS by_source ON bindings(scope,id,source);
    CREATE TABLE IF NOT EXISTS layers (
      scope TEXT, layer TEXT, ns TEXT, content TEXT, modified INTEGER, PRIMARY KEY(scope,layer,ns)
    );
    CREATE INDEX IF NOT EXISTS by_layer_namespace ON layers(scope,ns);
    CREATE TABLE IF NOT EXISTS history (
      id INTEGER PRIMARY KEY, scope TEXT, created INTEGER, count INTEGER, status TEXT,
      payload TEXT REFERENCES blobs
    );";

/// Connections nobody uses right now. Every thread borrows its own, so a long import does not
/// keep pages from reading; SQLite lets the writers wait for each other.
static IDLE: Mutex<Idle> = Mutex::new(Idle { generation: 0, connections: Vec::new() });

struct Idle {
    /// Raised by [`close`]; connections of an older generation are not kept.
    generation: u64,
    connections: Vec<Connection>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Connection>>> = const { RefCell::new(None) };
}

fn idle() -> MutexGuard<'static, Idle> {
    IDLE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn open() -> Result<Connection> {
    // Two connections cannot switch a new file to WAL at once, however long they would wait.
    static OPENING: Mutex<()> = Mutex::new(());
    let _opening = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = directory();
    std::fs::create_dir_all(&folder)?;
    let connection = Connection::open(folder.join("mods.sqlite"))?;
    connection.busy_timeout(Duration::from_secs(30))?;
    connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    connection.execute_batch(SCHEMA)?;
    connection.set_prepared_statement_cache_capacity(64);
    Ok(connection)
}

/// The connection the current thread uses until this is dropped.
struct Lease(u64);

impl Lease {
    fn take() -> Result<Self> {
        let (connection, generation) = {
            let mut idle = idle();
            (idle.connections.pop(), idle.generation)
        };
        let connection = match connection {
            Some(connection) => connection,
            None => open()?,
        };
        ACTIVE.set(Some(Rc::new(connection)));
        Ok(Self(generation))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let Some(connection) = ACTIVE.take().and_then(|shared| Rc::try_unwrap(shared).ok()) else { return };
        // A transaction is left open by a panic only.
        if !connection.is_autocommit() && connection.execute_batch("ROLLBACK").is_err() {
            return;
        }
        let mut idle = idle();
        if idle.generation == self.0 && idle.connections.len() < 8 {
            idle.connections.push(connection);
        }
    }
}

fn active() -> Option<Rc<Connection>> {
    ACTIVE.with_borrow(Clone::clone)
}

/// Whether this thread is using the database, maybe within a transaction others wait for.
pub(crate) fn is_leased() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}

/// Runs statements on the shared database. Prefer the typed functions below.
pub fn with<R>(action: impl FnOnce(&Connection) -> Result<R>) -> Result<R> {
    let _lease = if active().is_none() { Some(Lease::take()?) } else { None };
    // Dropped before the lease, which takes the connection back.
    let connection = active().context("no database connection")?;
    action(&connection)
}

/// All or nothing. Inside another transaction of this thread it is part of that one.
pub fn transaction<R>(action: impl FnOnce() -> Result<R>) -> Result<R> {
    with(|connection| {
        if !connection.is_autocommit() {
            return action();
        }
        connection.execute_batch("BEGIN IMMEDIATE")?;
        let result = action().and_then(|result| {
            connection.execute_batch("COMMIT")?;
            Ok(result)
        });
        if result.is_err() && !connection.is_autocommit() {
            connection.execute_batch("ROLLBACK")?;
        }
        result
    })
}

/// Changes whenever anything was written to the database, by this process or another one.
pub(crate) fn revision() -> Result<i64> {
    static WATCH: Mutex<Option<(u64, Connection)>> = Mutex::new(None);
    let generation = idle().generation;
    let mut watch = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    if watch.as_ref().is_none_or(|(known, _)| *known != generation) {
        *watch = Some((generation, open()?));
    }
    match watch.as_ref() {
        Some((_, connection)) => Ok(connection.query_row("PRAGMA data_version", [], |row| row.get(0))?),
        None => Ok(0),
    }
}

/// Closes the idle connections, so that the folder can be moved. The next call opens it again.
pub fn close() {
    let mut idle = idle();
    idle.generation += 1;
    idle.connections.clear();
}

/// `data/...` for a folder below the data root and the full path for any other, in lower case
/// with forward slashes.
pub fn location(dir: &Path) -> String {
    let (full, root) = (paths::comparable(dir), paths::comparable(paths::data_root()));
    let below = if full == root {
        Some("")
    } else {
        full.strip_prefix(&root).and_then(|rest| if root.ends_with('\\') { Some(rest) } else { rest.strip_prefix('\\') })
    };
    match below {
        Some(below) if !below.starts_with("..") => format!("data/{below}"),
        _ => full,
    }
    .replace('\\', "/")
}

/// The key a Mod folder's rows are kept under: its [`location`] without the `DISABLED_` prefix.
pub fn owner(dir: &Path) -> String {
    let full = paths::comparable(dir).replace('\\', "/");
    let (parent, name) = full.rsplit_once('/').unwrap_or(("", &full));
    // Old Arknights libraries also used DISABLE_. The owner has to stay the same after the first
    // switch, without changing names of other loaders.
    let folders: Vec<_> = parent.split('/').collect();
    let arknights = matches!(folders[..], [.., "arknights", "mods", character] if !character.is_empty());
    let name = name.strip_prefix("disabled_").or_else(|| name.strip_prefix("disable_").filter(|_| arknights)).unwrap_or(name);
    location(&Path::new(parent).join(name))
}

pub fn get(owner: &str, field: &str) -> Result<Option<StoreValue>> {
    with(|connection| {
        let mut statement = connection.prepare_cached("SELECT value FROM preferences WHERE owner=? AND field=?")?;
        Ok(statement.query_row([owner, field], |row| row.get_ref(0).map(StoreValue::from)).optional()?)
    })
}

/// The field when it holds text.
pub fn text(owner: &str, field: &str) -> Result<Option<String>> {
    Ok(match get(owner, field)? {
        Some(StoreValue::Text(text)) => Some(text),
        _ => None,
    })
}

/// The field parsed as JSON. Nothing when it is missing or of another shape.
pub fn json<T: serde::de::DeserializeOwned>(owner: &str, field: &str) -> Option<T> {
    serde_json::from_str(&text(owner, field).ok()??).ok()
}

/// Sets a field; [`StoreValue::Null`] or a `None` removes it.
pub fn set(owner: &str, field: &str, value: impl Into<StoreValue>) -> Result<()> {
    let value = value.into();
    with(|connection| {
        if value == StoreValue::Null {
            connection.prepare_cached("DELETE FROM preferences WHERE owner=? AND field=?")?.execute([owner, field])?;
        } else {
            connection
                .prepare_cached(
                    "INSERT INTO preferences VALUES (?,?,?) ON CONFLICT(owner,field)
                     DO UPDATE SET value=excluded.value WHERE value IS NOT excluded.value",
                )?
                .execute(params![owner, field, value])?;
        }
        Ok(())
    })
}

pub fn set_json(owner: &str, field: &str, value: &impl Serialize) -> Result<()> {
    set(owner, field, js::stringify(value))
}

/// Rows of an owner and of everything below it. Owners are paths, so what is below `a/b` sorts
/// between `a/b/` and `a/b0`; asked for that way the index answers, however much is kept.
pub(crate) const UNDER_OWNER: &str = "(owner=?1 OR owner>?1 || '/' AND owner<?1 || '0')";

/// Lets the rows follow a folder that moved within one Mod library. Between libraries use
/// [`relocate_mod`](crate::persist::relocate::relocate_mod).
pub fn move_owner(from: &Path, to: &Path) -> Result<()> {
    let (old, new) = (owner(from), owner(to));
    if old == new {
        return Ok(());
    }
    transaction(|| {
        with(|connection| {
            for scope in scopes(connection)? {
                move_bindings(connection, &scope, &old, &new, to)?;
            }
            for table in ["preferences", "archive"] {
                let sql = format!("UPDATE {table} SET owner=?2 || substr(owner,length(?1)+1) WHERE {UNDER_OWNER}");
                connection.prepare_cached(&sql)?.execute([&old, &new])?;
            }
            Ok(())
        })
    })
}

/// The libraries that have bindings, one step of the index each.
fn scopes(connection: &Connection) -> Result<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    let mut next = connection.prepare_cached("SELECT min(scope) FROM bindings WHERE scope>?")?;
    while let Some(scope) = next.query_row([found.last().map_or("", String::as_str)], |row| row.get(0))? {
        found.push(scope);
    }
    Ok(found)
}

/// Moves the bindings of one library. Their script paths are relative to it, with the names as
/// they are on disk.
fn move_bindings(connection: &Connection, scope: &str, old: &str, new: &str, to: &Path) -> Result<()> {
    let bindings: Vec<(String, String, String)> = connection
        .prepare_cached(&format!("SELECT id,source,owner FROM bindings WHERE scope=?2 AND {UNDER_OWNER}"))?
        .query_map([old, scope], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if bindings.is_empty() {
        return Ok(());
    }
    let library = scope.split_once('|').map_or(scope, |(_, library)| library);
    let levels = |owner: &str| Some(owner.strip_prefix(library)?.strip_prefix('/')?.split('/').count());
    if let (Some(old_levels), Some(new_levels)) = (levels(old), levels(new)) {
        let target = paths::resolve(to).to_string_lossy().into_owned();
        let folders: Vec<_> = target.split('\\').collect();
        let own = &folders[folders.len().saturating_sub(new_levels)..];
        for (id, source, owner) in bindings {
            let moved: Vec<_> = own.iter().copied().chain(source.split('/').skip(old_levels)).collect();
            connection
                .prepare_cached("UPDATE bindings SET source=? WHERE scope=? AND owner=? AND id=? AND source=?")?
                .execute([&moved.join("/"), scope, &owner, &id, &source])?;
        }
    }
    let sql = format!("UPDATE bindings SET owner=?2 || substr(owner,length(?1)+1) WHERE scope=?3 AND {UNDER_OWNER}");
    connection.prepare_cached(&sql)?.execute([old, new, scope])?;
    Ok(())
}

/// The SHA-256 of the bytes in lower-case hexadecimal.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Keeps a file's bytes under `owner` and `name`, once per content, and returns their hash.
pub fn archive(owner: &str, name: &str, bytes: &[u8]) -> Result<String> {
    let hash = save_bytes(bytes)?;
    with(|connection| {
        connection
            .prepare_cached("INSERT OR IGNORE INTO archive VALUES (?,?,?,?)")?
            .execute(params![owner, name, hash, chrono::Utc::now().timestamp_millis()])?;
        Ok(())
    })?;
    Ok(hash)
}

pub fn save_bytes(bytes: &[u8]) -> Result<String> {
    let hash = digest(bytes);
    with(|connection| {
        if !connection.prepare_cached("SELECT 1 FROM blobs WHERE hash=?")?.exists([&hash])? {
            let mut packed = DeflateEncoder::new(Vec::new(), Compression::fast());
            packed.write_all(bytes)?;
            connection
                .prepare_cached("INSERT OR IGNORE INTO blobs VALUES (?,?)")?
                .execute(params![hash, packed.finish()?])?;
        }
        Ok(())
    })?;
    Ok(hash)
}

/// The bytes [`save_bytes`] or [`archive`] returned this hash for, checked against it.
pub fn load_bytes(hash: &str) -> Result<Vec<u8>> {
    let packed: Vec<u8> = with(|connection| {
        Ok(connection.prepare_cached("SELECT bytes FROM blobs WHERE hash=?")?.query_row([hash], |row| row.get(0))?)
    })?;
    let mut bytes = Vec::new();
    DeflateDecoder::new(packed.as_slice()).read_to_end(&mut bytes)?;
    ensure!(digest(&bytes) == hash, "Archive checksum mismatch");
    Ok(bytes)
}

impl From<ValueRef<'_>> for StoreValue {
    fn from(value: ValueRef) -> Self {
        match value {
            ValueRef::Null => Self::Null,
            ValueRef::Integer(number) => Self::Number(number as f64),
            ValueRef::Real(number) => Self::Number(number),
            ValueRef::Text(text) => Self::Text(String::from_utf8_lossy(text).into_owned()),
            ValueRef::Blob(bytes) => Self::Bytes(bytes.to_vec()),
        }
    }
}

impl ToSql for StoreValue {
    fn to_sql(&self, place: Assign) -> rusqlite::Result<()> {
        match self {
            Self::Null => ValueRef::Null,
            Self::Text(text) => ValueRef::Text(text.as_bytes()),
            Self::Number(number) => ValueRef::Real(*number),
            Self::Bytes(bytes) => ValueRef::Blob(bytes),
        }
        .to_sql(place)
    }
}

impl From<&str> for StoreValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for StoreValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<f64> for StoreValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i32> for StoreValue {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<Vec<u8>> for StoreValue {
    fn from(value: Vec<u8>) -> Self {
        Self::Bytes(value)
    }
}

impl From<&[u8]> for StoreValue {
    fn from(value: &[u8]) -> Self {
        Self::Bytes(value.to_vec())
    }
}

impl<T: Into<StoreValue>> From<Option<T>> for StoreValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

impl StoreValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mod_dir(name: &str) -> PathBuf {
        directory().parent().unwrap().join("EFMR").join("Mods").join(name)
    }

    #[test]
    fn an_owner_is_the_same_whether_the_mod_is_enabled() {
        let dir = mod_dir("小刻/Pack");
        assert_eq!(owner(&dir), "data/efmr/mods/小刻/pack");
        assert_eq!(owner(&mod_dir("小刻/DISABLED_Pack")), owner(&dir));
        assert_eq!(owner(&mod_dir("小刻/DISABLE_Pack")), "data/efmr/mods/小刻/disable_pack");
        assert_eq!(owner(Path::new(r"X:\Arknights\Mods\阿米娅\DISABLE_Pack")), "x:/arknights/mods/阿米娅/pack");
        assert_eq!(location(Path::new(r"X:\Games\Mods\")), "x:/games/mods");
    }

    #[test]
    fn a_failed_transaction_leaves_nothing_and_nested_ones_join_it() {
        let failed: Result<()> = transaction(|| {
            set("tx", "a", "1")?;
            transaction(|| set("tx", "b", 2))?;
            bail!("stop")
        });
        assert!(failed.is_err());
        assert_eq!(get("tx", "a").unwrap(), None);
        assert_eq!(get("tx", "b").unwrap(), None);
        transaction(|| set("tx", "b", 2)).unwrap();
        assert_eq!(get("tx", "b").unwrap(), Some(StoreValue::Number(2.)));
        set("tx", "b", None::<&str>).unwrap();
        assert_eq!(get("tx", "b").unwrap(), None);
    }

    #[test]
    fn archived_bytes_come_back_once_per_content() {
        let hash = archive("bytes", "a.ini", b"text").unwrap();
        assert_eq!(archive("bytes", "b.ini", b"text").unwrap(), hash);
        assert_eq!(load_bytes(&hash).unwrap(), b"text");
        assert!(load_bytes("missing").is_err());
    }

    #[test]
    fn rows_and_script_paths_follow_a_moved_mod() {
        let (from, to) = (mod_dir("a/DISABLED_Old"), mod_dir("B/New"));
        let scope = format!("endfield|{}", location(&mod_dir("")));
        set(&owner(&from), "selection", "x.png").unwrap();
        with(|db| {
            db.execute(
                "INSERT INTO bindings VALUES(?,?,?,?)",
                [&scope, &owner(&from), "local:moved", "a/DISABLED_Old/sub/x.ini"],
            )?;
            Ok(())
        })
        .unwrap();
        move_owner(&from, &to).unwrap();
        assert_eq!(text(&owner(&to), "selection").unwrap().as_deref(), Some("x.png"));
        let source: String = with(|db| {
            Ok(db.query_row("SELECT source FROM bindings WHERE id='local:moved' AND owner=?", [owner(&to)], |row| row.get(0))?)
        })
        .unwrap();
        assert_eq!(source, "B/New/sub/x.ini");
    }

    #[test]
    fn the_revision_changes_with_every_write() {
        let before = revision().unwrap();
        set("revision", "a", uuid::Uuid::new_v4().to_string()).unwrap();
        assert_ne!(revision().unwrap(), before);
    }
}
