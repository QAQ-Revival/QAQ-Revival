"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const files = require("./files.cjs");
const i18n = require("../../../shared/i18n/core.cjs");
const MARKER = ".qaqr-m4a.json";
const OWNER = "qaqr-arknights-v1";
const { modId } = require("./reload.cjs");

const digestCache = new Map();
function digest(file) {
  const stat = fs.statSync(file), signature = `${stat.size}:${stat.mtimeMs}:${stat.ctimeMs}`;
  const cached = digestCache.get(file);
  if (cached?.signature === signature) return cached.hash;
  const hash = crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
  if (digestCache.size > 10000) digestCache.clear();
  digestCache.set(file, { signature, hash });
  return hash;
}
function inspectEntries(entries) {
  const keys = new Map();
  const conflicts = [];
  const planned = entries.map(entry => {
    const report = files.assertLoadable(entry.path);
    for (const identity of report.identities) {
      const previous = keys.get(identity.key) || [];
      for (const other of previous) {
        if (identity.bundle && other.bundle && identity.bundle !== other.bundle) continue;
        if (other.name !== entry.name && digest(identity.path) !== digest(other.path)) {
          const sources = [[other.name, other.bundle || "", digest(other.path)], [entry.name, identity.bundle || "", digest(identity.path)]].sort((a, b) => a[0].localeCompare(b[0]));
          const id = crypto.createHash("sha256").update(JSON.stringify([identity.key, sources])).digest("hex");
          conflicts.push({ id, hash: identity.key, mods: [other.name, entry.name], files: [{ path: other.path, modPath: other.modPath, sha256: digest(other.path) }, { path: identity.path, modPath: entry.path, sha256: digest(identity.path) }] });
        }
      }
      previous.push({ ...identity, name: entry.name, modPath: entry.path });
      keys.set(identity.key, previous);
    }
    return { ...entry, resources: report.resources, manifests: report.manifests };
  });
  return { planned, conflicts };
}
function findConflicts(entries) { return inspectEntries(entries).conflicts; }
function validatePlan({ planned, conflicts }, approvedConflictIds) {
  const approved = new Set(approvedConflictIds);
  const blocked = conflicts.find(conflict => !approved.has(conflict.id));
  if (blocked) throw Error(i18n.t("arknights.errors.conflict", { name: blocked.hash, mods: blocked.mods.join(" / ") }));
  return planned;
}
function planDeployment(entries, { approvedConflictIds = [] } = {}) {
  return prepareDeployment(entries, { approvedConflictIds }).planned;
}
function prepareDeployment(entries, { approvedConflictIds = [] } = {}) {
  const inspected = inspectEntries(entries);
  validatePlan(inspected, approvedConflictIds);
  return inspected;
}
function deploy({ entries, library, destination, gamePath, changedModPath = "", force = false, approvedConflictIds = [], plan, copy = fs.copyFileSync, rename = fs.renameSync }) {
  files.assertOutsideGame(destination, gamePath);
  files.assertOutsideGame(library, gamePath);
  if (files.inside(destination, library) || files.inside(library, destination)) throw Error(i18n.t("arknights.errors.overlap"));
  const inspected = plan || prepareDeployment(entries, { approvedConflictIds });
  const { planned } = inspected;
  const approvedResourcePairs = inspected.conflicts.map(conflict => conflict.files.map(file => ({ file: path.join(modId(file.modPath), path.relative(file.modPath, file.path)).split(path.sep).join("/"), sha256: file.sha256 })));
  const parent = path.dirname(destination);
  const remove = dir => fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  function owned(dir) {
    files.assertNoLinks(dir);
    try { return JSON.parse(fs.readFileSync(path.join(dir, MARKER), "utf8")).owner === OWNER; } catch { return false; }
  }
  // Earlier versions replaced the whole deployment and kept the one before it.
  const previous = path.join(parent, "DISABLE_QAQR_previous");
  if (!fs.existsSync(destination) && fs.existsSync(previous) && owned(previous)) files.renameDirectory(previous, destination);
  if (fs.existsSync(destination) && !owned(destination)) throw Error(i18n.t("arknights.errors.unowned"));
  if (fs.existsSync(previous)) {
    if (!owned(previous)) throw Error(i18n.t("arknights.errors.unowned"));
    remove(previous);
  }
  const old = fs.existsSync(destination) ? JSON.parse(fs.readFileSync(path.join(destination, MARKER), "utf8")) : {};
  const oldSources = old.sources || {};
  const sources = {};
  const mods = new Map();
  let count = 0;
  for (const entry of planned) {
    const own = {};
    for (const file of [...entry.resources, ...entry.manifests]) own[path.join(modId(entry.path), file.relative)] = [file.path, file.size, file.mtimeMs, file.ctimeMs];
    Object.assign(sources, own);
    mods.set(modId(entry.path), { entry, own });
    count += entry.resources.length;
  }
  const modOrder = [...mods.keys()];
  const present = own => Object.keys(own).every(relative => fs.existsSync(path.join(destination, relative)));
  if (!force && !changedModPath && JSON.stringify([sources, modOrder, approvedResourcePairs]) === JSON.stringify([oldSources, old.modOrder, old.approvedResourcePairs]) && present(sources)) return old;
  // Each Mod has a folder of its own, and only the folders of Mods that changed are replaced.
  // What stays is not touched at all, not even linked: the tools know a file's content by what
  // the file system records about it, and would read every file of the library again.
  const folder = relative => relative.split(path.sep)[0];
  const oldMods = new Map();
  for (const [relative, signature] of Object.entries(oldSources)) {
    if (!oldMods.has(folder(relative))) oldMods.set(folder(relative), {});
    oldMods.get(folder(relative))[relative] = signature;
  }
  const replaced = [...mods].filter(([id, { entry, own }]) => force || entry.path === changedModPath || JSON.stringify(own) !== JSON.stringify(oldMods.get(id)) || !present(own));
  const write = (directory, data) => {
    fs.writeFileSync(path.join(directory, MARKER + ".new"), JSON.stringify(data));
    fs.renameSync(path.join(directory, MARKER + ".new"), path.join(directory, MARKER));
  };
  const stage = path.join(parent, `DISABLE_QAQR_stage_${crypto.randomUUID()}`);
  try {
    for (const [id, { entry }] of replaced) for (const file of [...entry.resources, ...entry.manifests]) {
      const target = path.join(stage, id, file.relative);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      copy(file.path, target);
    }
    if (!fs.existsSync(destination)) {
      // A deployment is ours by its marker, so it appears with one.
      const first = path.join(parent, `DISABLE_QAQR_stage_${crypto.randomUUID()}`);
      fs.mkdirSync(first, { recursive: true });
      write(first, { owner: OWNER, sources: {} });
      files.renameDirectory(first, destination);
    }
    const changed = new Set(replaced.map(([id]) => id));
    const leaving = new Set(fs.readdirSync(destination, { withFileTypes: true }).filter(item => item.isDirectory() && (!mods.has(item.name) || changed.has(item.name))).map(item => item.name));
    // Until the new marker is written, the old one lists only the Mods left as they were, so a
    // deployment that stops halfway brings the others in again.
    if (leaving.size) write(destination, { ...old, owner: OWNER, sources: Object.fromEntries(Object.entries(oldSources).filter(([relative]) => !leaving.has(folder(relative)))) });
    for (const name of leaving) remove(path.join(destination, name));
    for (const [id] of replaced) files.renameDirectory(path.join(stage, id), path.join(destination, id), rename);
    const summary = { owner: OWNER, modCount: planned.length, fileCount: count, updatedAt: new Date().toISOString(), sources, approvedResourcePairs, modOrder };
    write(destination, summary);
    return summary;
  } finally {
    if (fs.existsSync(stage)) remove(stage);
  }
}

// A deployment holds what its marker lists: every file with the size and times its source had,
// the order of the Mods and the approved overlaps. Builds are told apart by that, which is read
// from one file; looking at every deployed file took seconds on each launch.
function fingerprint(destination) {
  let marker = {};
  try { marker = JSON.parse(fs.readFileSync(path.join(destination, MARKER), "utf8")); } catch { /* Nothing is deployed. */ }
  return crypto.createHash("sha256").update(JSON.stringify([marker.sources, marker.modOrder, marker.approvedResourcePairs])).digest("hex");
}

module.exports = { planDeployment, prepareDeployment, findConflicts, deploy, fingerprint, MARKER };
