"use strict";

// What can be cleared from the disk, grouped by what it was for. Each finder returns only entries that are
// downloaded or generated again on demand and that nothing refers to now; anything it cannot account for it
// leaves alone. Mod folders, settings, the database, save states (each loader's qaqm\cache among them) and the
// component in use are never looked at.
const fs = require("node:fs");
const path = require("node:path");

const COMMIT = /^[a-f0-9]{40}$/;
const VERSION = /^\d+(?:[.-][0-9A-Za-z]+)*$/;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const key = file => path.resolve(file).toLowerCase();
function entries(dir) {
  try { return fs.readdirSync(dir, { withFileTypes: true }); } catch { return []; }
}
function stat(file) {
  try { return fs.lstatSync(file); } catch { return null; }
}
// Links are never followed or removed: what they point at may be anything.
function sizeOf(target) {
  const info = stat(target);
  if (!info || info.isSymbolicLink()) return 0;
  if (!info.isDirectory()) return info.size;
  let total = 0;
  for (const entry of entries(target)) if (!entry.isSymbolicLink()) total += sizeOf(path.join(target, entry.name));
  return total;
}
const item = file => ({ path: file, size: sizeOf(file) });
// Written before this manager started: no task of this run can still be using it.
function fromEarlierRun(info, startedAt) {
  return Math.max(info.birthtimeMs || 0, info.mtimeMs || 0) < startedAt;
}

// The download folder holds three kinds of download. A direct download is `<16 hex>-<name>` at the top, kept to
// resume or retry; MEGA downloads are MEGA/<task>, browser downloads sites/<task>. Whatever a saved download task
// still names stays, and so does a direct download touched during this run (its task lives only in the window).
// Anything not named like a download is someone else's file in a folder the user chose.
function downloadCacheItems({ dir, referenced = [], startedAt }) {
  if (!dir) return [];
  const kept = referenced.filter(Boolean).map(key);
  const inUse = file => {
    const own = key(file);
    return kept.some(other => other === own || other.startsWith(own + path.sep));
  };
  const found = [];
  for (const entry of entries(dir)) {
    const file = path.join(dir, entry.name);
    if (entry.isFile() && /^[0-9a-f]{16}-/.test(entry.name)) {
      const info = stat(file);
      if (info && fromEarlierRun(info, startedAt) && !inUse(file)) found.push(item(file));
    } else if (entry.isDirectory() && ["mega", "sites"].includes(entry.name.toLowerCase())) {
      for (const task of entries(file)) {
        const folder = path.join(file, task.name);
        if (task.isDirectory() && UUID.test(task.name) && !inUse(folder)) found.push(item(folder));
      }
    }
  }
  return found;
}

// Leftovers of imports and installs that stopped before cleaning up after themselves. Extraction folders are
// `.qaqm-*` under each temporary extraction root; the rest sit in the system temporary folder.
const SYSTEM_TEMP = /^qaqm-(?:xor-\d+\.zip|fixer-install-|nte-pak-detect-|nte-dx12-|managed-update-)/i;
function tempItems({ extractRoots = [], systemTemp = "", startedAt }) {
  const found = [], seen = new Set();
  const consider = (file, entry) => {
    const info = stat(file);
    if (!info || entry.isSymbolicLink() || seen.has(key(file)) || !fromEarlierRun(info, startedAt)) return;
    seen.add(key(file));
    found.push(item(file));
  };
  for (const root of extractRoots) for (const entry of entries(root)) if (entry.isDirectory() && /^\.qaqm-/i.test(entry.name)) consider(path.join(root, entry.name), entry);
  if (systemTemp) for (const entry of entries(systemTemp)) if (SYSTEM_TEMP.test(entry.name)) consider(path.join(systemTemp, entry.name), entry);
  return found;
}

