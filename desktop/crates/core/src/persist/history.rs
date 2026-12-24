//! Removing remembered values so that they can be put back.
//!
//! Values are in the loader's files as well as in the store. A removal keeps only the lines it
//! takes out, with their places and exact line endings; putting them back must fit every file
//! before the first one is written.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{OptionalExtension as _, params};

use super::{
    manager::{RemovedStates, Scope, StateChange},
    migration::conflict_field,
    runtime::{self, Layer, Stable, Values, conflict},
};
use crate::{mods::store, prelude::*, support::js};

#[derive(Default, Serialize, Deserialize)]
struct Removal {
    rows: Vec<RemovedRow>,
    /// By the layer's name.
    files: BTreeMap<String, RemovedLines>,
}

#[derive(Default, Serialize, Deserialize)]
struct RemovedRow {
    id: String,
    defaults: String,
    ns: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    shared: Option<Values>,
    #[serde(skip_serializing_if = "Option::is_none")]
    native: Option<Values>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dormant: Option<Values>,
}

impl RemovedRow {
    fn layer(&self, layer: Layer) -> &Option<Values> {
        match layer {
            Layer::Shared => &self.shared,
            Layer::Native => &self.native,
            Layer::Dormant => &self.dormant,
        }
    }

    fn variables(&self) -> Result<Values> {
        Ok(serde_json::from_str(&self.defaults)?)
    }
}

#[derive(Serialize, Deserialize)]
struct RemovedLines {
    file: String,
    /// Line number and text.
    removed: Vec<(usize, String)>,
    /// Hashes of the whole file.
    before: String,
    after: String,
}

/// Variables to take out, by namespace.
type Targets = HashMap<String, HashSet<String>>;

/// A file to rewrite.
struct Plan {
    file: PathBuf,
    /// The version the file has to have.
    before: String,
    next: String,
}

fn filter(text: &str, targets: &Targets) -> (String, Vec<(usize, String)>) {
    let (mut kept, mut removed) = (String::with_capacity(text.len()), Vec::new());
    let mut active = true;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let content = line.trim_end();
        active = runtime::starts_section(content).unwrap_or(active);
        let is_target = active
            && runtime::assignment(content)
                .is_some_and(|found| targets.get(&found.namespace).is_some_and(|names| names.contains(&found.name)));
        if is_target {
            removed.push((index, line.to_owned()));
        } else {
            kept.push_str(line);
        }
    }
    (kept, removed)
}

fn restore_lines(text: &str, removed: &[(usize, String)]) -> String {
    let mut lines = text.split_inclusive('\n');
    let mut result = String::with_capacity(text.len());
    let mut count = 0;
    for (index, line) in removed {
        while count < *index
            && let Some(kept) = lines.next()
        {
            result.push_str(kept);
            count += 1;
        }
        result.push_str(line);
        count += 1;
    }
    lines.for_each(|line| result.push_str(line));
    result
}

/// What the files become. Recovering skips those already written.
fn plan_files(scope: &Scope, data: &mut Removal, restore: bool, recovering: bool) -> Result<Vec<Plan>> {
    let mut targets = Targets::new();
    for row in data.rows.iter().filter(|row| !row.ns.is_empty()) {
        targets.insert(row.ns.clone(), row.variables()?.into_iter().map(|(name, _)| name).collect());
    }
    let mut plans = Vec::new();
    if targets.is_empty() {
        return Ok(plans);
    }
    for (layer, file) in runtime::runtime_files(scope)? {
        let Stable { before, text } = runtime::read_stable(&file)?;
        let path = file.to_string_lossy().into_owned();
        let Some(old) = data.files.get(layer.name()) else {
            if restore || recovering {
                return Err(conflict());
            }
            let (after, removed) = filter(&text, &targets);
            let lines = RemovedLines {
                file: path,
                before: store::digest(text.as_bytes()),
                after: store::digest(after.as_bytes()),
                removed,
            };
            if !lines.removed.is_empty() {
                plans.push(Plan { file, before, next: after });
            }
            data.files.insert(layer.name().to_owned(), lines);
            continue;
        };
        if path != old.file {
            return Err(conflict());
        }
        let (from, to) = if restore { (&old.after, &old.before) } else { (&old.before, &old.after) };
        let hash = store::digest(text.as_bytes());
        if recovering && hash == *to {
            continue;
        }
        if hash != *from {
            return Err(conflict());
        }
        if old.removed.is_empty() {
            continue;
        }
        let next = if restore { restore_lines(&text, &old.removed) } else { filter(&text, &targets).0 };
        if store::digest(next.as_bytes()) != *to {
            return Err(conflict());
        }
        plans.push(Plan { file, before, next });
    }
    Ok(plans)
}

fn apply(plans: &[Plan]) -> Result<()> {
    plans.iter().try_for_each(|plan| runtime::replace(&plan.file, &plan.next, &plan.before))
}

fn load(payload: &str) -> Result<Removal> {
    Ok(serde_json::from_slice(&store::load_bytes(payload)?)?)
}

fn set_status(id: i64, status: &str) -> Result<()> {
    store::with(|db| {
        db.prepare_cached("UPDATE history SET status=? WHERE id=?")?.execute(params![status, id])?;
        Ok(())
    })
}

/// Whether an operation was cut short.
pub(super) fn is_unfinished(scope: &Scope) -> Result<bool> {
    store::with(|db| {
        let mut statement =
            db.prepare_cached("SELECT 1 FROM history WHERE scope=? AND status IN ('removing','restoring')")?;
        Ok(statement.exists([&scope.key])?)
    })
}

