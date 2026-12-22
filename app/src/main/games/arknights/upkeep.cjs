"use strict";

// The library can be tidied in Explorer: folders renamed, moved, copied, added and deleted. This
// brings the manager's knowledge back in line. A folder it knows is recognised by its identity on
// the volume, so a new name loses nothing; a package put anywhere in the library is filed; and of
// each part one version stays in use. With nothing changed it costs one listing and one query.
const fs = require("node:fs");
const path = require("node:path");
const files = require("./files.cjs");
const layout = require("./layout.cjs");
const filing = require("./filing.cjs");
const { bundleOf } = require("./resource-groups.cjs");
const store = require("../../mods/store.cjs");

const { DISABLED } = layout;
const lower = value => value.toLowerCase();
const list = directory => {
  try { return fs.readdirSync(directory, { withFileTypes: true }); } catch { return []; }
};
const shown = entry => entry.isDirectory() && !entry.name.startsWith(".");
const RESOURCE = /\.(?:png|skel|atlas|ab|bundle|unity3d)$/i;

// A folder that holds a package itself, not further levels of the library.
function isPackage(directory) {
  return list(directory).some(entry => entry.isFile() ? RESOURCE.test(entry.name) && !files.ignored(entry.name) :
    entry.isDirectory() && (/^resources$/i.test(entry.name) || list(path.join(directory, entry.name)).some(child => child.isFile() && /\.(?:ab|bundle|unity3d)$/i.test(child.name))));
}

// Packages outside the places versions are kept in, each with the folder it was found under.
function strays(library, inventory) {
  const found = [];
  for (const entry of list(library)) {
    if (!entry.isDirectory()) continue;
    const top = path.join(library, entry.name);
    const incoming = entry.name === layout.INCOMING;
    if (!incoming && (entry.name.startsWith(".") || entry.name === layout.operators || layout.isCategory(entry.name))) continue;
    // A folder of the older layout, or a package dropped at the top.
    const groups = incoming ? list(top).filter(entry => entry.isDirectory()).map(group => path.join(top, group.name)) : [top];
    for (const group of groups) {
      if (!incoming && isPackage(group)) { found.push({ directory: group, hint: "" }); continue; }
      for (const child of list(group)) if (shown(child) && isPackage(path.join(group, child.name))) found.push({ directory: path.join(group, child.name), hint: path.basename(group) });
    }
  }
  // Below a category, but not as deep as a version: its resources lie among the folders of the next level.
  for (const { directory, name, level, children } of inventory.containers) {
    if (!level && path.dirname(directory) === library) continue;
    if (children.some(entry => entry.isFile() ? RESOURCE.test(entry.name) && !files.ignored(entry.name) : /^resources$/i.test(entry.name)))
      found.push({ directory, hint: level && !layout.isCategory(name) ? name : "" });
  }
  return found;
}

// Folders without anything the game could load, by the time they were last changed. They are not
// looked into again until something is put into them.
const idle = new Map();
const changedAt = directory => { try { return fs.statSync(directory).mtimeMs; } catch { return 0; } };

// The names a version was addressed by, from its key in the database, which has no capitals.
function formerly(library, owner) {
  const base = store.owner(path.join(library, "-")).slice(0, -1);
  if (!owner.startsWith(base)) return null;
  const [top, ...rest] = owner.slice(base.length).split("/");
  const category = [layout.operators, ...list(library).map(entry => entry.name)].find(name => lower(name) === top);
  return category ? layout.identify(library, path.join(library, category, ...rest)) : null;
}

