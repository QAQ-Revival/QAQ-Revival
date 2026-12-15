"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../../shared/i18n/core.cjs");

const BUNDLES = new Set([".ab", ".bundle", ".unity3d"]);
const RESOURCES = new Set([".png", ".skel", ".atlas", ".wav", ".txt", ".json", ".ini"]);
const DISABLED = /^(?:DISABLED_|DISABLE_)/i;
const RESOURCE_MANIFEST = ".qaqr-resources.json";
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
function readBindings(root, { directoryEntries } = {}) {
  const bindings = new Map();
  // Converted copies keep their binding document in the manager database.
  // User-provided manifests remain valid inputs, including nested manifests.
  const store = require("../../mods/store.cjs");
  const managed = (process.env.QAQR_DATA_DIR || process.type === "browser") && store.get(store.owner(root), "arknights-bindings");
  const manifests = [];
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
  const relativePath = value => {
    if (typeof value !== "string" || !value || /[\\:\x00-\x1f]/.test(value) || value.split("/").some(part => !part || part === "." || part === ".." || /[. ]$/.test(part))) throw Error(i18n.t("arknights.errors.invalidManifest"));
    return value;
  };
  function visit(directory, depth = 0) {
    if (depth > 24) throw Error(i18n.t("arknights.errors.tooLarge"));
    let entries = directoryEntries?.get(path.resolve(directory)) || fs.readdirSync(directory, { withFileTypes: true });
    if (!depth && managed && !entries.some(item => item.name === RESOURCE_MANIFEST)) {
      entries = [...entries, { name: RESOURCE_MANIFEST, managed }];
    }
    for (const entry of entries) {
      const file = path.join(directory, entry.name);
      if (entry.name === RESOURCE_MANIFEST) {
        const stat = entry.managed ? null : checkedStat(file, true);
        if (!entry.managed && (!entry.isFile() || !stat?.isFile() || stat.size > 8 * 1024 * 1024)) throw Error(i18n.t("arknights.errors.invalidManifest"));
        const data = JSON.parse(entry.managed || fs.readFileSync(file, "utf8"));
        if (data.schemaVersion !== 1 || !Array.isArray(data.resources) || data.resources.length > 20000) throw Error(i18n.t("arknights.errors.invalidManifest"));
        for (const item of data.resources) {
          const resource = path.join(directory, relativePath(item.file));
          const bundle = relativePath(item.bundle).toLowerCase();
          const target = relativePath(item.target);
          if (!inside(resource, directory) || bindings.has(resource.toLowerCase()) || !bundle.endsWith(".ab") || target.includes("/") || !checkedStat(resource)?.isFile()) throw Error(i18n.t("arknights.errors.invalidManifest"));
          if (item.appearanceAliases != null && (!Array.isArray(item.appearanceAliases) || item.appearanceAliases.length > 32 || item.appearanceAliases.some(alias => typeof alias !== "string" || !alias || alias.length > 512 || /[\x00-\x1f]/.test(alias)))) throw Error(i18n.t("arknights.errors.invalidManifest"));
          bindings.set(resource.toLowerCase(), { bundle, target, ...(item.appearanceAliases ? { appearanceAliases: item.appearanceAliases } : {}) });
        }
        if (entry.managed) manifests.push({ path: file, relative: RESOURCE_MANIFEST, content: managed,
          size: Buffer.byteLength(managed), mtimeMs: store.digest(managed), ctimeMs: 0 });
        else manifests.push({ path: file, relative: path.relative(root, file), size: stat.size, mtimeMs: stat.mtimeMs, ctimeMs: stat.ctimeMs });
      } else if (entry.isDirectory() && !ignored(entry.name) && !DISABLED.test(entry.name)) {
        if (!checkedStat(file)?.isDirectory()) throw Error(i18n.t("arknights.errors.invalidManifest"));
        checkedDirectories.add(path.resolve(file));
        visit(file, depth + 1);
      }
    }
  }
  visit(root);
  return { bindings, manifests };
}
function inspect(root, checkedRoots) {
  // One listing of each directory serves both passes: a library of thousands of Mods is
  // inspected on every launch, and a second look at every file doubled that time.
  const directoryEntries = new Map();
  const files = walk(root, { directoryEntries, checkedRoots });
  const { bindings, manifests } = readBindings(root, { directoryEntries });
  const bundles = files.filter(file => BUNDLES.has(file.ext));
  const resources = files.filter(file => RESOURCES.has(file.ext));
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
    if ([".ini", ".txt", ".json"].includes(file.ext) && !/^(?:sp_dyn_|dyn_|entry_|front_|back_|build_)/i.test(file.name)) continue;
    const scope = file.ext === ".wav" ? [...audioKeys].filter(([dir]) => inside(file.path, dir)).sort((a, b) => b[0].length - a[0].length)[0]?.[1] : "";
    const binding = bindings.get(file.path.toLowerCase());
    const key = (scope ? `audio:${scope}/` : "") + resourceKey(binding?.target || file.name);
    const bundle = binding?.bundle || "";
    const identity = `${bundle}::${key}`;
    if (seen.has(identity)) collisions.push({ key: identity, files: [seen.get(identity), file.relative] });
    else seen.set(identity, file.relative);
    identities.push({ key, bundle, path: file.path });
  }
  return { files, resources, bundles, collisions, identities, manifests, keys: [...seen.keys()], kind: bundles.length ? "bundle" : resources.length ? "m4a" : "unknown" };
}
function fingerprintFiles(root, options) {
  return [...walk(root, { ...options, includeDisabled: true }), ...readBindings(root).manifests].sort((a, b) => a.relative.localeCompare(b.relative));
}
function fingerprint(root, options = {}) {
  const digest = crypto.createHash("sha256");
  const buffer = Buffer.alloc(1024 * 1024);
  for (const file of fingerprintFiles(root, options)) {
    digest.update(file.relative);
    if (file.content) { digest.update(file.content); continue; }
    const fd = fs.openSync(file.path, "r");
    try { let size; while ((size = fs.readSync(fd, buffer, 0, buffer.length, null)) > 0) digest.update(buffer.subarray(0, size)); }
    finally { fs.closeSync(fd); }
  }
  return digest.digest("hex");
}
function assertLoadable(root, checkedRoots) {
  const result = inspect(root, checkedRoots);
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

module.exports = { BUNDLES, RESOURCES, DISABLED, RESOURCE_MANIFEST, ignored, inside, assertNoLinks, assertOutsideGame, walk, resourceKey, readBindings, inspect, fingerprint, assertLoadable, renameDirectory };
