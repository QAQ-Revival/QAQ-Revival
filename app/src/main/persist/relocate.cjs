"use strict";

// What the manager keeps by a Mod's location, carried along when the Mod's folder moves from one Mod root to another
// into the folder of the same item. Within one root store.move() is enough; across roots the saved states change scope
// (`<game>|<Mod root>`) as well:
// - preferences and archive entries owned by the Mod follow its new location;
// - its bindings move to the new scope, with the source paths of the new place;
// - each state they bind, with its layers (the saved values, by namespace) and conflict marks, is copied to the new
//   scope; a bridge state's file goes into the new root's qaqm folder too. The old scope keeps a state only while a
//   Mod still there binds it;
// - a deletion backup whose states have all left the old scope goes with them.
const fs = require("node:fs");
const path = require("node:path");
const store = require("../mods/store.cjs");
const { sql } = store;

const scopeOf = (gameId, mods) => gameId + "|" + store.location(mods);
const underOwner = "(owner=? OR substr(owner,1,length(?)+1)=? || '/')";

function relocateMod({ gameId, fromMods, toMods, fromDir, toDir }) {
  const from = scopeOf(gameId, fromMods), to = scopeOf(gameId, toMods);
  const a = store.owner(fromDir), b = store.owner(toDir);
  const fromRoot = path.dirname(fromMods), toRoot = path.dirname(toMods);
  const files = [];
  store.transaction(() => {
    for (const table of ["preferences", "archive"]) {
      sql(`UPDATE ${table} SET owner=? || substr(owner,length(?)+1) WHERE ${underOwner}`).run(b, a, a, a, a);
    }
    const place = path.relative(toMods, toDir).split(path.sep), depth = path.relative(fromMods, fromDir).split(path.sep).length;
    const bound = sql(`SELECT owner,id,source FROM bindings WHERE scope=? AND ${underOwner}`).all(from, a, a, a);
    sql(`DELETE FROM bindings WHERE scope=? AND ${underOwner}`).run(from, a, a, a);
    for (const row of bound) sql("INSERT OR IGNORE INTO bindings VALUES(?,?,?,?)").run(to, b + row.owner.slice(a.length), row.id,
      [...place, ...row.source.split("/").slice(depth)].join("/"));
    const moved = new Set();
    for (const id of new Set(bound.map(row => row.id))) {
      const state = sql("SELECT * FROM states WHERE scope=? AND id=?").get(from, id);
      if (!state) continue;
      sql(`INSERT INTO states(scope,id,kind,name,ns,defaults,modified,removed) VALUES(?,?,?,?,?,?,?,?)
           ON CONFLICT(scope,id) DO NOTHING`).run(to, id, state.kind, state.name, state.ns, state.defaults, state.modified, state.removed);
      // A value the new scope already holds is newer than the one carried over.
      if (state.ns) sql("INSERT OR IGNORE INTO layers SELECT ?,layer,ns,content,modified FROM layers WHERE scope=? AND ns=?").run(to, from, state.ns);
      const conflict = store.get(from, "conflict:" + id);
      if (conflict != null && store.get(to, "conflict:" + id) == null) store.set(to, "conflict:" + id, conflict);
      if (state.kind === "bridge") files.push(state.name);
      if (sql("SELECT 1 FROM bindings WHERE scope=? AND id=?").get(from, id)) continue;
      sql("DELETE FROM states WHERE scope=? AND id=?").run(from, id);
      if (state.ns && !sql("SELECT 1 FROM states WHERE scope=? AND ns=?").get(from, state.ns)) sql("DELETE FROM layers WHERE scope=? AND ns=?").run(from, state.ns);
      store.set(from, "conflict:" + id, null);
      moved.add(id);
    }
    if (moved.size) {
      for (const entry of sql("SELECT id,payload FROM history WHERE scope=? AND status NOT IN ('removing','restoring')").all(from)) {
        const rows = JSON.parse(store.loadBytes(entry.payload)).rows || [];
        if (rows.some(row => moved.has(row.id)) && rows.every(row => !sql("SELECT 1 FROM states WHERE scope=? AND id=?").get(from, row.id))) {
          sql("UPDATE history SET scope=? WHERE id=?").run(to, entry.id);
        }
      }
    }
  });
  // The old root keeps its copy: its include list may still name the file.
  for (const name of files) {
    const source = path.join(fromRoot, name), target = path.join(toRoot, name);
    if (!fs.existsSync(source) || fs.existsSync(target)) continue;
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.copyFileSync(source, target, fs.constants.COPYFILE_EXCL);
  }
}

// The states of scripts that are called after their path, when folders inside one root were renamed. moved(name) gives
// the new name of "mods\\<path>", in lower case as the runtime writes them, or null when it stays.
function renameNamespaces(scope, moved) {
  store.transaction(() => {
    for (const { id, ns } of sql("SELECT id,ns FROM states WHERE scope=? AND kind='local' AND substr(ns,1,5)='mods\\'").all(scope)) {
      const next = moved(ns), state = "local:" + next;
      if (!next || sql("SELECT 1 FROM states WHERE scope=? AND id=?").get(scope, state)) continue;
      sql("UPDATE states SET id=?,name=?,ns=? WHERE scope=? AND id=?").run(state, next.slice(5), next, scope, id);
      sql("UPDATE OR IGNORE bindings SET id=? WHERE scope=? AND id=?").run(state, scope, id);
      sql("UPDATE OR IGNORE layers SET ns=? WHERE scope=? AND ns=?").run(next, scope, ns);
      const conflict = store.get(scope, "conflict:" + id);
      if (conflict != null) { store.set(scope, "conflict:" + state, conflict); store.set(scope, "conflict:" + id, null); }
    }
  });
}

module.exports = { relocateMod, renameNamespaces, scopeOf };
