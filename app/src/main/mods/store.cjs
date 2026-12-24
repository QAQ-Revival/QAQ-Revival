"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const zlib = require("node:zlib");
const { DatabaseSync } = require("node:sqlite");
const { getDataRoot } = require("../runtime/data-paths.cjs");

let connection, openedRoot;
const statements = new Map();
const directory = () => path.join(process.env.QAQR_DATA_DIR || getDataRoot(), "Manager");
function database() {
  if (connection) return connection;
  const root = directory();
  fs.mkdirSync(root, { recursive: true });
  const db = new DatabaseSync(path.join(root, "mods.sqlite"), { timeout: 10000 });
  try {
    db.exec('PRAGMA busy_timeout=10000; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;');
    db.exec(`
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
      );
    `);
    openedRoot = path.resolve(root);
    connection = db;
    return db;
  } catch (error) {
    db.close();
    throw error;
  }
}
function close() {
  statements.clear();
  connection?.close();
  connection = null;
  openedRoot = null;
}
function sql(query) {
  if (!statements.has(query)) statements.set(query, database().prepare(query));
  return statements.get(query);
}
function transaction(action) {
  const db = database();
  if (db.isTransaction) return action();
  db.exec("BEGIN IMMEDIATE");
  try {
    const result = action();
    db.exec("COMMIT");
    return result;
  } catch (error) {
    if (db.isTransaction) db.exec("ROLLBACK");
    throw error;
  }
}
function location(dir, dataRoot = path.dirname(directory())) {
  const absolute = path.resolve(dir);
  const rel = path.relative(dataRoot, absolute);
  return (!rel.startsWith("..") && !path.isAbsolute(rel) ? "data/" + rel : absolute).replaceAll("\\", "/").toLowerCase();
}
function owner(dir, dataRoot) {
  const parent = path.dirname(dir);
  // Historical Arknights libraries also used DISABLE_. Keep the same owner
  // after the first toggle, without changing names in other loaders.
  const prefix = /(?:^|[\\/])Arknights[\\/]Mods[\\/][^\\/]+$/i.test(parent) ? /^DISABLED?_/i : /^DISABLED_/i;
  return location(path.join(parent, path.basename(dir).replace(prefix, "")), dataRoot);
}
function get(key, field) {
  return sql("SELECT value FROM preferences WHERE owner=? AND field=?").get(key, field)?.value;
}
function set(key, field, value) {
  if (value == null) sql("DELETE FROM preferences WHERE owner=? AND field=?").run(key, field);
  else sql("INSERT INTO preferences VALUES (?,?,?) ON CONFLICT(owner,field) DO UPDATE SET value=excluded.value WHERE value IS NOT excluded.value").run(key, field, value);
}
// Everything kept for a folder and what lies in it. The keys are paths, so what is below "a/b" sorts between "a/b/" and
// "a/b0"; asked for that way the index answers, however much is kept.
const BELOW = "(owner=? OR owner>? AND owner<?)";
const below = key => [key, key + "/", key + "0"];
function scopes() {
  const found = [];
  for (let next = ""; (next = sql("SELECT min(scope) scope FROM bindings WHERE scope>?").get(next).scope) != null;) found.push(next);
  return found;
}
function move(from, to) {
  const a = owner(from), b = owner(to);
  if (a === b) return;
  transaction(() => {
    for (const scope of scopes()) {
      const modRoot = scope.slice(scope.indexOf("|") + 1);
      const rows = sql("SELECT id,source,owner FROM bindings WHERE scope=? AND " + BELOW).all(scope, ...below(a));
      if (rows.length && b.startsWith(modRoot + "/")) {
        const levels = key => key.slice(modRoot.length + 1).split("/").length;
        const place = path.resolve(to).split(path.sep).slice(-levels(b));
        for (const row of rows) {
          const source = [...place, ...row.source.split("/").slice(levels(a))].join("/");
          sql("UPDATE bindings SET source=? WHERE scope=? AND owner=? AND id=? AND source=?").run(source, scope, row.owner, row.id, row.source);
        }
      }
      sql("UPDATE bindings SET owner=? || substr(owner,length(?)+1) WHERE scope=? AND " + BELOW).run(b, a, scope, ...below(a));
    }
    for (const table of ["preferences", "archive"]) {
      sql("UPDATE " + table + " SET owner=? || substr(owner,length(?)+1) WHERE " + BELOW).run(b, a, ...below(a));
    }
  });
}
function digest(bytes) {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}
function saveBytes(bytes) {
  const hash = digest(bytes);
  if (!sql("SELECT 1 FROM blobs WHERE hash=?").get(hash)) {
    sql("INSERT OR IGNORE INTO blobs VALUES (?,?)").run(hash, zlib.deflateRawSync(bytes, { level: 1 }));
  }
  return hash;
}
function loadBytes(hash) {
  const bytes = zlib.inflateRawSync(sql("SELECT bytes FROM blobs WHERE hash=?").get(hash).bytes);
  if (digest(bytes) !== hash) throw Error("Archive checksum mismatch");
  return bytes;
}
function archive(key, name, bytes) {
  const hash = saveBytes(bytes);
  sql("INSERT OR IGNORE INTO archive VALUES (?,?,?,?)").run(key, name, hash, Date.now());
  return hash;
}
function connectedRoot() { return openedRoot; }
module.exports = { connectedRoot, directory, database, close, sql, transaction, location, owner, get, set, move, digest, archive, saveBytes, loadBytes };
