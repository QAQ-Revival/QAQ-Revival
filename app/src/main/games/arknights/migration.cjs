"use strict";

// Brings a library of the older layout, <character>/<Mod>, into the layout by part (layout.cjs).
// It runs by itself when the manager opens such a library, off the main thread. Everything is
// moved within the volume, nothing is copied. Each package is written to a journal before it is
// touched, so an interrupted run goes on where it stopped, and the journal can take the library back.
const fs = require("node:fs");
const path = require("node:path");
const files = require("./files.cjs");
const layout = require("./layout.cjs");
const filing = require("./filing.cjs");
const store = require("../../mods/store.cjs");
const { modId } = require("./reload.cjs");
const { MARKER: DEPLOYED } = require("./deployment.cjs");

const BACKUP = "LayoutBackup";
const JOURNAL = "journal.jsonl", SETTINGS = "settings.json", SUMMARY = "summary.json";
const SAVED = "arknights-layout/";
const BATCH = 100;
const { DISABLED, PENDING } = layout;
const lower = value => value.toLowerCase();
const folders = directory => {
  try { return fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory()); }
  catch (error) { if (error.code === "ENOENT") return []; throw error; }
};
const backupRoot = root => path.join(root, BACKUP);

// A library is brought over once. One without any older folder only gets the mark.
function needed(library) {
  return fs.existsSync(library) && !layout.current(library);
}
function setAside(library) {
  const pending = path.join(library, PENDING);
  const moved = [];
  try {
    for (const entry of folders(library)) {
      if (entry.name.startsWith(".")) continue;
      const from = path.join(library, entry.name), to = path.join(pending, entry.name);
      files.assertNoLinks(from);
      fs.mkdirSync(pending, { recursive: true });
      files.renameDirectory(from, to);
      moved.push([from, to]);
    }
  } catch (error) {
    // Nothing has been filed yet: the library goes back to what it was.
    for (const [from, to] of moved.reverse()) files.renameDirectory(to, from);
    throw error;
  }
}

function readJournal(root) {
  const plans = new Map(), done = new Set(), switched = [];
  let text = "";
  try { text = fs.readFileSync(path.join(backupRoot(root), JOURNAL), "utf8"); } catch (error) { if (error.code !== "ENOENT") throw error; }
  for (const line of text.split("\n")) {
    if (!line) continue;
    let entry;
    // The last line of an interrupted run can be cut short. Its package was not touched yet.
    try { entry = JSON.parse(line); } catch { continue; }
    if (entry.plan) plans.set(entry.id, entry.plan);
    if (entry.done) for (const id of entry.done) done.add(id);
    if (entry.switched) switched.push(entry.switched);
  }
  return { plans, done, switched };
}