// `inventory` is a fresh layout.inventory(). Returns what changed, or null. With `dry` nothing is
// written and the answer only says whether there is something to do.
function upkeep(library, { inventory, context, dry = false }) {
  const listed = [...inventory.listings.values()].flat().filter(entry => entry.isDirectory());
  const owners = new Map(store.sql("SELECT owner,value FROM preferences WHERE field=?").all(filing.FOLDER).map(row => [row.owner, row.value]));
  const unknown = listed.filter(version => !owners.has(store.owner(version.path)) && !(idle.has(version.path) && idle.get(version.path) === changedAt(version.path)));
  const outside = strays(library, inventory);
  const prefixed = inventory.containers.filter(item => item.level && DISABLED.test(path.basename(item.directory)));
  if (dry) return !!(unknown.length || outside.length || prefixed.length || exclusive(listed, true));
  const result = { recognised: 0, filed: 0, switchedOff: 0, moved: [], failed: [] };

  // Only a version carries the prefix. On a folder above it, it says that everything below is off.
  for (const { directory } of prefixed.reverse()) {
    const plain = path.join(path.dirname(directory), filing.clean(path.basename(directory)));
    if (fs.existsSync(plain)) continue;
    for (const version of listed) if (version.enabled && files.inside(version.path, directory)) filing.rename(version.path, false);
    files.renameDirectory(directory, plain);
    result.renamed = true;
  }
  // The names below changed with it. The next pass goes on from a fresh listing.
  if (result.renamed) return result;

  // A renamed or moved folder is still the same folder.
  const byIdentity = new Map();
  const gone = owner => !listed.some(version => store.owner(version.path) === owner);
  if (unknown.length) for (const [owner, identity] of owners) if (!byIdentity.has(identity)) byIdentity.set(identity, owner);
  const fresh = [];
  if (unknown.length) store.transaction(() => {
    for (const version of unknown) {
      const identity = filing.identity(version.path), known = byIdentity.get(identity), owner = store.owner(version.path);
      if (known && gone(known)) {
        filing.moveRows(known, owner);
        result.recognised++;
        const from = formerly(library, known), to = layout.identify(library, version.path);
        if (from && to) result.moved.push({ from, to });
      }
      else if (adoptCopy(version.path, owner, identity)) result.recognised++;
      else fresh.push(version);
    }
  });

  const folders = () => folders.value ||= new filing.Folders(library);
  function put(directory, hint) {
    try {
      filing.file(directory, { folders: folders(), context, hint });
      result.filed++;
    } catch (error) { result.failed.push({ name: path.relative(library, directory), error: error.message }); }
  }
  for (const version of fresh) settle(version);
  for (const { directory, hint } of outside) if (fs.existsSync(directory)) put(directory, hint);

  // A new folder at the right level stays where it was put, whatever its part and item are called
  // there: if it holds one part, that part and item have no other folder, and it lies with what it is of.
  function settle(version) {
    const hint = path.relative(library, version.path).split(path.sep)[0] === layout.operators ? path.relative(library, version.path).split(path.sep)[1] : "";
    // Nothing the game could load: it is left as it is.
    if (!files.walk(version.path, { includeStats: false }).some(file => RESOURCE.test(file.name))) { idle.set(version.path, changedAt(version.path)); return; }
    let plan;
    try { plan = filing.plan(version.path, { folders: folders(), context, hint, enabled: version.enabled }); }
    catch (error) { result.failed.push({ name: path.relative(library, version.path), error: error.message }); return; }
    const [only] = plan.versions;
    const { settled, taken } = folders(), at = directory => path.relative(library, folders().itemOf(directory)).split(path.sep);
    const holds = taken.get(lower(layout.partFolder(version.path)));
    const [category, item] = at(version.path), [rightCategory, rightItem] = at(only.target);
    const belongs = category === rightCategory && (item === rightItem || (category !== layout.operators && !settled.has(only.itemId)));
    if (plan.whole && belongs && (holds === only.key || (!settled.has(only.key) && (!holds || !settled.has(holds))))) {
      files.storeBindings(version.path);
      store.transaction(() => {
        const owner = store.owner(version.path);
        store.set(owner, filing.PART, only.key);
        store.set(owner, filing.ITEM, only.itemId);
        store.set(owner, filing.FOLDER, filing.identity(version.path));
      });
      folders().learn(version.path, only.key, only.itemId);
      result.recognised++;
      return;
    }
    put(version.path, hint);
  }
  result.switchedOff = exclusive(result.filed || result.recognised ? layout.allVersions(library) : listed);
  return result.recognised || result.filed || result.switchedOff || result.failed.length ? result : null;
}

// A copied folder has no identity of its own yet. Its resources lie in a folder named when the
// original was made, which finds the bindings they need.
function adoptCopy(directory, owner, identity) {
  const resources = path.join(directory, "resources");
  const marks = list(resources).filter(entry => entry.isDirectory() && /^[0-9a-f]{16}$/.test(entry.name)).map(entry => entry.name);
  if (!marks.length) return false;
  for (const mark of marks) {
    const source = store.sql("SELECT owner FROM preferences WHERE field=? AND INSTR(value, ?) > 0 LIMIT 1").get(files.BINDING_FIELD, "resources/" + mark + "/")?.owner;
    if (!source || source === owner) continue;
    try { files.readBindings(directory, { managed: store.get(source, files.BINDING_FIELD) }); } catch { continue; }
    for (const { field, value } of store.sql("SELECT field,value FROM preferences WHERE owner=?").all(source)) store.set(owner, field, value);
    store.sql("INSERT OR IGNORE INTO archive SELECT ?,name,hash,created FROM archive WHERE owner=?").run(owner, source);
    store.set(owner, filing.FOLDER, identity);
    return true;
  }
  return false;
}

// Two versions answer for the same resources when they are of one part, or when one holds the
// whole bundle the other's part is cut from.
function overlaps(a, b) {
  return a === b || (!a.startsWith("?") && bundleOf(a) === bundleOf(b) && (a === bundleOf(a) || b === bundleOf(b)));
}
const partOf = version => store.get(store.owner(version.path), filing.PART) || "?" + lower(layout.partFolder(version.path));
// The enabled versions that give way when `directory` is switched on: the other version of its
// part, and one that holds the part's whole bundle, or that this one holds the bundle of.
function rivals(library, directory) {
  const own = lower(directory), key = partOf({ path: directory }), folder = lower(layout.partFolder(directory));
  return layout.itemVersions(library, directory).filter(version => version.enabled && lower(version.path) !== own &&
    (lower(layout.partFolder(version.path)) === folder || overlaps(key, partOf(version)))).map(version => version.path);
}
// Of several versions left on for a part, the last by name is what the game showed. The others go off.
function exclusive(versions, dry = false) {
  const compare = new Intl.Collator("zh-CN").compare;
  const byBundle = new Map();
  for (const version of versions) {
    if (!version.enabled) continue;
    const key = partOf(version), bundle = key.startsWith("?") ? key : bundleOf(key);
    if (!byBundle.has(bundle)) byBundle.set(bundle, []);
    byBundle.get(bundle).push({ path: version.path, modName: version.modName, key });
  }
  let count = 0;
  for (const group of byBundle.values()) {
    if (group.length < 2) continue;
    const kept = [];
    for (const version of group.sort((a, b) => compare(b.modName, a.modName))) {
      if (kept.some(other => overlaps(other.key, version.key))) { if (!dry) filing.rename(version.path, false); count++; }
      else kept.push(version);
    }
  }
  return count;
}

module.exports = { upkeep, exclusive, rivals, partOf };
