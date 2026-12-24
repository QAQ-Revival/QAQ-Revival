//! What the manager keeps by a Mod's location, carried along when the Mod's folder moves from one
//! Mod library to another, into the folder of the same item.
//!
//! Within one library [`store::move_owner`] is enough. Across libraries the saved states change
//! their scope as well. The old scope keeps a state only while a Mod still there uses it, and a
//! removal whose states have all left goes with them.

use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
};

use rusqlite::{Connection, OptionalExtension as _, params};

use super::migration::conflict_field;
use crate::{
    characters::shelves::levels_below,
    mods::store::{self, UNDER_OWNER},
    prelude::*,
};

#[derive(Clone, Copy, Debug)]
pub struct Relocation<'a> {
    pub game_id: &'a str,
    pub from_mods: &'a Path,
    pub to_mods: &'a Path,
    pub from_dir: &'a Path,
    pub to_dir: &'a Path,
}

/// The key the saved states of one library are kept under.
pub fn scope_of(game_id: &str, mods: &Path) -> String {
    format!("{game_id}|{}", store::location(mods))
}

/// Call it once the folder was moved.
pub fn relocate_mod(relocation: &Relocation) -> Result<()> {
    let Relocation { game_id, from_mods, to_mods, from_dir, to_dir } = *relocation;
    let (from, to) = (scope_of(game_id, from_mods), scope_of(game_id, to_mods));
    let (old, new) = (store::owner(from_dir), store::owner(to_dir));
    let files = store::transaction(|| {
        store::with(|db| {
            for table in ["preferences", "archive"] {
                let sql = format!("UPDATE {table} SET owner=?2 || substr(owner,length(?1)+1) WHERE {UNDER_OWNER}");
                db.prepare_cached(&sql)?.execute([&old, &new])?;
            }
            let levels = |mods, folder| levels_below(mods, folder).unwrap_or_default();
            let place = Place { levels: levels(from_mods, from_dir).len(), new: levels(to_mods, to_dir) };
            move_states(db, &from, &to, &move_bindings(db, [&from, &to], [&old, &new], &place)?)
        })
    })?;
    // The old folder keeps its copy: its include list may still name the file.
    let (Some(from_root), Some(to_root)) = (from_mods.parent(), to_mods.parent()) else { return Ok(()) };
    for name in files {
        let (source, target) = (from_root.join(&name), to_root.join(&name));
        if !source.exists() || target.exists() {
            continue;
        }
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut output = OpenOptions::new().write(true).create_new(true).open(&target)?;
        std::io::copy(&mut fs::File::open(source)?, &mut output)?;
    }
    Ok(())
}

/// How many levels led to the Mod in its old library, and those that lead to it in the new one.
struct Place {
    levels: usize,
    new: Vec<String>,
}

