"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../../shared/i18n/core.cjs");
const selection = require("./bundle-selection.cjs");

const BUNDLES = new Set([".ab", ".bundle", ".unity3d"]);
const RESOURCES = new Set([".png", ".skel", ".atlas", ".wav", ".txt", ".json", ".ini"]);
const DISABLED = /^(?:DISABLED_|DISABLE_)/i;
const RESOURCE_MANIFEST = ".qaqr-resources.json";
const BINDING_FIELD = "arknights-bindings";
const MAX_MANIFEST = 8 * 1024 * 1024;
const ignored = name => /^\.|^(?:logs|dump)$/i.test(name) || /^(?:preview|_cover)(?:[._]|$)/i.test(name) || /^(?:tags|info)\.json$|^(?:readme|licen[cs]e|copying)(?:\.|$)|^desktop\.ini$/i.test(name);

function inside(file, root) {
  const relative = path.relative(path.resolve(root), path.resolve(file));
  return relative === "" || (!relative.startsWith(".." + path.sep) && relative !== ".." && !path.isAbsolute(relative));
}
function assertNoLinks(file, checked) {
  let current = path.resolve(file);
  for (;;) {
    if (checked?.has(current)) break;
    if (fs.lstatSync(current, { throwIfNoEntry: false })?.isSymbolicLink()) throw Error(i18n.t("arknights.errors.link"));
    checked?.add(current);
    const parent = path.dirname(current);
    if (current === parent) break;
    current = parent;
  }
}
function assertOutsideGame(file, gamePath) {
  assertNoLinks(file);
  if (gamePath && inside(file, path.dirname(gamePath))) throw Error(i18n.t("arknights.errors.gameWrite"));
}
function walk(root, { includeDisabled = false, maxBytes = 2 * 1024 * 1024 * 1024, maxFiles = 20000, includeStats = true, directoryEntries, checkedRoots } = {}) {
  assertNoLinks(root, checkedRoots);
  const files = [];
  let bytes = 0;
  function visit(directory, depth) {
    if (depth > 24) throw Error(i18n.t("arknights.errors.tooLarge"));
    const entries = fs.readdirSync(directory, { withFileTypes: true });
    directoryEntries?.set(path.resolve(directory), entries);
    for (const entry of entries) {
      if (ignored(entry.name) || (!includeDisabled && DISABLED.test(entry.name))) continue;
      if (entry.isSymbolicLink()) throw Error(i18n.t("arknights.errors.link"));
      const file = path.join(directory, entry.name);
      if (entry.isDirectory()) visit(file, depth + 1);
      else if (entry.isFile()) {
        // Appearance labels depend on names and bindings, not resource sizes.
        // Loading, deployment and fingerprints keep the full stat/size checks.
        const stat = includeStats ? fs.statSync(file) : null;
        if (stat) {
          bytes += stat.size;
          if (stat.size > 512 * 1024 * 1024 || bytes > maxBytes) throw Error(i18n.t("arknights.errors.tooLarge"));
        }
        files.push({ path: file, relative: path.relative(root, file), name: entry.name, ext: path.extname(entry.name).toLowerCase(), ...(stat ? { size: stat.size, mtimeMs: stat.mtimeMs, ctimeMs: stat.ctimeMs } : {}) });
      }
      if (files.length > maxFiles) throw Error(i18n.t("arknights.errors.tooLarge"));
    }
  }
  visit(root, 0);
  return files;
}
function resourceKey(name) {
  return name.toLowerCase().replace(/[\x23@]/g, "_").replace(/(?:\[alphe?\]|_alpha)(?=\.png$)/, "[alpha]").replace(/^illust_(?=char_)/, "");
}
function invalid() { throw Error(i18n.t("arknights.errors.invalidManifest")); }
function relativePath(value) {
  if (typeof value !== "string" || !value || /[\\:\x00-\x1f]/.test(value) || value.split("/").some(part => !part || part === "." || part === ".." || /[. ]$/.test(part))) invalid();
  return value;
}
function parseDocument(content) {
  if (typeof content !== "string") invalid();
  try { return JSON.parse(content); } catch { invalid(); }
}
// Version 1 is a single unmodified worker output. Version 2 keeps each
// document relative to the package, so nested filenames and bundleAssets
// have exactly the same meaning when deployed under Resources.
function savedDocuments(raw) {
  const documents = new Map();
  if (raw == null) return documents;
  const data = parseDocument(raw);
  if (data?.schemaVersion === 1) {
    documents.set(RESOURCE_MANIFEST, { relative: RESOURCE_MANIFEST, content: raw, parsed: data });
    return documents;
  }
  if (data?.schemaVersion !== 2 || !Array.isArray(data.documents) || !data.documents.length) invalid();
  for (const doc of data.documents) {
    const parts = relativePath(doc?.relative).split("/");
    const legacyStamp = typeof doc.mtimeMs === "string" && doc.ctimeMs === 0 && /^[0-9a-f]{64}$/.test(doc.mtimeMs);
    if (parts.pop() !== RESOURCE_MANIFEST || parts.some(part => ignored(part) || DISABLED.test(part)) ||
        typeof doc.content !== "string" || (!legacyStamp && !Number.isFinite(doc.mtimeMs)) || !Number.isFinite(doc.ctimeMs)) invalid();
    const key = doc.relative.toLowerCase();
    if (documents.has(key)) invalid();
    documents.set(key, { content: doc.content, mtimeMs: doc.mtimeMs, ctimeMs: doc.ctimeMs });
  }
  return documents;
}
function stored(root) {
  if (!process.env.QAQR_DATA_DIR && process.type !== "browser") return null;
  const store = require("../../mods/store.cjs");
  return store.get(store.owner(root), BINDING_FIELD);
}
// Passing managed explicitly (including null) makes the scan independent
// of the live database. Audits and staged imports use this path.
function readBindings(root, { directoryEntries, managed = stored(root), capture = false, strict = false, virtualOnly = false, documents } = {}) {
  const bindings = new Map(), manifests = [];
  const saved = savedDocuments(managed);
  // A manifest can bind thousands of files in the same directory. Verify each
  // ancestor once per scan, while still checking every resource for links.
  if (!directoryEntries?.has(path.resolve(root))) assertNoLinks(root);
  // Reuse Dirents only from the walk performed in this synchronous scan. Never
  // retain them between requests: a rename or junction replacement must be seen.
  const checkedDirectories = new Set([path.resolve(root), ...(directoryEntries?.keys() || [])]);
  const scannedEntries = new Map();
  for (const [directory, entries] of directoryEntries || []) {
    for (const entry of entries) scannedEntries.set(path.join(directory, entry.name), entry);
  }
  function checkedStat(file, requireSize = false) {
    const parent = path.dirname(path.resolve(file));
    if (!checkedDirectories.has(parent)) {
      assertNoLinks(parent);
      checkedDirectories.add(parent);
    }
    try {
      const stat = (!requireSize && scannedEntries.get(path.resolve(file))) || fs.lstatSync(file);
      if (stat.isSymbolicLink()) throw Error(i18n.t("arknights.errors.link"));
      return stat;
    } catch (error) {
      if (error.code === "ENOENT") return null;
      throw error;
    }
  }
  function addManifest(file, entry, doc) {
    const relative = path.relative(root, file);
    let stat, content;
    if (entry) {
      stat = checkedStat(file, true);
      if (!entry.isFile() || !stat?.isFile() || stat.size > MAX_MANIFEST) invalid();
      content = fs.readFileSync(file, "utf8");
      if (strict && doc && content !== doc.content) throw Error("Binding conflict: " + relative);
    } else {
      content = doc.content;
      const size = Buffer.byteLength(content);
      if (size > MAX_MANIFEST) invalid();
      // Retain the old source signature on evacuation. Unchanged deployed
      // Mods and their NTFS records must survive the switch to the database.
      stat = { size, mtimeMs: doc.mtimeMs ?? require("../../mods/store.cjs").digest(content), ctimeMs: doc.ctimeMs ?? 0 };
    }
    const data = (!entry && doc.parsed) || parseDocument(content);
    if (data?.schemaVersion !== 1 || !Array.isArray(data.resources) || data.resources.length > 20000 ||
        (data.bundleAssets !== undefined && (!data.bundleAssets || typeof data.bundleAssets !== "object" || Array.isArray(data.bundleAssets)))) invalid();
    const directory = path.dirname(file);
    const paths = documents && new Map();
    for (const item of data.resources) {
      const resource = path.join(directory, relativePath(item?.file));
      const bundle = relativePath(item.bundle).toLowerCase(), target = relativePath(item.target);
      const key = resource.toLowerCase();
      if (!inside(resource, directory) || bindings.has(key) || !bundle.endsWith(".ab") || target.includes("/") || !checkedStat(resource)?.isFile()) invalid();
      if (item.appearanceAliases != null && (!Array.isArray(item.appearanceAliases) || item.appearanceAliases.length > 32 || item.appearanceAliases.some(alias => typeof alias !== "string" || !alias || alias.length > 512 || /[\x00-\x1f]/.test(alias)))) invalid();
      const logical = selection.logicalKey(bundle);
      bindings.set(key, { bundle: logical, target, ...(item.appearanceAliases ? { appearanceAliases: item.appearanceAliases } : {}) });
      paths?.set(item, key);
    }
    const result = { path: file, relative, size: stat.size, mtimeMs: stat.mtimeMs, ctimeMs: stat.ctimeMs };
    documents?.set(result, { data, paths });
    if (!entry || capture) result.content = content;
    if (capture) result.physical = !!entry;
    manifests.push(result);
  }
  function visit(directory, depth = 0) {
    if (depth > 24) throw Error(i18n.t("arknights.errors.tooLarge"));
    const entries = directoryEntries?.get(path.resolve(directory)) || fs.readdirSync(directory, { withFileTypes: true });
    const file = path.join(directory, RESOURCE_MANIFEST);
    const key = saved.size && path.relative(root, file).split(path.sep).join("/").toLowerCase();
    const doc = saved.get(key);
    if (doc) saved.delete(key);
    // Physical overrides shadow only the document in their own directory.
    // Use the same traversal position both before and after migration.
    const physical = !virtualOnly && entries.find(entry => entry.name === RESOURCE_MANIFEST);
    if (physical || doc) addManifest(file, physical, doc);
    for (const entry of entries) {
      if (!entry.isDirectory() || ignored(entry.name) || DISABLED.test(entry.name)) continue;
      const child = path.join(directory, entry.name);
      if (!checkedStat(child)?.isDirectory()) invalid();
      checkedDirectories.add(path.resolve(child));
      visit(child, depth + 1);
    }
  }
  visit(root);
  if (saved.size) invalid();
  return { bindings, manifests };
}
function bindingDocuments(root, options) {
  return readBindings(root, { ...options, capture: true }).manifests.map(file => ({
    relative: file.relative.split(path.sep).join("/"), content: file.content
  }));
}
function planBindings(root, { managed = stored(root), directoryEntries } = {}) {
  if (!directoryEntries) {
    directoryEntries = new Map();
    walk(root, { directoryEntries, includeStats: false });
  }
  const before = readBindings(root, { directoryEntries, managed, capture: true, strict: true });
  const physical = before.manifests.filter(file => file.physical);
  let value = managed ?? null;
  if (physical.length) {
    const documents = before.manifests.map(file => ({
      relative: file.relative.split(path.sep).join("/"), content: file.content,
      mtimeMs: file.mtimeMs, ctimeMs: file.ctimeMs
    }));
    value = JSON.stringify({ schemaVersion: 2, documents });
    const after = readBindings(root, { directoryEntries, managed: value, virtualOnly: true });
    if (JSON.stringify([...before.bindings]) !== JSON.stringify([...after.bindings])) invalid();
  }
  return { value, physical, bindings: before.bindings, manifests: before.manifests };
}
// Only call on an explicitly selected package or private import stage.
// The caller owns removal of verified staging copies.
function storeBindings(root, { ownerRoot = root } = {}) {
  const store = require("../../mods/store.cjs");
  const key = store.owner(ownerRoot);
  return store.transaction(() => {
    const plan = planBindings(root, { managed: store.get(key, BINDING_FIELD) ?? null });
    for (const file of plan.physical) {
      const bytes = fs.readFileSync(file.path);
      if (!bytes.equals(Buffer.from(file.content))) invalid();
      const hash = store.archive(key, file.relative.split(path.sep).join("/"), bytes);
      if (!store.loadBytes(hash).equals(bytes)) invalid();
    }
    if (plan.physical.length) store.set(key, BINDING_FIELD, plan.value);
    return plan.physical.map(file => ({ relative: file.relative.split(path.sep).join("/"), content: file.content }));
  });
}
// Group first, then project every nested document onto the exact files being copied.
// Unchanged documents keep their original bytes and signature for incremental deployment.
function projectManifest(file, { data, paths }, selected, bindings) {
  const resources = [], bundles = new Set();
  let changed = false;
  for (const item of data.resources) {
    const key = paths.get(item);
    if (!selected.has(key)) continue;
    const { bundle } = bindings.get(key);
    resources.push(bundle === item.bundle ? item : { ...item, bundle });
    bundles.add(bundle);
    changed ||= bundle !== item.bundle;
  }
  if (!resources.length) return [];
  const assets = new Map();
  for (const [name, hints] of Object.entries(data.bundleAssets || {})) {
    const bundle = selection.logicalKey(name);
    if (!bundles.has(bundle) || !Array.isArray(hints)) { changed = true; continue; }
    changed ||= bundle !== name;
    if (!assets.has(bundle)) assets.set(bundle, new Set());
    for (const asset of hints) assets.get(bundle).add(asset);
  }
  if (!changed && resources.length === data.resources.length) return [file];
  const content = JSON.stringify({ ...data, resources, ...(data.bundleAssets ? {
    bundleAssets: Object.fromEntries([...assets].map(([name, hints]) => [name, [...hints]]))
  } : {}) });
  return [{ ...file, content, size: Buffer.byteLength(content), mtimeMs: crypto.createHash("sha256").update(content).digest("hex"), ctimeMs: 0 }];
}
function inspect(root, checkedRoots, projection) {
  // One listing of each directory serves both passes: a library of thousands of Mods is
  // inspected on every launch, and a second look at every file doubled that time.
  const directoryEntries = new Map();
  const files = walk(root, { directoryEntries, checkedRoots });
  const bundles = files.filter(file => BUNDLES.has(file.ext));
  let resources = files.filter(file => (projection ? selection.LOADABLE : RESOURCES).has(file.ext));
  const documents = projection && new Map();
  const { bindings, manifests: originals } = readBindings(root, { directoryEntries, documents });
  if (projection?.keys) resources = selection.selectFiles(resources, bindings, projection.keys);
  const selected = projection && new Set(resources.map(file => file.path.toLowerCase()));
  const manifests = projection ? originals.flatMap(file => projectManifest(file, documents.get(file), selected, bindings)) : originals;
  const collisions = [];
  const seen = new Map();
  const audioKeys = new Map();
  const identities = [];
  for (const ini of resources.filter(file => file.name.toLowerCase() === "mod.ini")) {
    const content = fs.readFileSync(ini.path, "utf8");
    const character = content.match(/^\s*character\s*=\s*(char_\d+_[\w]+)/im)?.[1];
    const group = content.match(/^\s*voice_group\s*=\s*(\w+)/im)?.[1];
    if (character && group) audioKeys.set(path.dirname(ini.path), `${group}/${character}`.toLowerCase());
  }
  for (const file of resources) {
    if (!projection && [".ini", ".txt", ".json"].includes(file.ext) && !/^(?:sp_dyn_|dyn_|entry_|front_|back_|build_)/i.test(file.name)) continue;
    const scope = file.ext === ".wav" ? [...audioKeys].filter(([dir]) => inside(file.path, dir)).sort((a, b) => b[0].length - a[0].length)[0]?.[1] : "";
    const binding = bindings.get(file.path.toLowerCase());
    const key = (scope ? `audio:${scope}/` : "") + resourceKey(binding?.target || file.name);
    const bundle = binding?.bundle || "";
    const identity = `${bundle}::${key}`;
    if (seen.has(identity)) collisions.push({ key: identity, files: [seen.get(identity), file.relative] });
    else seen.set(identity, file.relative);
    identities.push({ key, bundle, path: file.path, target: binding?.target || file.name, appearanceAliases: binding?.appearanceAliases });
  }
  return { files, resources, bundles, collisions, identities, manifests, keys: [...seen.keys()], kind: bundles.length ? "bundle" : resources.length ? "m4a" : "unknown" };
}
// The worker reads physical manifests directly. Only send the manager's
// documents, using package-relative paths like preview, never database paths.
function workerBindings(root, manifests) {
  const bindings = [], assets = new Map();
  for (const file of manifests) {
    if (!file.content) continue;
    const data = parseDocument(file.content);
    for (const item of data.resources) {
      const relative = path.join(path.dirname(file.relative), item.file).split(path.sep).join("/");
      bindings.push({ file: relative, target: item.target, bundle: item.bundle,
        ...(item.appearanceAliases ? { appearanceAliases: item.appearanceAliases } : {}) });
    }
    for (const [bundle, paths] of Object.entries(data.bundleAssets || {})) {
      if (!Array.isArray(paths)) continue;
      const name = bundle.toLowerCase();
      if (!assets.has(name)) assets.set(name, new Set());
      for (const asset of paths) assets.get(name).add(asset);
    }
  }
  if (!bindings.length) return null;
  return { bindings, ...(assets.size ? { bindingAssets: Object.fromEntries([...assets].map(([name, set]) => [name, [...set]])) } : {}) };
}
function checkWorkerBindings(managed, result) {
  if (managed && result?.managedBindingsVersion !== 1) throw Error(i18n.t("arknights.errors.componentInvalid"));
}
function sourceSnapshot(root, options = {}, forWorker = true) {
  const directoryEntries = new Map();
  const resources = walk(root, { ...options, includeDisabled: true, directoryEntries });
  const { manifests } = readBindings(root, { directoryEntries });
  const records = [...resources, ...manifests].sort((a, b) => a.relative.localeCompare(b.relative));
  const digest = crypto.createHash("sha256");
  const buffer = Buffer.alloc(1024 * 1024);
  for (const file of records) {
    digest.update(file.relative);
    if (file.content) { digest.update(file.content); continue; }
    const fd = fs.openSync(file.path, "r");
    try { let size; while ((size = fs.readSync(fd, buffer, 0, buffer.length, null)) > 0) digest.update(buffer.subarray(0, size)); }
    finally { fs.closeSync(fd); }
  }
  return { fingerprint: digest.digest("hex"), managed: forWorker ? workerBindings(root, manifests) : null };
}
function fingerprint(root, options) {
  return sourceSnapshot(root, options, false).fingerprint;
}
function assertLoadable(root, checkedRoots, bundleKeys = selection.getSelection(root)) {
  const result = inspect(root, checkedRoots, { keys: selection.normalize(bundleKeys) });
  if (result.bundles.length) throw Error(i18n.t("arknights.errors.convertFirst"));
  if (!result.resources.length) throw Error(i18n.t("arknights.errors.noResources"));
  if (result.collisions.length) throw Error(i18n.t("arknights.errors.collision", { name: result.collisions[0].key }));
  return result;
}
function renameDirectory(from, to, rename = fs.renameSync) {
  for (let attempt = 0; ; attempt++) {
    try { rename(from, to); return; }
    catch (error) {
      if (attempt >= 5 || !["EPERM", "EACCES", "EBUSY"].includes(error.code)) throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25 * (attempt + 1));
    }
  }
}

module.exports = { sourceSnapshot, checkWorkerBindings, BINDING_FIELD, bindingDocuments, planBindings, storeBindings, projectManifest, BUNDLES, RESOURCES, DISABLED, RESOURCE_MANIFEST, ignored, inside, assertNoLinks, assertOutsideGame, walk, resourceKey, readBindings, inspect, fingerprint, assertLoadable, renameDirectory };