// `context` are the names (names.cjs). `progress(done, total)` is called as packages are filed.
// Returns how the older packages map onto versions, for presets and other lists kept by name.
function migrate({ library, root, destination, context, progress = () => {} }) {
  files.assertNoLinks(library);
  const backup = backupRoot(root);
  if (!layout.state(library)?.state) {
    const old = folders(library).filter(entry => !entry.name.startsWith("."));
    if (!old.length && !fs.existsSync(path.join(library, PENDING))) {
      layout.mark(library);
      return { packages: [], failed: [], versions: 0 };
    }
    setAside(library);
    fs.mkdirSync(backup, { recursive: true });
    layout.mark(library, "filing");
  }
  const pending = path.join(library, PENDING);
  const journal = readJournal(root);
  const compare = new Intl.Collator("zh-CN").compare;
  const queue = [];
  for (const [id, plan] of journal.plans) if (!journal.done.has(id)) queue.push({ id, plan });
  const known = new Set(journal.plans.keys());
  const waiting = [];
  for (const character of folders(pending)) for (const mod of folders(path.join(pending, character.name))) {
    const id = character.name + "/" + mod.name;
    // Hidden folders are leftovers of an import, not packages.
    if (!known.has(id) && !mod.name.startsWith(".")) waiting.push({ id, character: character.name, folder: mod.name, name: character.name + "/" + mod.name.replace(DISABLED, "") });
  }
  // Of several packages on one part the last by name was the one the game showed. It stays on.
  waiting.sort((a, b) => compare(a.name, b.name));
  queue.push(...waiting);
  const index = new filing.Folders(library);
  const active = new Map();
  for (const character of layout.characterFolders(library)) for (const version of layout.versions(character.root))
    if (version.enabled) active.set(lower(layout.partFolder(version.path)), version.path);
  const log = fs.openSync(path.join(backup, JOURNAL), "a");
  const write = value => fs.writeSync(log, JSON.stringify(value) + "\n");
  const failed = [];
  const total = journal.done.size + queue.length;
  let count = journal.done.size, batch = [];
  const commit = () => {
    if (!batch.length) return;
    store.transaction(() => {
      for (const { id, plan } of batch) {
        const saved = filing.record(plan, SAVED + id);
        // A picture drawn for the whole package would only take up space in the backup. It can be drawn again.
        if (saved && store.get(saved, "selection") === ":custom" && !store.get(saved, "previewPicked"))
          for (const field of ["image", "mime", "selection", "arknightsPreview"]) store.set(saved, field, null);
      }
    });
    write({ done: batch.map(item => item.id) });
    for (const { plan } of batch) filing.discard(plan);
    batch = [];
  };
  try {
    for (const item of queue) {
      let { id, plan } = item;
      try {
        if (!plan) {
          const source = path.join(pending, item.character, item.folder);
          const options = { folders: index, context, hint: item.character, enabled: !DISABLED.test(item.folder), name: item.folder.replace(DISABLED, ""),
            owner: store.owner(path.join(library, item.character, item.folder)) };
          plan = filing.plan(source, options);
          const before = store.get(plan.owner, filing.SELECTION), origin = store.get(plan.owner, filing.ORIGIN);
          plan.before = { ...(before ? { selection: before } : {}), ...(origin ? { origin } : {}) };
          plan.former = path.join(library, item.character, item.folder);
          write({ id, plan });
        }
        filing.perform(plan);
        for (const version of plan.versions) {
          index.learn(version.target, version.key, version.itemId);
          // One that an interrupted run had already switched off for a later version stays off.
          if (!version.enabled || !fs.existsSync(version.target)) continue;
          const part = lower(layout.partFolder(version.target)), previous = active.get(part);
          if (previous && lower(previous) !== lower(version.target) && fs.existsSync(previous)) {
            const target = filing.rename(previous, false);
            write({ switched: [previous, target] });
          }
          active.set(part, version.target);
        }
        batch.push({ id, plan });
      } catch (error) {
        // One unreadable package must not hold up the others. It stays where it was set aside.
        failed.push({ name: id, error: error.message });
      }
      if (batch.length >= BATCH) commit();
      progress(++count, total);
    }
    commit();
  } finally { fs.closeSync(log); }
  // What lay beside the packages, such as an operator's own cover, goes with the operator.
  for (const character of folders(pending)) {
    const from = path.join(pending, character.name);
    const place = [layout.operatorBase(library), character.name];
    for (const entry of fs.readdirSync(from, { withFileTypes: true })) if (entry.isFile()) {
      const to = path.join(...place, entry.name);
      if (fs.existsSync(to)) continue;
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.renameSync(path.join(from, entry.name), to);
    }
    try { fs.rmdirSync(from); } catch { /* A package that could not be filed is still in it. */ }
  }
  try { fs.rmdirSync(pending); } catch { /* As above. */ }
  const finished = readJournal(root);
  if (destination) redeploy(destination, finished);
  const packages = mapping(library, finished);
  fs.writeFileSync(path.join(backup, SUMMARY), JSON.stringify({ finishedAt: new Date().toISOString(), packages: packages.length, failed }));
  // The lists kept by name still have the older names. Whoever converts them marks the library as done.
  layout.mark(library, "settings");
  return { packages, failed, versions: packages.reduce((sum, item) => sum + item.versions.length, 0) };
}

// Older name -> the versions made of it, as the manager addresses both.
function mapping(library, { plans, done }) {
  const packages = [];
  for (const [id, plan] of plans) {
    if (!done.has(id)) continue;
    const [characterName, folder] = [id.slice(0, id.indexOf("/")), id.slice(id.indexOf("/") + 1)];
    packages.push({ characterName, modName: folder.replace(DISABLED, ""), versions: plan.versions.map(version => {
      const { characterName: owner, modName } = layout.identify(library, version.target);
      return { characterName: owner, modName, key: version.key, path: version.target };
    }), ...(plan.before?.selection ? { selection: JSON.parse(plan.before.selection) } : {}) });
  }
  return packages;
}

// The deployed copies of a package that only moved are still right. Their folders take the new
// identity, so that the next launch copies and reads only the packages that were cut.
function redeploy(destination, { plans, done }) {
  const file = path.join(destination, DEPLOYED);
  let marker;
  try { marker = JSON.parse(fs.readFileSync(file, "utf8")); } catch { return; }
  if (!marker?.sources) return;
  const renamed = new Map();
  for (const [id, plan] of plans) {
    if (!done.has(id) || !plan.whole || !plan.versions[0].enabled) continue;
    const [{ target }] = plan.versions;
    if (fs.existsSync(target)) renamed.set(modId(plan.former), { from: plan.former, target, id: modId(target) });
  }
  if (!renamed.size) return;
  const sources = {};
  for (const [relative, signature] of Object.entries(marker.sources)) {
    const [folder, ...rest] = relative.split(path.sep), move = renamed.get(folder);
    if (!move) { sources[relative] = signature; continue; }
    sources[[move.id, ...rest].join(path.sep)] = [move.target + signature[0].slice(move.from.length), ...signature.slice(1)];
  }
  for (const [old, move] of renamed) {
    const from = path.join(destination, old), to = path.join(destination, move.id);
    if (fs.existsSync(from) && !fs.existsSync(to)) files.renameDirectory(from, to);
  }
  fs.writeFileSync(file + ".new", JSON.stringify({ ...marker, sources, modOrder: (marker.modOrder || []).map(id => renamed.get(id)?.id || id) }));
  fs.renameSync(file + ".new", file);
}