// data/Components/<package>/<source commit>: only the package in use is read. `active` maps each package the
// manager knows to the commit it reads, null when the bundled copy wins; a package it could not settle is left
// out of `active`'s keys and of the result. A folder of a package the manager no longer knows is read by nothing.
// `stores` are folders in there with a keeper of their own, such as the official packages the importers are installed
// from, also without a network.
function componentStoreItems({ root, known = [], active = {}, stores = [] }) {
  const found = [];
  for (const entry of entries(root)) {
    if (!entry.isDirectory() || stores.includes(entry.name)) continue;
    const folder = path.join(root, entry.name);
    if (!known.includes(entry.name)) {
      found.push(item(folder));
      continue;
    }
    if (!Object.hasOwn(active, entry.name)) continue;
    for (const child of entries(folder)) {
      if (!child.isDirectory()) continue;
      if ((COMMIT.test(child.name) && child.name !== active[entry.name]) || child.name.startsWith(".incoming-")) found.push(item(path.join(folder, child.name)));
    }
  }
  return found;
}

// A version store keeps <version>/ beside versions.json. Only the selected version and the one an update is
// ready to install are read; a record that cannot be read keeps everything.
function readVersions(dir) {
  try {
    return JSON.parse(fs.readFileSync(path.join(dir, "versions.json"), "utf8"));
  } catch (error) {
    return error.code === "ENOENT" ? {} : null;
  }
}
function versionStoreItems({ dir, pinned }) {
  const record = readVersions(dir);
  if (!record) return [];
  const keep = new Set([record.selected?.version || pinned, record.available?.version].filter(Boolean));
  return entries(dir).filter(entry => entry.isDirectory() && VERSION.test(entry.name) && !keep.has(entry.name)).map(entry => item(path.join(dir, entry.name)));
}
// Wuthering Waves DX12 keeps each download as a file and checks it in verify/<kind>/<version>.
function wuwaPackageItems({ dir, defaults = {} }) {
  const record = readVersions(dir);
  if (!record) return [];
  const keepFiles = new Set(), keepVersions = {};
  for (const kind of Object.keys(defaults)) {
    keepVersions[kind] = new Set();
    for (const info of [record.selected?.[kind] || defaults[kind], record.available?.[kind]]) {
      if (!info) continue;
      if (info.file) keepFiles.add(String(info.file).toLowerCase());
      if (info.version) keepVersions[kind].add(info.version);
    }
  }
  const found = entries(dir)
    .filter(entry => entry.isFile() && /^(?:wwmi-dx12-.+\.zip|ReShade_Setup_.+_Addon\.exe)$/i.test(entry.name) && !keepFiles.has(entry.name.toLowerCase()))
    .map(entry => item(path.join(dir, entry.name)));
  for (const kind of Object.keys(defaults)) {
    const folder = path.join(dir, "verify", kind);
    for (const entry of entries(folder)) if (entry.isDirectory() && !keepVersions[kind].has(entry.name)) found.push(item(path.join(folder, entry.name)));
  }
  return found;
}

// Character art downloaded by address; a missing file is fetched again the next time it is shown.
function coverItems({ dir, startedAt }) {
  return entries(dir).filter(entry => {
    if (!entry.isFile()) return false;
    if (entry.name.endsWith(".img")) return true;
    const info = entry.name.endsWith(".tmp") && stat(path.join(dir, entry.name));
    return !!info && fromEarlierRun(info, startedAt);
  }).map(entry => item(path.join(dir, entry.name)));
}

const total = items => items.reduce((sum, entry) => sum + entry.size, 0);
// Removes what a finder returned. One that fails (held open, already gone) is counted and the rest go on.
function removeItems(items) {
  let freed = 0, failed = 0;
  for (const entry of items) {
    const info = stat(entry.path);
    if (!info) continue;
    if (info.isSymbolicLink()) { failed++; continue; }
    try {
      fs.rmSync(entry.path, { recursive: true, force: true, maxRetries: 2 });
      freed += entry.size;
    } catch {
      failed++;
    }
  }
  return { freed, failed };
}

module.exports = { downloadCacheItems, tempItems, componentStoreItems, versionStoreItems, wuwaPackageItems, coverItems, removeItems, total, sizeOf };
