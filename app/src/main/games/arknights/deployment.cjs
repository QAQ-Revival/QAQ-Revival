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
function inspectEntries(entries, reuse) {
  const keys = new Map();
  const conflicts = [];
  const checkedRoots = new Set();
  const reports = new Map(), reused = new Set();
  const planned = entries.map(entry => {
    const cached = reuse?.get(entry.path);
    if (cached) reused.add(entry.path);
    const report = cached || files.assertLoadable(entry.path, checkedRoots);
    reports.set(entry.path, { resources: report.resources, manifests: report.manifests, identities: report.identities });
    for (const identity of report.identities) {
      const previous = keys.get(identity.key) || [];
      for (const other of previous) {
        if (identity.bundle && other.bundle && identity.bundle !== other.bundle) continue;
        if (other.name !== entry.name && digest(identity.path) !== digest(other.path)) {
          const sources = [[other.name, other.bundle || "", digest(other.path)], [entry.name, identity.bundle || "", digest(identity.path)]].sort((a, b) => a[0].localeCompare(b[0]));
          const id = crypto.createHash("sha256").update(JSON.stringify([identity.key, sources])).digest("hex");
          conflicts.push({ id, hash: identity.key, bundle: identity.bundle || other.bundle, mods: [other.name, entry.name], files: [{ path: other.path, modPath: other.modPath, sha256: digest(other.path) }, { path: identity.path, modPath: entry.path, sha256: digest(identity.path) }] });
        }
      }
      previous.push({ ...identity, name: entry.name, modPath: entry.path });
      keys.set(identity.key, previous);
    }
    return { ...entry, resources: report.resources, manifests: report.manifests };
  });
  return { planned, conflicts, reports, reused };
}
function findConflicts(entries) { return inspectEntries(entries).conflicts; }
// Parts do not overlap and each has one version in use, so the same resource twice is the
// exception. The later Mod by name is then laid over the earlier, and the builder is told so.
const prepareDeployment = (entries, { reuse } = {}) => inspectEntries(entries, reuse);
// A build needs the deployed copies. Check them by directory, once per listing,
// instead of asking Windows about every file in the deployment separately.
function present(root, entry) {
  const directories = new Map();
  for (const file of [...entry.resources, ...entry.manifests]) {
    const parent = path.dirname(file.relative);
    if (!directories.has(parent)) {
      try {
        const children = fs.readdirSync(path.join(root, parent), { withFileTypes: true });
        directories.set(parent, new Set(children.filter(child => child.isFile()).map(child => child.name)));
      } catch (error) {
        if (error.code === "ENOENT" || error.code === "ENOTDIR") return false;
        throw error;
      }
    }
    if (!directories.get(parent).has(path.basename(file.relative))) return false;
  }
  return true;
}
function deploy({ entries, library, destination, gamePath, changedModPath = "", force = false, plan, canReuseBuild, copy = fs.copyFileSync, rename = fs.renameSync, checkOnly = false }) {
  files.assertOutsideGame(destination, gamePath);
  files.assertOutsideGame(library, gamePath);
  if (files.inside(destination, library) || files.inside(library, destination)) throw Error(i18n.t("arknights.errors.overlap"));
  const inspected = plan || prepareDeployment(entries);
  const { planned } = inspected;
  const approvedResourcePairs = inspected.conflicts.map(conflict => conflict.files.map(file => ({ file: path.join(modId(file.modPath), path.relative(file.modPath, file.path)).split(path.sep).join("/"), sha256: file.sha256 })));
  const parent = path.dirname(destination);
  const remove = dir => fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  function readOwned(dir) {
    const marker = path.join(dir, MARKER);
    files.assertNoLinks(marker);
    try {
      const data = JSON.parse(fs.readFileSync(marker, "utf8"));
      if (data?.owner === OWNER) return data;
    } catch { /* An unreadable marker cannot establish ownership. */ }
    throw Error(i18n.t("arknights.errors.unowned"));
  }
  // Earlier versions replaced the whole deployment and kept the one before it.
  const previous = path.join(parent, "DISABLE_QAQR_previous");
  let old = fs.existsSync(destination) ? readOwned(destination) : null;
  if (!checkOnly && fs.existsSync(previous)) {
    const backup = readOwned(previous);
    if (old) remove(previous);
    else { files.renameDirectory(previous, destination); old = backup; }
  }
  old ||= {};
  const oldSources = old.sources || {};
  const sources = {};
  const mods = new Map();
  let count = 0;
  for (const entry of planned) {
    const id = modId(entry.path), own = {};
    for (const file of [...entry.resources, ...entry.manifests]) own[path.join(id, file.relative)] = [file.path, file.size, file.mtimeMs, file.ctimeMs];
    Object.assign(sources, own);
    mods.set(id, { entry, own });
    count += entry.resources.length;
  }
  const modOrder = [...mods.keys()];
  const unchanged = !force && !changedModPath && JSON.stringify([sources, modOrder, approvedResourcePairs]) === JSON.stringify([oldSources, old.modOrder, old.approvedResourcePairs]);
  // A startup binding check may inspect a current deployment. Only a
  // deliberate sync or launch may create, repair or replace the files.
  if (checkOnly) return unchanged ? old : null;
  // The game uses PC-Bundles alone. Only a worker that will consume Resources
  // needs missing deployed files repaired, including after a failed validation.
  if (unchanged && canReuseBuild?.(markerFingerprint(old))) return old;
  // Each Mod has a folder of its own, and only the folders of Mods that changed are replaced.
  // What stays is not touched at all, not even linked: the tools know a file's content by what
  // the file system records about it, and would read every file of the library again.
  const folder = relative => relative.split(path.sep)[0];
  const oldMods = new Map();
  if (!unchanged) for (const [relative, signature] of Object.entries(oldSources)) {
    const id = folder(relative);
    if (!oldMods.has(id)) oldMods.set(id, {});
    oldMods.get(id)[relative] = signature;
  }
  const replaced = [...mods].filter(([id, { entry, own }]) => {
    if (force || entry.path === changedModPath) return true;
    if (!unchanged && JSON.stringify(own) !== JSON.stringify(oldMods.get(id))) return true;
    if (inspected.reused?.has(entry.path)) return false;
    return !present(path.join(destination, id), entry);
  });
  if (unchanged && !replaced.length) return old;
  const write = (directory, data) => {
    fs.writeFileSync(path.join(directory, MARKER + ".new"), JSON.stringify(data));
    // Rapid part switches can briefly leave the marker locked on Windows.
    files.renameDirectory(path.join(directory, MARKER + ".new"), path.join(directory, MARKER));
  };
  const stage = path.join(parent, `DISABLE_QAQR_stage_${crypto.randomUUID()}`);
  try {
    // Stage additions first, then invalidate the marker before removing any old file.
    for (const [id, { entry }] of replaced) for (const file of [...entry.resources, ...entry.manifests]) {
      const target = path.join(stage, id, file.relative);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      if (file.content) fs.writeFileSync(target, file.content);
      else copy(file.path, target);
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
  return markerFingerprint(marker);
}
function markerFingerprint(marker) {
  return crypto.createHash("sha256").update(JSON.stringify([marker.sources, marker.modOrder, marker.approvedResourcePairs])).digest("hex");
}

module.exports = { prepareDeployment, findConflicts, deploy, fingerprint, markerFingerprint, MARKER };