/// Returns the ids of the states the Mod uses.
fn move_bindings(
    db: &Connection,
    [from, to]: [&str; 2],
    [old, new]: [&str; 2],
    place: &Place,
) -> Result<Vec<String>> {
    let bound: Vec<(String, String, String)> = db
        .prepare_cached(&format!("SELECT owner,id,source FROM bindings WHERE {UNDER_OWNER} AND scope=?2"))?
        .query_map([old, from], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    db.prepare_cached(&format!("DELETE FROM bindings WHERE {UNDER_OWNER} AND scope=?2"))?.execute([old, from])?;
    let mut ids: Vec<String> = Vec::new();
    for (owner, id, source) in bound {
        let owner = format!("{new}{}", &owner[old.len()..]);
        let below = source.split('/').skip(place.levels);
        let source = place.new.iter().map(String::as_str).chain(below).collect::<Vec<_>>().join("/");
        db.prepare_cached("INSERT OR IGNORE INTO bindings VALUES(?,?,?,?)")?.execute([to, &owner, &id, &source])?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Carries the states of scripts that are called after their path along when folders inside one
/// library were renamed. `moved` gives the new name of `mods\\<path>`, in lower case as the runtime
/// writes them, or nothing when it stays.
pub(crate) fn rename_namespaces(scope: &str, moved: impl Fn(&str) -> Option<String>) -> Result<()> {
    store::transaction(|| {
        store::with(|db| {
            let states: Vec<(String, String)> = db
                .prepare_cached(r"SELECT id,ns FROM states WHERE scope=? AND kind='local' AND substr(ns,1,5)='mods\'")?
                .query_map([scope], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (id, namespace) in states {
                let Some(next) = moved(&namespace) else { continue };
                let state = format!("local:{next}");
                if db.prepare_cached("SELECT 1 FROM states WHERE scope=? AND id=?")?.exists([scope, &state])? {
                    continue;
                }
                let name = next.get(5..).unwrap_or_default();
                db.prepare_cached("UPDATE states SET id=?,name=?,ns=? WHERE scope=? AND id=?")?
                    .execute([&state, name, &next, scope, &id])?;
                db.prepare_cached("UPDATE OR IGNORE bindings SET id=? WHERE scope=? AND id=?")?
                    .execute([&state, scope, &id])?;
                db.prepare_cached("UPDATE OR IGNORE layers SET ns=? WHERE scope=? AND ns=?")?
                    .execute([&next, scope, &namespace])?;
                if let Some(conflict) = store::get(scope, &conflict_field(&id))? {
                    store::set(scope, &conflict_field(&state), conflict)?;
                    store::set(scope, &conflict_field(&id), None::<&str>)?;
                }
            }
            Ok(())
        })
    })
}

/// Copies the states to the new scope and returns the state files that belong to them.
fn move_states(db: &Connection, from: &str, to: &str, ids: &[String]) -> Result<Vec<String>> {
    let exists = |sql: &str, key: &str| -> Result<bool> { Ok(db.prepare_cached(sql)?.exists([from, key])?) };
    let mut files = Vec::new();
    let mut moved = HashSet::new();
    for id in ids {
        let state: Option<(String, String, String)> = db
            .prepare_cached("SELECT kind,name,ns FROM states WHERE scope=? AND id=?")?
            .query_row([from, id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .optional()?;
        let Some((kind, name, namespace)) = state else { continue };
        db.prepare_cached(
            "INSERT OR IGNORE INTO states(scope,id,kind,name,ns,defaults,modified,removed)
             SELECT ?1,id,kind,name,ns,defaults,modified,removed FROM states WHERE scope=?2 AND id=?3",
        )?
        .execute([to, from, id])?;
        if !namespace.is_empty() {
            // A value the new scope already holds is newer than the one carried over.
            db.prepare_cached(
                "INSERT OR IGNORE INTO layers SELECT ?1,layer,ns,content,modified FROM layers WHERE scope=?2 AND ns=?3",
            )?
            .execute([to, from, &namespace])?;
        }
        let field = conflict_field(id);
        if let Some(conflict) = store::get(from, &field)?
            && store::get(to, &field)?.is_none()
        {
            store::set(to, &field, conflict)?;
        }
        if kind == "bridge" {
            files.push(name);
        }
        if exists("SELECT 1 FROM bindings WHERE scope=? AND id=?", id)? {
            continue;
        }
        db.prepare_cached("DELETE FROM states WHERE scope=? AND id=?")?.execute([from, id])?;
        if !namespace.is_empty() && !exists("SELECT 1 FROM states WHERE scope=? AND ns=?", &namespace)? {
            db.prepare_cached("DELETE FROM layers WHERE scope=? AND ns=?")?.execute([from, &namespace])?;
        }
        store::set(from, &field, None::<&str>)?;
        moved.insert(id.as_str());
    }
    if !moved.is_empty() {
        move_removals(db, from, to, &moved)?;
    }
    Ok(files)
}

fn move_removals(db: &Connection, from: &str, to: &str, moved: &HashSet<&str>) -> Result<()> {
    let removals: Vec<(i64, String)> = db
        .prepare_cached("SELECT id,payload FROM history WHERE scope=? AND status NOT IN ('removing','restoring')")?
        .query_map([from], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (removal, payload) in removals {
        let data: Value = serde_json::from_slice(&store::load_bytes(&payload)?)?;
        let ids: Vec<&str> = data["rows"].as_array().into_iter().flatten().filter_map(|row| row["id"].as_str()).collect();
        let mut stays = !ids.iter().any(|id| moved.contains(id));
        for id in &ids {
            stays |= db.prepare_cached("SELECT 1 FROM states WHERE scope=? AND id=?")?.exists([from, id])?;
        }
        if !stays {
            db.prepare_cached("UPDATE history SET scope=? WHERE id=?")?.execute(params![to, removal])?;
        }
    }
    Ok(())
}
