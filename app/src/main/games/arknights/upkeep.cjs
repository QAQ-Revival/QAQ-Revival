"use strict";

// The library can be tidied in Explorer: folders renamed, moved, copied, added and deleted. This
// brings the manager's knowledge back in line. A folder it knows is recognised by its identity on
// the volume, so a new name loses nothing. Compatible versions can share a folder.
const fs = require("node:fs");
const path = require("node:path");
const files = require("./files.cjs");
const layout = require("./layout.cjs");
const filing = require("./filing.cjs");
const { bundleOf } = require("./resource-groups.cjs");
const { available } = require("./bundle-selection.cjs");
const { targetsOverlap } = require("../../../shared/arknights-library.mjs");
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

const partOf = version => store.get(store.owner(version.path), filing.PART) || "?" + lower(layout.partFolder(version.path));

// Inspect only potential rivals. The cache lasts for this decision, so a manual
// edit or a change to the bindings is seen on the next check.
function conflictCheck() {
  const seen = new Map();
  function targets(directory) {
    if (!seen.has(directory)) {
      const { loose, bundles } = available(directory);
      seen.set(directory, loose || !bundles.length ? null : bundles);
    }
    return seen.get(directory);
  }
  return (a, b) => {
    const shared = lower(layout.partFolder(a.path)) === lower(layout.partFolder(b.path));
    if (!shared && a.key !== b.key && (!bundleOf(a.key) || bundleOf(a.key) !== bundleOf(b.key))) return false;
    if (!shared && a.key !== b.key && a.key !== bundleOf(a.key) && b.key !== bundleOf(b.key)) return false;
    const left = targets(a.path), right = targets(b.path);
    if (!left || !right) return true;
    return left.some(x => right.some(y => x.bundle === y.bundle && targetsOverlap(x.targets, y.targets)));
  };
}

// Plan first. The confirmation must describe the final set, including competing
// versions in a batch, without first switching any folder or touching the game.
function activationPlan(library, directories) {
  const conflicts = conflictCheck();
  const groups = new Map(), use = [], release = [], skipped = [];
  for (const directory of new Set(directories)) {
    const item = lower(path.relative(library, directory).split(path.sep).slice(0, 2).join("/"));
    if (!groups.has(item)) groups.set(item, []);
    groups.get(item).push({ path: directory, key: partOf({ path: directory }) });
  }
  for (const candidates of groups.values()) {
    const kept = [];
    for (const row of candidates.reverse()) {
      if (kept.some(other => conflicts(row, other))) skipped.push(row.path);
      else kept.push(row);
    }
    use.push(...kept.reverse().map(row => row.path));
    const chosen = new Set(kept.map(row => lower(row.path)));
    for (const row of layout.itemVersions(library, kept[0].path)) {
      if (!row.enabled || chosen.has(lower(row.path))) continue;
      const version = { path: row.path, key: partOf(row) };
      if (kept.some(other => conflicts(version, other))) release.push(row.path);
    }
  }
  return { use, release, skipped };
}
function rivals(library, directory) {
  return activationPlan(library, [directory]).release;
}
// Repair externally introduced conflicts only. Disjoint edits survive restarts.
function exclusive(versions, dry = false, switched) {
  const conflicts = conflictCheck();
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
      if (kept.some(other => conflicts(other, version))) {
        if (dry) return 1;
        const target = filing.rename(version.path, false);
        switched?.(version.path, target);
        count++;
      }
      else kept.push(version);
    }
  }
  return count;
}

module.exports = { upkeep, exclusive, rivals, partOf, activationPlan };