function size(directory) {
  let bytes = 0;
  try {
    for (const entry of fs.readdirSync(directory, { recursive: true, withFileTypes: true })) if (entry.isFile()) bytes += fs.statSync(path.join(entry.parentPath, entry.name)).size;
  } catch { /* Nothing is kept. */ }
  return bytes;
}
// What is kept to take the library back, or null.
function backupInfo(root) {
  const directory = backupRoot(root);
  let summary;
  try { summary = JSON.parse(fs.readFileSync(path.join(directory, SUMMARY), "utf8")); } catch { return null; }
  const rows = store.sql("SELECT COALESCE(SUM(LENGTH(value)),0) AS bytes FROM preferences WHERE owner >= ? AND owner < ?").get(SAVED, SAVED + "\uffff").bytes;
  return { ...summary, bytes: size(directory) + rows };
}
function removeBackup(root) {
  store.transaction(() => {
    for (const table of ["preferences", "archive"]) store.sql("DELETE FROM " + table + " WHERE owner >= ? AND owner < ?").run(SAVED, SAVED + "\uffff");
  });
  fs.rmSync(backupRoot(root), { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
}
// The presets and lists as they were, for restore. Written once, before they are converted.
function keepSettings(root, value) {
  const file = path.join(backupRoot(root), SETTINGS);
  if (!fs.existsSync(backupRoot(root)) || fs.existsSync(file)) return;
  fs.writeFileSync(file + ".new", JSON.stringify(value));
  fs.renameSync(file + ".new", file);
}
function savedSettings(root) {
  try { return JSON.parse(fs.readFileSync(path.join(backupRoot(root), SETTINGS), "utf8")); } catch { return null; }
}

// Puts every package back where the journal took it from, for an older manager. Versions that
// came after, and versions that were deleted since, are left as they are.
function restore({ library, root, progress = () => {} }) {
  const journal = readJournal(root);
  const live = directory => { const at = filing.live(directory); return fs.existsSync(at) ? at : null; };
  const missing = [];
  let count = 0;
  for (const [id, plan] of [...journal.plans].reverse()) {
    if (!journal.done.has(id)) continue;
    const owner = plan.owner;
    if (plan.whole) {
      const [version] = plan.versions, at = live(version.target);
      if (!at) missing.push(id);
      else {
        fs.mkdirSync(path.dirname(plan.former), { recursive: true });
        files.renameDirectory(at, plan.former);
        store.transaction(() => {
          filing.moveRows(store.owner(version.target), owner);
          for (const field of [filing.PART, filing.ITEM, filing.FOLDER]) store.set(owner, field, null);
          store.set(owner, filing.SELECTION, plan.before?.selection || null);
          store.set(owner, filing.ORIGIN, plan.before?.origin || null);
        });
        layout.prune(library, path.dirname(at));
      }
    } else {
      plan.versions.forEach((version, i) => {
        const at = live(version.target);
        if (!at) { missing.push(id + " · " + version.key); return; }
        for (const relative of [...version.files, ...(i ? [] : plan.attachments)]) {
          const from = path.join(at, ...relative.split("/")), to = path.join(plan.former, ...relative.split("/"));
          if (!fs.existsSync(from) || fs.existsSync(to)) continue;
          fs.mkdirSync(path.dirname(to), { recursive: true });
          fs.renameSync(from, to);
        }
        if (i) for (const relative of plan.shared) fs.rmSync(path.join(at, ...relative.split("/")), { force: true });
        (function empty(directory) {
          for (const entry of folders(directory)) empty(path.join(directory, entry.name));
          try { fs.rmdirSync(directory); } catch { /* Something was added to it. */ }
        })(at);
        if (!fs.existsSync(at)) store.transaction(() => {
          for (const table of ["preferences", "archive"]) store.sql("DELETE FROM " + table + " WHERE owner=?").run(store.owner(version.target));
        });
        layout.prune(library, path.dirname(at));
      });
      store.transaction(() => filing.moveRows(SAVED + id, owner));
    }
    progress(++count, journal.done.size);
  }
  fs.rmSync(path.join(library, layout.MARKER), { force: true });
  return { restored: count, missing };
}

module.exports = { needed, migrate, restore, backupInfo, removeBackup, keepSettings, savedSettings, BACKUP };
