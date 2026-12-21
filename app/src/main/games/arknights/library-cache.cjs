"use strict";

// Browsing only. Launch, conflict checks and writes always resolve live files.
// Each worker owns its own cache so opening a character never queues behind
// the background inventory, including during the first build.
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { DatabaseSync } = require("node:sqlite");
const store = require("../../mods/store.cjs");
const labels = require("../../mods/arknights-import-labels.cjs");
const files = require("./files.cjs");

const hash = value => createHash("sha256").update(value).digest("hex");
const fields = [files.BINDING_FIELD, "arknights-bundles", "tagsSource", labels.FIELD, "metadata"];

// Bound resource classification depends on names and paths, not pixels.
// A directory changes when an entry appears, disappears or is renamed.
// Manifests and tags also need to catch edits in place.
function stamp(root, relatives) {
  const h = createHash("sha256");
  for (const relative of relatives) {
    const file = relative ? path.join(root, relative) : root;
    if (!files.inside(file, root)) return null;
    const stat = fs.lstatSync(file, { bigint: true, throwIfNoEntry: false });
    if (!stat || stat.isSymbolicLink()) return null;
    h.update([stat.dev, stat.ino, stat.size, stat.mtimeNs, stat.ctimeNs].join(":") + "\n");
  }
  return h.digest("hex");
}

function watched(root, listing) {
  const relatives = [];
  for (const [dir, entries] of listing) {
    relatives.push(path.relative(root, dir));
    for (const file of entries) {
      if (file.name === files.RESOURCE_MANIFEST || (dir === root && file.name.toLowerCase() === "tags.json")) {
        relatives.push(path.relative(root, path.join(dir, file.name)));
      }
    }
  }
  return relatives;
}

function createLibraryCache(folder, lane) {
  let db, read, write;
  try {
    // v4 groups loose resources and legacy aliases by their playable part.
    const file = path.join(folder, lane + "-v4.sqlite");
    files.assertNoLinks(file);
    fs.mkdirSync(folder, { recursive: true });
    db = new DatabaseSync(file);
    db.exec("PRAGMA busy_timeout=250; CREATE TABLE IF NOT EXISTS entries (directory TEXT PRIMARY KEY, signature TEXT, stamp TEXT, watched TEXT, result TEXT, digest TEXT)");
    read = db.prepare("SELECT * FROM entries WHERE directory=?");
    write = db.prepare("INSERT OR REPLACE INTO entries VALUES(?,?,?,?,?,?)");
  } catch { close(); }
  function close() {
    try { db?.close(); } catch { /* An unavailable cache must never prevent browsing. */ }
    db = null;
  }
  function routes() {
    if (!db) return [];
    try {
      return db.prepare("SELECT directory, json_extract(result, '$.routes') AS bundles FROM entries WHERE json_type(result, '$.routes')='array'")
        .all().map(row => [row.directory, JSON.parse(row.bundles)]);
    } catch { return []; }
  }
  function batch({ fast = false, library = null } = {}, iterate) {
    const stats = { reused: 0, scanned: 0, provisional: false };
    const live = new Set(), updates = [], invalid = [];
    const get = (directory, variant, scan) => {
      live.add(directory);
      let signature;
      if (db) {
        const owner = store.owner(directory);
        const h = createHash("sha256").update(variant);
        for (const field of fields) h.update("\0").update(store.get(owner, field) || "");
        signature = h.digest("hex");
        try {
          const row = read.get(directory);
          if (row && row.signature === signature && hash(row.watched + row.result) === row.digest &&
              (fast || stamp(directory, JSON.parse(row.watched)) === row.stamp)) {
            const result = JSON.parse(row.result);
            // Only the old unbound entries need their package controls and
            // loose operator classification re-evaluated.
            if (!result.subjects?.length || result.bundles.length || result.packageMode) {
              stats.reused++;
              if (fast) stats.provisional = true;
              return result;
            }
          }
        } catch { /* Missing files and corrupt entries are reclassified below. */ }
      }
      stats.scanned++;
      const listing = new Map();
      let value;
      try { value = scan(listing); }
      catch (error) { invalid.push(directory); throw error; }
      if (db && listing.size) {
        try {
          const names = watched(directory, listing);
          const current = stamp(directory, names);
          if (current) {
            const watch = JSON.stringify(names), result = JSON.stringify(value);
            updates.push([directory, signature, current, watch, result, hash(watch + result)]);
          }
        } catch { /* A concurrent edit will be picked up by the next refresh. */ }
      }
      return value;
    };
    const result = iterate(get);
    if (db) {
      try {
        const stale = library ? db.prepare("SELECT directory FROM entries").all()
          .filter(row => !live.has(row.directory) && files.inside(row.directory, library)) : [];
        if (updates.length || stale.length || invalid.length) {
          db.exec("BEGIN");
          for (const values of updates) write.run(...values);
          const remove = db.prepare("DELETE FROM entries WHERE directory=?");
          for (const row of stale) remove.run(row.directory);
          for (const directory of invalid) remove.run(directory);
          db.exec("COMMIT");
        }
      } catch {
        try { if (db.isTransaction) db.exec("ROLLBACK"); } catch { /* Cache only. */ }
        close();
      }
    }
    return { result, stats };
  }
  return { batch, close, routes };
}

module.exports = { createLibraryCache };
