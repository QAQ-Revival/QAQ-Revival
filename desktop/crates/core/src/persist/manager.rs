//! Lists, removes and restores remembered values, one operation per game at a time.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use rusqlite::params;

use super::{
    history, layout,
    migration::{self, IMPORTED},
    runtime::{self, Layer, Values},
    service::PrepareOptions,
};
use crate::{
    characters::shelves,
    games::definitions::ENDFIELD,
    mods::{
        backups::{ArchiveEntry, ExportedArchive, export_archive},
        store,
        turns::Turns,
    },
    prelude::*,
    support::collate,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistGame {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// The game has a Mod folder.
    pub configured: bool,
    /// Saved states; `None` before the game's were read for the first time.
    pub count: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateKind {
    /// Declared by a file older managers made for the Mod.
    Bridge,
    /// Declared by the Mod itself.
    #[default]
    Local,
    /// Written by the first managers, by Mod name.
    Legacy,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Variable {
    pub name: String,
    pub value: String,
    /// The value other loaders use, where the native one has its own.
    pub shared: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedState {
    pub id: String,
    pub kind: StateKind,
    pub name: String,
    pub namespace: String,
    pub title: String,
    /// `None` when no installed Mod uses it.
    pub character_name: Option<String>,
    pub mod_name: Option<String>,
    pub ini_path: String,
    pub mod_exists: bool,
    /// The Mod is enabled.
    pub active: bool,
    /// Empty when only metadata was asked for.
    pub variables: Vec<Variable>,
    /// Milliseconds since 1970.
    pub modified_at: Option<i64>,
}

/// Values that were removed and can be put back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemovedStates {
    pub id: i64,
    /// Milliseconds since 1970.
    pub created: i64,
    pub count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StateList {
    pub game: PersistGame,
    pub entries: Vec<SavedState>,
    pub backups: Vec<RemovedStates>,
    /// Files of older managers that are kept for an export.
    pub archived: u64,
    /// States older managers left in two versions.
    pub conflicts: u64,
}

/// The remembered values of one Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModStates {
    pub list: StateList,
    pub character_name: String,
    pub mod_name: String,
    pub mod_exists: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListOptions {
    /// Leave the variables out, for an overview.
    pub metadata_only: bool,
    pub ids: Option<Vec<String>>,
    /// Read the scripts of every Mod again.
    pub refresh: bool,
}

/// What a removal or a restoration did. The game has to be restarted to see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateChange {
    pub count: usize,
    /// Restores what was removed.
    pub backup_id: Option<i64>,
}

/// Where the states of one game's library are kept, and the library itself.
#[derive(Clone, Debug, Default)]
pub(super) struct Scope {
    pub key: String,
    pub game_id: String,
    pub game_name: String,
    pub mods: Option<PathBuf>,
    /// The loader's folder, around `mods`.
    pub root: Option<PathBuf>,
    /// The names the first managers used for this library.
    pub legacy_scopes: Vec<String>,
    pub profile: PathBuf,
}

/// The Mod a script belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SourceMod {
    pub character_name: Option<String>,
    pub mod_name: Option<String>,
}

/// What the manager asks about games and Mods.
pub(super) trait Host: Send + Sync {
    fn games(&self) -> Vec<GameConfig>;
    fn game(&self, game_id: &str) -> Result<GameConfig>;
    fn mods_path(&self, game_id: &str) -> Option<PathBuf>;
    fn profile(&self) -> PathBuf;
    fn is_enabled(&self, game_id: &str) -> bool;
    fn set_enabled(&self, game_id: &str, enabled: bool) -> Result<()>;
    fn mod_dir(&self, game_id: &str, character_name: &str, mod_name: &str) -> Option<PathBuf>;
    fn character_name(&self, game_id: &str, name: &str) -> String;
    /// The Mod of a script, given by its path parts below the library.
    fn describe_source(&self, game_id: &str, mods: &Path, parts: &[&str]) -> SourceMod;
}

pub struct PersistManager<H> {
    host: H,
    /// Operations on one library run one after another.
    turns: Mutex<HashMap<String, Arc<Turns>>>,
    overviews: Mutex<HashMap<String, Overview>>,
}

/// The list without variables, kept for pages that are opened again.
struct Overview {
    revision: i64,
    made: Instant,
    entries: Vec<SavedState>,
}

/// Which states to read.
#[derive(Clone, Debug, Default)]
struct Query<'a> {
    options: ListOptions,
    of_mod: Option<(&'a str, &'a str)>,
    mod_dir: Option<PathBuf>,
    /// Mods whose scripts are read again first.
    dirs: Vec<PathBuf>,
}

impl<H: Host> PersistManager<H> {
    pub(super) fn new(host: H) -> Self {
        Self { host, turns: Default::default(), overviews: Default::default() }
    }

    fn scope(&self, game_id: &str) -> Result<Scope> {
        let game = self.host.game(game_id)?;
        let (game_id, game_name) = (game.id(), game.text("name"));
        let mods = self.host.mods_path(&game_id).filter(|path| !path.as_os_str().is_empty());
        let root = mods.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let lower = |path: &Option<PathBuf>| path.as_ref().map(|path| path.to_string_lossy().to_lowercase());
        let mut legacy_scopes = vec![format!("game:{game_id}")];
        legacy_scopes.extend(lower(&root).map(|root| format!("root:{root}")));
        legacy_scopes.extend(lower(&mods).map(|mods| format!("mods:{mods}")));
        if game_id == ENDFIELD {
            legacy_scopes.push("__default__".to_owned());
        }
        let key = format!("{game_id}|{}", mods.as_deref().map(store::location).unwrap_or_default());
        Ok(Scope { key, game_id, game_name, mods, root, legacy_scopes, profile: self.host.profile() })
    }

    /// Runs an operation once every earlier one of the same library is done.
    fn serial<R>(&self, scope: &Scope, action: impl FnOnce() -> Result<R>) -> Result<R> {
        let turns = {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            turns.entry(scope.key.clone()).or_insert_with(|| Arc::new(Turns::new())).clone()
        };
        let _turn = turns.enter();
        action()
    }

    /// Imports the library the first time, reads new Mods and, with `sync`, what the game saved.
    fn ensure(&self, scope: &Scope, dirs: &[PathBuf], refresh: bool, sync: bool) -> Result<()> {
        let is_imported = store::get(&scope.key, IMPORTED)?.is_some();
        let is_quiet = is_imported && dirs.is_empty() && !refresh && !history::is_unfinished(scope)?;
        if is_quiet && (!sync || runtime::is_synced(scope)?) {
            return Ok(());
        }
        history::recover(scope)?;
        if !migration::migrate(scope)? && (refresh || !dirs.is_empty()) {
            store::transaction(|| match &scope.mods {
                Some(mods) if refresh => migration::index_directory(scope, mods),
                _ => dirs.iter().try_for_each(|dir| migration::index_directory(scope, dir)),
            })?;
        }
        if sync { runtime::sync(scope) } else { Ok(()) }
    }

    fn game(&self, scope: &Scope) -> PersistGame {
        PersistGame {
            id: scope.game_id.clone(),
            name: scope.game_name.clone(),
            enabled: self.host.is_enabled(&scope.game_id),
            configured: scope.mods.is_some(),
            count: None,
        }
    }

    pub fn list(&self, game_id: &str, options: &ListOptions) -> Result<StateList> {
        self.query(game_id, Query { options: options.clone(), ..Default::default() })
    }

    /// The states of one Mod. With `refresh` its scripts are read again.
    pub fn list_mod(&self, game_id: &str, character_name: &str, mod_name: &str, refresh: bool) -> Result<ModStates> {
        let mod_dir = self.host.mod_dir(game_id, character_name, mod_name);
        let list = self.query(game_id, Query {
            of_mod: Some((character_name, mod_name)),
            dirs: mod_dir.iter().filter(|_| refresh).cloned().collect(),
            mod_dir: mod_dir.clone(),
            ..Default::default()
        })?;
        Ok(ModStates {
            list,
            character_name: character_name.to_owned(),
            mod_name: mod_name.to_owned(),
            mod_exists: mod_dir.is_some(),
        })
    }

    /// Reads the scripts below a folder again and returns how many states its Mods have.
    pub fn reread(&self, game_id: &str, dir: PathBuf, character_name: &str, mod_name: Option<&str>) -> Result<usize> {
        let options = ListOptions { metadata_only: true, ..Default::default() };
        let of_mod = Some((character_name, mod_name.unwrap_or_default()));
        Ok(self.query(game_id, Query { options, of_mod, dirs: vec![dir], ..Default::default() })?.entries.len())
    }

    fn query(&self, game_id: &str, query: Query) -> Result<StateList> {
        let scope = self.scope(game_id)?;
        self.serial(&scope, || {
            self.ensure(&scope, &query.dirs, query.options.refresh, self.host.is_enabled(&scope.game_id))?;
            let entries = self.overview(&scope, &query)?;
            let count = |sql: &str| -> Result<u64> {
                let count: i64 = store::with(|db| Ok(db.prepare_cached(sql)?.query_row([&scope.key], |row| row.get(0))?))?;
                Ok(count.unsigned_abs())
            };
            Ok(StateList {
                game: self.game(&scope),
                entries,
                backups: history::list(&scope)?,
                archived: count("SELECT count(*) FROM archive WHERE owner=? OR owner='profile'")?,
                conflicts: count("SELECT count(*) FROM preferences WHERE owner=? AND field LIKE 'conflict:%'")?,
            })
        })
    }

    fn overview(&self, scope: &Scope, query: &Query) -> Result<Vec<SavedState>> {
        if !query.options.metadata_only || query.of_mod.is_some() || query.options.ids.is_some() {
            return self.read(scope, query);
        }
        let revision = store::revision()?;
        let known = || self.overviews.lock().unwrap_or_else(PoisonError::into_inner);
        if !query.options.refresh
            && let Some(overview) = known().get(&scope.key)
            && overview.revision == revision
            && overview.made.elapsed() < Duration::from_secs(30)
        {
            return Ok(overview.entries.clone());
        }
        let entries = self.read(scope, query)?;
        known().insert(scope.key.clone(), Overview { revision, made: Instant::now(), entries: entries.clone() });
        Ok(entries)
    }

    fn read(&self, scope: &Scope, query: &Query) -> Result<Vec<SavedState>> {
        let owner = query.mod_dir.as_deref().map(store::owner);
        let mut folders = HashMap::new();
        let mut entries = Vec::new();
        for row in read_rows(scope, owner.as_deref(), query.options.metadata_only)? {
            if query.options.ids.as_ref().is_some_and(|ids| !ids.contains(&row.id)) {
                continue;
            }
            let place = self.place(scope, &row, &mut folders);
            let is_wanted = |wanted: &str, found: &Option<String>| wanted.is_empty() || found.as_deref() == Some(wanted);
            if let Some((character_name, mod_name)) = query.of_mod
                && !(is_wanted(character_name, &place.character_name) && is_wanted(mod_name, &place.mod_name))
            {
                continue;
            }
            let (variables, modified) =
                if query.options.metadata_only { (Vec::new(), row.modified) } else { read_variables(scope, &row)? };
            entries.push(SavedState {
                name: file_name(&row.name),
                title: row.source.unwrap_or(row.name),
                id: row.id,
                kind: row.kind,
                namespace: row.namespace,
                character_name: place.character_name,
                mod_name: place.mod_name,
                ini_path: place.ini_path,
                mod_exists: place.mod_exists,
                active: place.active,
                variables,
                modified_at: Some(modified).filter(|time| *time != 0),
            });
        }
        entries.sort_by(|a, b| collate::compare(&a.title, &b.title));
        Ok(entries)
    }

    /// Where a state is used. `folders` remembers what was found out about each Mod.
    fn place(&self, scope: &Scope, row: &Row, folders: &mut HashMap<PathBuf, Place>) -> Place {
        if row.kind == StateKind::Legacy {
            let (character, mod_name) = row.name.split_once('/').unwrap_or((&row.name, ""));
            let character_name = self.host.character_name(&scope.game_id, character);
            return Place {
                mod_exists: self.host.mod_dir(&scope.game_id, &character_name, mod_name).is_some(),
                character_name: Some(character_name),
                mod_name: Some(mod_name.to_owned()),
                ini_path: t!("backend.persistManager.legacyState"),
                active: false,
            };
        }
        let (Some(source), Some(mods)) = (&row.source, &scope.mods) else {
            return Place { ini_path: file_name(&row.name), ..Default::default() };
        };
        let parts: Vec<&str> = source.split('/').collect();
        let depth = shelves::mod_depth(&parts, shelves::is_sorted(mods));
        let ini_path = parts.get(depth..).unwrap_or_default().join("/");
        let Some(folder) = parts.get(depth - 1) else { return Place { ini_path, ..Default::default() } };
        let folder = migration::without_prefixes(folder);
        let parent = parts[..depth - 1].iter().fold(mods.clone(), |path, part| path.join(part));
        let place = folders.entry(parent.join(&folder)).or_insert_with(|| {
            let active = parent.join(&folder).exists();
            let SourceMod { character_name, mod_name } = self.host.describe_source(&scope.game_id, mods, &parts);
            let mod_exists = active || parent.join(format!("DISABLED_{folder}")).exists();
            Place { character_name, mod_name, mod_exists, active, ini_path: String::new() }
        });
        Place { ini_path, ..place.clone() }
    }

    pub fn list_games(&self) -> Result<Vec<PersistGame>> {
        let games = self.host.games().into_iter().filter(|game| !game.flag("hidden", false));
        games
            .map(|game| {
                let scope = self.scope(&game.id())?;
                let is_imported = store::directory().join("mods.sqlite").exists() && store::get(&scope.key, IMPORTED)?.is_some();
                let count = is_imported.then(|| {
                    store::with(|db| {
                        let mut statement = db.prepare_cached("SELECT count(*) FROM states WHERE scope=? AND removed=0")?;
                        Ok(statement.query_row([&scope.key], |row| row.get::<_, i64>(0))?.unsigned_abs())
                    })
                });
                Ok(PersistGame { count: count.transpose()?, ..self.game(&scope) })
            })
            .collect()
    }

    /// Saves what the game wrote since and gets the loader's files ready.
    pub fn prepare(&self, game_id: &str, options: &PrepareOptions) -> Result<()> {
        let scope = self.scope(game_id)?;
        let (Some(root), Some(mods)) = (&scope.root, &scope.mods) else { return Ok(()) };
        if !mods.exists() {
            return Ok(());
        }
        self.overviews.lock().unwrap_or_else(PoisonError::into_inner).remove(&scope.key);
        // Nothing was ever remembered here and nothing is to be.
        if !self.host.is_enabled(&scope.game_id)
            && options.dirs.is_empty()
            && store::get(&scope.key, IMPORTED)?.is_none()
            && !layout::state_dir(root).exists()
            && !root.join("qaqm_cache").exists()
        {
            return Ok(());
        }
        self.serial(&scope, || {
            let enabled = self.host.is_enabled(&scope.game_id);
            self.ensure(&scope, &options.dirs, false, enabled)?;
            if options.publish { runtime::publish(&scope, enabled) } else { Ok(()) }
        })
    }

    pub fn set_enabled(&self, game_id: &str, enabled: bool) -> Result<()> {
        let scope = self.scope(game_id)?;
        self.serial(&scope, || {
            if self.host.is_enabled(&scope.game_id) == enabled {
                return Ok(());
            }
            self.ensure(&scope, &[], false, true)?;
            self.host.set_enabled(&scope.game_id, enabled).map_err(|error| {
                warn!("saved variables: {error:#}");
                Error::msg(t!("backend.persistManager.saveSettingsFailed"))
            })?;
            runtime::publish(&scope, enabled)
        })
    }

    /// Removes the states with these ids, or all of them.
    pub fn remove(&self, game_id: &str, ids: Option<&[String]>) -> Result<StateChange> {
        self.change(game_id, |scope| {
            let mut rows: Vec<history::StateRow> = store::with(|db| {
                Ok(db
                    .prepare_cached("SELECT id,defaults,ns FROM states WHERE scope=? AND removed=0")?
                    .query_map([&scope.key], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?)
            })?;
            if let Some(ids) = ids {
                rows.retain(|(id, ..)| ids.contains(id));
                ensure!(!ids.is_empty() && ids.len() == rows.len(), t!("backend.persistManager.savedItemMissing"));
            }
            history::remove(scope, rows)
        })
    }

    pub fn restore(&self, game_id: &str, id: i64) -> Result<StateChange> {
        ensure!(id >= 1, t!("backend.persistManager.savedItemMissing"));
        self.change(game_id, |scope| history::restore(scope, id))
    }

    fn change(&self, game_id: &str, action: impl FnOnce(&Scope) -> Result<StateChange>) -> Result<StateChange> {
        let scope = self.scope(game_id)?;
        self.serial(&scope, || {
            self.ensure(&scope, &[], false, true)?;
            let change = action(&scope)?;
            runtime::publish(&scope, self.host.is_enabled(&scope.game_id))?;
            Ok(change)
        })
    }

    /// Writes the files of older managers to an archive and shows it.
    pub fn export_legacy(&self, game_id: &str) -> Result<ExportedArchive> {
        let scope = self.scope(game_id)?;
        let entries: Vec<ArchiveEntry> = store::with(|db| {
            Ok(db
                .prepare_cached("SELECT name,hash,owner FROM archive WHERE owner=? OR owner='profile'")?
                .query_map([&scope.key], |row| {
                    let (name, owner): (String, String) = (row.get(0)?, row.get(2)?);
                    let folder = if owner == "profile" { "persist-state-backups/" } else { "" };
                    Ok(ArchiveEntry { relative_path: format!("{folder}{name}"), hash: row.get(1)? })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })?;
        ensure!(!entries.is_empty(), t!("backend.persistManager.savedItemMissing"));
        export_archive(&entries)
    }
}

/// What is known about the use of a state.
#[derive(Clone, Default)]
struct Place {
    character_name: Option<String>,
    mod_name: Option<String>,
    ini_path: String,
    mod_exists: bool,
    active: bool,
}

struct Row {
    id: String,
    kind: StateKind,
    name: String,
    namespace: String,
    modified: i64,
    defaults: String,
    /// The first script that uses it.
    source: Option<String>,
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or_default().to_owned()
}

/// The states of a library, or those one Mod is bound to with all of the first managers', which
/// have no bindings.
fn read_rows(scope: &Scope, owner: Option<&str>, metadata_only: bool) -> Result<Vec<Row>> {
    let defaults = if metadata_only { "''" } else { "s.defaults" };
    let columns = format!("s.id,s.kind,s.name,s.ns,s.modified,{defaults}");
    let sql = if owner.is_some() {
        format!(
            "SELECT {columns},min(b.source) FROM bindings b JOIN states s ON s.scope=b.scope AND s.id=b.id
             WHERE b.scope=?1 AND b.owner=?2 AND s.removed=0 GROUP BY b.id
             UNION ALL SELECT {columns},NULL FROM states s WHERE s.scope=?1 AND s.kind='legacy' AND s.removed=0"
        )
    } else {
        format!(
            "SELECT {columns},min(b.source) FROM states s LEFT JOIN bindings b INDEXED BY by_source
             ON b.scope=s.scope AND b.id=s.id WHERE s.scope=?1 AND s.removed=0 AND ?2 IS NULL GROUP BY s.id"
        )
    };
    store::with(|db| {
        let read = |row: &rusqlite::Row| {
            Ok(Row {
                id: row.get(0)?,
                kind: match row.get_ref(1)?.as_str().unwrap_or_default() {
                    "bridge" => StateKind::Bridge,
                    "legacy" => StateKind::Legacy,
                    _ => StateKind::Local,
                },
                name: row.get(2)?,
                namespace: row.get(3)?,
                modified: row.get(4)?,
                defaults: row.get(5)?,
                source: row.get(6)?,
            })
        };
        let mut statement = db.prepare_cached(&sql)?;
        Ok(statement.query_map(params![scope.key, owner], read)?.collect::<rusqlite::Result<_>>()?)
    })
}

/// The variables of a state with the values they have now, and when the last one was saved.
fn read_variables(scope: &Scope, row: &Row) -> Result<(Vec<Variable>, i64)> {
    if row.kind == StateKind::Legacy {
        let record: Value = serde_json::from_str(&row.defaults)?;
        let files = record["files"].as_array().into_iter().flatten();
        let variables = files.flat_map(|file| {
            let path = file["relativeIniPath"].as_str().unwrap_or_default().to_owned();
            let variables = file["variables"].as_object().into_iter().flatten();
            variables.map(move |(name, value)| Variable {
                name: format!("{path} / {name}"),
                value: migration::text_of(value),
                shared: None,
            })
        });
        return Ok((variables.collect(), row.modified));
    }
    let mut modified = row.modified;
    let mut layers: HashMap<String, Values> = HashMap::new();
    let saved: Vec<(String, String, i64)> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT layer,content,modified FROM layers WHERE scope=? AND ns=?")?
            .query_map([&scope.key, &row.namespace], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    for (layer, content, time) in saved {
        layers.insert(layer, serde_json::from_str(&content)?);
        modified = modified.max(time);
    }
    let value_in = |layer: Layer, name: &str| layers.get(layer.name()).and_then(|values| values.get(name)).map(migration::text_of);
    let defaults: Values = serde_json::from_str(&row.defaults)?;
    let variables = defaults
        .into_iter()
        .map(|(name, initial)| {
            let shared = value_in(Layer::Shared, &name)
                .or_else(|| value_in(Layer::Dormant, &name))
                .unwrap_or_else(|| migration::text_of(&initial));
            match value_in(Layer::Native, &name) {
                Some(value) => Variable { name, value, shared: Some(shared) },
                None => Variable { name, value: shared, shared: None },
            }
        })
        .collect();
    Ok((variables, modified))
}

#[cfg(test)]
mod tests {
    use super::{super::relocate::{Relocation, relocate_mod, scope_of}, *};
    use std::{fs, os::windows::fs::OpenOptionsExt as _};

    const BRIDGE: &str = "bridge:qaqm_state_a1.ini";
    const STATE: &str = "namespace=QAQM\\Persist\\Bridge_a1\n[Constants]\nglobal persist $size = 2\n";

    /// One game whose library is a folder of the test.
    struct Fake {
        mods: Mutex<PathBuf>,
        profile: PathBuf,
        enabled: Mutex<bool>,
    }

    impl Host for Fake {
        fn games(&self) -> Vec<GameConfig> {
            self.game(ENDFIELD).into_iter().collect()
        }
        fn game(&self, _: &str) -> Result<GameConfig> {
            Ok(GameConfig(json!({ "id": ENDFIELD, "name": "Test" }).as_object().unwrap().clone()))
        }
        fn mods_path(&self, _: &str) -> Option<PathBuf> {
            Some(self.mods.lock().unwrap().clone())
        }
        fn profile(&self) -> PathBuf {
            self.profile.clone()
        }
        fn is_enabled(&self, _: &str) -> bool {
            *self.enabled.lock().unwrap()
        }
        fn set_enabled(&self, _: &str, enabled: bool) -> Result<()> {
            *self.enabled.lock().unwrap() = enabled;
            Ok(())
        }
        fn mod_dir(&self, _: &str, character_name: &str, mod_name: &str) -> Option<PathBuf> {
            let folder = self.mods.lock().unwrap().join(character_name);
            [mod_name.to_owned(), format!("DISABLED_{mod_name}")].map(|name| folder.join(name)).into_iter().find(|dir| dir.exists())
        }
        fn character_name(&self, _: &str, name: &str) -> String {
            name.to_owned()
        }
        fn describe_source(&self, _: &str, _: &Path, parts: &[&str]) -> SourceMod {
            SourceMod { character_name: Some(parts[0].into()), mod_name: Some(migration::without_prefixes(parts[1])) }
        }
    }

    fn write(file: &Path, text: &str) -> PathBuf {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        file.to_owned()
    }

    struct Fixture {
        _work: tempfile::TempDir,
        root: PathBuf,
        mods: PathBuf,
        shared: PathBuf,
        native: PathBuf,
        manager: PersistManager<Fake>,
    }

    fn manager(mods: &Path, profile: &Path) -> PersistManager<Fake> {
        PersistManager::new(Fake { mods: Mutex::new(mods.to_owned()), profile: profile.to_owned(), enabled: Mutex::new(true) })
    }

    /// EFMR's folder, which has the runtime's own values beside the shared ones.
    fn fixture() -> Fixture {
        let work = tempfile::tempdir().unwrap();
        let (root, profile) = (work.path().join("EFMR"), work.path().join("profile"));
        let mods = root.join("Mods");
        let own = mods.join("洛茜").join("DISABLED_Pack");
        write(&root.join("efmr.dll"), "runtime");
        let shared = write(
            &root.join("d3dx_user.ini"),
            "\u{feff}; keep\r\n[Constants]\r\n$\\QAQM\\Persist\\Bridge_a1\\size = 1\r\n$\\other\\keep = 9\r\n$\\qaqm\\persist\\bridge_a1\\size = 3\r\n[Other]\r\nunchanged",
        );
        let native = write(&root.join("efmr-user.ini"), "[Constants]\n$\\qaqm\\persist\\bridge_a1\\size = 4\n$\\other\\keep = 8\n");
        write(&root.join("qaqm/cache/qaqm_state_a1.ini"), STATE);
        write(&own.join("body.ini"), "; Persisted state is hosted by qaqm_state_a1.ini\n[Present]\n$\\QAQM\\Persist\\Bridge_a1\\size = 0\n");
        write(&own.join("body.ini.qaqm-persistbak"), "stale backup");
        write(&own.join("body.efvk"), "shape = keep\n$\\QAQM\\Persist\\Bridge_a1\\size = 3\n");
        write(&own.join("presets/user.ini"), "[Constants]\nglobal persist $hair = 7\n");
        let legacy = json!({ "scopes": { "game:endfield": { "洛茜/Pack": {
            "files": [{ "relativeIniPath": "presets/user.ini", "variables": { "hair": 5 } }],
        } } } });
        write(&profile.join("mod-persist-state.json"), &legacy.to_string());
        let manager = manager(&mods, &profile);
        Fixture { _work: work, root, mods, shared, native, manager }
    }

    fn text(file: &Path) -> String {
        fs::read_to_string(file).unwrap()
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn values(manager: &PersistManager<Fake>) -> Vec<String> {
        let list = manager.list(ENDFIELD, &ListOptions::default()).unwrap();
        let mut values: Vec<String> = list
            .entries
            .iter()
            .filter(|entry| entry.kind != StateKind::Legacy)
            .map(|entry| {
                let variables: Vec<_> = entry.variables.iter().map(|item| format!("{}={}", item.name, item.value)).collect();
                format!("{} {}", entry.id, variables.join(","))
            })
            .collect();
        values.sort();
        values
    }

    #[test]
    fn old_values_are_imported_once_and_a_removal_can_be_undone_in_both_files() {
        let f = fixture();
        let before = [&f.shared, &f.native].map(|file| fs::read(file).unwrap());
        f.manager.prepare(ENDFIELD, &PrepareOptions::default()).unwrap();
        let states = f.manager.list_mod(ENDFIELD, "洛茜", "Pack", false).unwrap();
        assert!(states.mod_exists);
        let bridge = states.list.entries.iter().find(|entry| entry.id == BRIDGE).unwrap();
        assert_eq!(bridge.variables, [Variable { name: "size".into(), value: "4".into(), shared: Some("3".into()) }]);
        assert_eq!((bridge.active, bridge.mod_exists, bridge.mod_name.as_deref()), (false, true, Some("Pack")));
        let legacy = states.list.entries.iter().find(|entry| entry.kind == StateKind::Legacy).unwrap();
        assert_eq!(legacy.variables[0].value, "5");
        let include = f.root.join("qaqm").join(layout::ACTIVE_INCLUDE_FILE);
        assert!(text(&include).contains("[IncludePersistBridge_qaqm_state_a1]\ninclude = cache\\qaqm_state_a1.ini\n"));
        let scope = f.manager.scope(ENDFIELD).unwrap();
        assert!(runtime::is_synced(&scope).unwrap());

        let removed = f.manager.remove(ENDFIELD, Some(&ids(&[BRIDGE]))).unwrap();
        assert!(text(&f.shared).contains("other\\keep = 9") && !text(&f.shared).contains("ridge_a1"));
        assert!(!text(&f.native).contains("bridge_a1"));
        assert!(!values(&f.manager).iter().any(|value| value.starts_with(BRIDGE)));
        f.manager.restore(ENDFIELD, removed.backup_id.unwrap()).unwrap();
        assert_eq!([&f.shared, &f.native].map(|file| fs::read(file).unwrap()), before);
        assert!(f.manager.restore(ENDFIELD, removed.backup_id.unwrap()).is_err(), "only once");
        f.manager.set_enabled(ENDFIELD, false).unwrap();
        assert!(text(&include).contains("qaqm_state_a1.ini"), "old Mods need the declarations all the same");
    }

    #[test]
    fn a_removal_that_fails_halfway_is_taken_back_and_a_later_save_prevents_undoing() {
        let f = fixture();
        let original = fs::read(&f.shared).unwrap();
        f.manager.prepare(ENDFIELD, &PrepareOptions::default()).unwrap();
        // The game reads the native file, so it cannot be replaced.
        let reader = fs::OpenOptions::new().read(true).share_mode(1).open(&f.native).unwrap();
        assert!(f.manager.remove(ENDFIELD, Some(&ids(&[BRIDGE]))).is_err());
        assert_eq!(fs::read(&f.shared).unwrap(), original);
        drop(reader);
        let removed = f.manager.remove(ENDFIELD, Some(&ids(&[BRIDGE]))).unwrap();
        let without = fs::read(&f.shared).unwrap();
        let saved = text(&f.native) + "$\\qaqm\\persist\\bridge_a1\\size = 6\n";
        fs::write(&f.native, saved).unwrap();
        assert!(f.manager.restore(ENDFIELD, removed.backup_id.unwrap()).is_err());
        assert_eq!(fs::read(&f.shared).unwrap(), without);
        assert!(text(&f.native).contains("size = 6"));
        assert!(values(&f.manager).contains(&format!("{BRIDGE} size=6")), "a new save brings the state back");
    }

    #[test]
    fn two_versions_of_a_state_are_both_kept_and_not_removed() {
        let f = fixture();
        write(&f.root.join("qaqm_cache/qaqm_state_a1.ini"), &STATE.replace("= 2", "= 7"));
        assert_eq!(f.manager.list(ENDFIELD, &ListOptions::default()).unwrap().conflicts, 1);
        assert!(f.manager.remove(ENDFIELD, Some(&ids(&[BRIDGE]))).is_err());
    }

    #[test]
    fn a_value_the_loader_dropped_comes_back_when_its_mod_is_enabled() {
        let f = fixture();
        let pack = f.mods.join("洛茜").join("New");
        f.manager.prepare(ENDFIELD, &PrepareOptions::default()).unwrap();
        write(&pack.join("main.ini"), "namespace = NewPack\n[Constants]\nglobal persist $part = 1\n");
        write(&pack.join("main.efvk"), "namespace = NewPack\n[Constants]\nglobal persist $nativeOnly = 2\nglobal persist $part = 9\n");
        f.manager.prepare(ENDFIELD, &PrepareOptions { dirs: vec![pack], publish: true }).unwrap();
        assert!(values(&f.manager).contains(&"local:newpack nativeonly=2,part=1".to_owned()));
        // The game saves a value, and forgets it the next time.
        let user = text(&f.shared).replace("$\\other", "$\\newpack\\part = 3\r\n$\\other");
        fs::write(&f.shared, &user).unwrap();
        assert!(values(&f.manager).contains(&"local:newpack nativeonly=2,part=3".to_owned()));
        fs::write(&f.shared, user.replace("$\\newpack\\part = 3\r\n", "")).unwrap();
        f.manager.prepare(ENDFIELD, &PrepareOptions::default()).unwrap();
        let saved = f.root.join("qaqm/qaqr_saved.ini");
        assert_eq!(text(&saved), "[Constants]\n$\\newpack\\part = 3\n");
        fs::rename(f.mods.join("洛茜/DISABLED_Pack"), f.mods.join("洛茜/Pack")).unwrap();
        f.manager.prepare(ENDFIELD, &PrepareOptions::default()).unwrap();
        assert!(text(&saved).contains("\\hair = 5\n"), "a value of the first managers fills the gap");
    }

    #[test]
    fn a_mod_that_moves_to_another_library_takes_its_values_along() {
        let work = tempfile::tempdir().unwrap();
        let (efmi, efmr) = (work.path().join("XXMI/EFMI"), work.path().join("EFMR"));
        let (from_mods, to_mods) = (efmi.join("Mods"), efmr.join("Mods"));
        write(&efmi.join("d3dx.ini"), "[Include]\n");
        write(&efmi.join("d3dx_user.ini"), "[Constants]\n$\\qaqm\\persist\\bridge_a1\\size = 3\n$\\pack\\hair = 5\n$\\stay\\tone = 2\n");
        write(&efmi.join("qaqm/cache/qaqm_state_a1.ini"), STATE);
        let (from, to) = (from_mods.join("洛茜").join("Pack"), to_mods.join("洛茜").join("Pack"));
        write(&from.join("body.ini"), "; Persisted state is hosted by qaqm_state_a1.ini\nnamespace = Pack\n[Constants]\nglobal persist $hair = 1\n");
        write(&from_mods.join("洛茜/DISABLED_Stay/stay.ini"), "namespace = Stay\n[Constants]\nglobal persist $tone = 0\n");
        write(&efmr.join("d3dx.ini"), "[Include]\n");
        write(&efmr.join("efmr.dll"), "runtime");
        let manager = manager(&from_mods, &work.path().join("profile"));
        assert_eq!(values(&manager), [format!("{BRIDGE} size=3"), "local:pack hair=5".into(), "local:stay tone=2".into()]);
        store::set(&store::owner(&from), "selection", "cover.png").unwrap();
        let removed = manager.remove(ENDFIELD, Some(&ids(&["local:pack"]))).unwrap();
        manager.restore(ENDFIELD, removed.backup_id.unwrap()).unwrap();

        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(&from, &to).unwrap();
        let relocation = Relocation { game_id: ENDFIELD, from_mods: &from_mods, to_mods: &to_mods, from_dir: &from, to_dir: &to };
        relocate_mod(&relocation).unwrap();
        assert_eq!(store::text(&store::owner(&to), "selection").unwrap().as_deref(), Some("cover.png"));
        assert_eq!(store::text(&store::owner(&from), "selection").unwrap(), None);
        let count = |scope: &str| -> i64 {
            store::with(|db| Ok(db.query_row("SELECT count(*) FROM history WHERE scope=?", [scope], |row| row.get(0))?)).unwrap()
        };
        assert_eq!((count(&scope_of(ENDFIELD, &from_mods)), count(&scope_of(ENDFIELD, &to_mods))), (0, 1));
        assert_eq!(text(&efmr.join("qaqm/cache/qaqm_state_a1.ini")), STATE);

        // The new folder has no d3dx_user.ini of its own; the values read the same.
        *manager.host.mods.lock().unwrap() = to_mods;
        assert_eq!(values(&manager), [format!("{BRIDGE} size=3"), "local:pack hair=5".into()]);
        *manager.host.mods.lock().unwrap() = from_mods;
        assert_eq!(values(&manager), ["local:stay tone=2"]);
    }
}