/// Undoes an operation that was cut short.
pub(super) fn recover(scope: &Scope) -> Result<()> {
    let rows: Vec<(i64, String, String)> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT id,status,payload FROM history WHERE scope=? AND status IN ('removing','restoring')")?
            .query_map([&scope.key], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    })?;
    for (id, status, payload) in rows {
        let was_removal = status == "removing";
        apply(&plan_files(scope, &mut load(&payload)?, was_removal, true)?)?;
        set_status(id, if was_removal { "cancelled" } else { "saved" })?;
    }
    Ok(())
}

/// Writes the files, then the store. When the files cannot all be written, those that were go back.
fn commit(scope: &Scope, id: i64, plans: &[Plan], data: &Removal, restoring: bool) -> Result<()> {
    let result = apply(plans).and_then(|()| {
        store::transaction(|| {
            for row in &data.rows {
                store::with(|db| {
                    db.prepare_cached("UPDATE states SET removed=? WHERE scope=? AND id=?")?
                        .execute(params![if restoring { 0 } else { id }, scope.key, row.id])?;
                    Ok(())
                })?;
                if row.ns.is_empty() {
                    continue;
                }
                let variables = row.variables()?;
                for layer in Layer::ALL {
                    let mut values = runtime::layer_values(scope, layer, &row.ns)?;
                    values.retain(|name, _| !variables.contains_key(name));
                    if restoring {
                        values.extend(row.layer(layer).clone().unwrap_or_default());
                    }
                    runtime::save_layer(scope, layer, &row.ns, &values, chrono::Utc::now().timestamp_millis())?;
                }
            }
            set_status(id, if restoring { "restored" } else { "saved" })
        })
    });
    if result.is_err() {
        recover(scope)?;
    }
    result
}

/// A state to remove: id, defaults and namespace.
pub(super) type StateRow = (String, String, String);

pub(super) fn remove(scope: &Scope, rows: Vec<StateRow>) -> Result<StateChange> {
    if rows.is_empty() {
        return Ok(StateChange::default());
    }
    let mut data = Removal::default();
    let mut namespaces = HashSet::new();
    for (id, defaults, ns) in rows {
        // Values of two versions, two states of one namespace, or a state two Mods share: removing
        // one would take something else along.
        let is_shared = !ns.is_empty()
            && store::with(|db| {
                let mut statement = db.prepare_cached("SELECT count(DISTINCT owner) FROM bindings WHERE scope=? AND id=?")?;
                Ok(statement.query_row([&scope.key, &id], |row| row.get::<_, i64>(0))? > 1)
            })?;
        let is_double = !ns.is_empty() && !namespaces.insert(ns.clone());
        if is_shared || is_double || store::get(&scope.key, &conflict_field(&id))?.is_some() {
            return Err(conflict());
        }
        let mut row = RemovedRow { id, defaults, ns, ..Default::default() };
        if !row.ns.is_empty() {
            let variables = row.variables()?;
            let values = |layer| -> Result<Option<Values>> {
                let mut values = runtime::layer_values(scope, layer, &row.ns)?;
                values.retain(|name, _| variables.contains_key(name));
                Ok(Some(values))
            };
            let (shared, native, dormant) = (values(Layer::Shared)?, values(Layer::Native)?, values(Layer::Dormant)?);
            row = RemovedRow { shared, native, dormant, ..row };
        }
        data.rows.push(row);
    }
    let plans = plan_files(scope, &mut data, false, false)?;
    let id = store::transaction(|| {
        let hash = store::save_bytes(js::stringify(&data).as_bytes())?;
        store::load_bytes(&hash)?;
        store::with(|db| {
            db.prepare_cached("INSERT INTO history(scope,created,count,status,payload) VALUES(?,?,?,'removing',?)")?
                .execute(params![scope.key, chrono::Utc::now().timestamp_millis(), data.rows.len() as i64, hash])?;
            Ok(db.last_insert_rowid())
        })
    })?;
    commit(scope, id, &plans, &data, false)?;
    Ok(StateChange { count: data.rows.len(), backup_id: Some(id) })
}

pub(super) fn restore(scope: &Scope, id: i64) -> Result<StateChange> {
    let payload: Option<String> = store::with(|db| {
        Ok(db
            .prepare_cached("SELECT payload FROM history WHERE id=? AND scope=? AND status='saved'")?
            .query_row(params![id, scope.key], |row| row.get(0))
            .optional()?)
    })?;
    let mut data = load(&payload.ok_or_else(conflict)?)?;
    for row in &data.rows {
        let current: Option<(i64, String)> = store::with(|db| {
            Ok(db
                .prepare_cached("SELECT removed,defaults FROM states WHERE scope=? AND id=?")?
                .query_row([&scope.key, &row.id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?)
        })?;
        if current.is_none_or(|(removed, defaults)| removed != id || defaults != row.defaults) {
            return Err(conflict());
        }
    }
    let plans = plan_files(scope, &mut data, true, false)?;
    set_status(id, "restoring")?;
    commit(scope, id, &plans, &data, true)?;
    Ok(StateChange { count: data.rows.len(), backup_id: None })
}

/// Removals that can be put back, the last one first.
pub(super) fn list(scope: &Scope) -> Result<Vec<RemovedStates>> {
    store::with(|db| {
        Ok(db
            .prepare_cached("SELECT id,created,count FROM history WHERE scope=? AND status='saved' ORDER BY id DESC")?
            .query_map([&scope.key], |row| {
                Ok(RemovedStates { id: row.get(0)?, created: row.get(1)?, count: row.get::<_, i64>(2)?.unsigned_abs() })
            })?
            .collect::<rusqlite::Result<_>>()?)
    })
}
