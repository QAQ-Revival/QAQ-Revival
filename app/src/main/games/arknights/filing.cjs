"use strict";

// Files a package into the library: its resources are cut by part, and each part becomes one
// version in the folder of that part (placement.cjs, layout.cjs). Resources are moved, never
// copied, and what a user added to the package goes with the versions.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const files = require("./files.cjs");
const layout = require("./layout.cjs");
const placement = require("./placement.cjs");
const selection = require("./bundle-selection.cjs");
const store = require("../../mods/store.cjs");
const { t } = require("../../../shared/i18n/core.cjs");

// What a version remembers in the database: the part it is of, the item it belongs to, the folder
// it is (so that a renamed or moved folder is known again) and the package it came with.
const PART = "arknights-part", ITEM = "arknights-item", FOLDER = "arknights-folder", ORIGIN = "arknights-split";
const SELECTION = "arknights-bundles";
const DOCUMENT = /^(?:tags\.json|info\.json|(?:readme|licen[cs]e|copying)(?:\.|$))/i;
const slash = value => value.split(path.sep).join("/");
const clean = name => name.replace(files.DISABLED, "");
const lower = value => value.toLowerCase();

function parse(value, fallback = null) {
  try { return JSON.parse(value) ?? fallback; } catch { return fallback; }
}
function identity(directory) {
  const stat = fs.statSync(directory, { bigint: true });
  return stat.dev + ":" + stat.ino;
}

// The folders of the library by what they hold. A folder keeps its name for as long as it exists,
// whatever the game or the user calls the thing later.
class Folders {
  constructor(library) {
    this.library = library;
    this.items = new Map();
    this.parts = new Map();
    this.taken = new Map();
    // Parts and items that have a folder on disk, apart from those only planned.
    this.settled = new Set();
    for (const version of layout.allVersions(library)) {
      const owner = store.owner(version.path);
      const key = store.get(owner, PART);
      if (key) this.learn(version.path, key, store.get(owner, ITEM));
    }
  }
  itemOf(directory) {
    const levels = path.relative(this.library, directory).split(path.sep);
    return path.join(this.library, ...levels.slice(0, 2));
  }
  learn(directory, key, itemId) {
    const part = layout.partFolder(directory), item = this.itemOf(directory);
    this.settled.add(key).add(itemId);
    // One that was only planned gives way to the folder that is there.
    if (!fs.existsSync(this.parts.get(key) || "")) this.parts.set(key, part);
    this.taken.set(lower(part), key);
    if (itemId) {
      if (!fs.existsSync(this.items.get(itemId) || "")) this.items.set(itemId, item);
      if (item !== part) this.taken.set(lower(item), itemId);
    }
  }
  choose(known, parent, name, id, detail) {
    if (known && fs.existsSync(known)) return known;
    for (const candidate of [name, placement.safeName(name + "（" + detail + "）")]) {
      const directory = path.join(parent, candidate);
      const owner = this.taken.get(lower(directory));
      if (!owner || owner === id) return directory;
    }
    for (let i = 2; ; i++) {
      const directory = path.join(parent, placement.safeName(name + " " + i));
      if (!this.taken.has(lower(directory))) return directory;
    }
  }
  folderFor(key, place) {
    const known = this.parts.get(key);
    if (known && fs.existsSync(known)) return known;
    const stem = key.split("::", 1)[0].split("/").at(-1).replace(/\.ab$/, "");
    const base = path.join(this.library, placement.CATEGORIES[place.category].folder);
    const item = place.category === "operators" ? path.join(base, place.item)
      : this.choose(this.items.get(place.itemId), base, place.item, place.part === null ? key : place.itemId, stem);
    const folder = place.part === null ? item : this.choose(null, item, place.part, key, key.split("::").slice(1).join(" ").replace(/^char_\d+_/, "") || stem);
    this.parts.set(key, folder);
    this.taken.set(lower(folder), key);
    if (place.category !== "operators") {
      this.items.set(place.itemId, item);
      if (item !== folder) this.taken.set(lower(item), place.itemId);
    }
    return folder;
  }
}

// `own` is the name of the version that is to be called something else.
function availableName(folder, label, reserved, own = "") {
  const taken = new Set(reserved);
  try { for (const name of fs.readdirSync(folder)) if (clean(name) !== own) taken.add(lower(path.join(folder, clean(name)))); } catch { /* A new folder. */ }
  for (let i = 1; ; i++) {
    const name = label ? (i === 1 ? label : label + " (" + i + ")") : "版本 " + i;
    const directory = path.join(folder, name);
    if (own && lower(name) === lower(own)) return name;
    if (taken.has(lower(directory)) || store.sql("SELECT 1 FROM preferences WHERE owner=? LIMIT 1").get(store.owner(directory))) continue;
    reserved.add(lower(directory));
    return name;
  }
}

// What filing a package would do. Nothing is written: the plan can be kept in a journal, and
// carried out again after an interruption (see perform).
//   enabled  whether the package was switched on, with the parts its older selection left on
//   name     what the package is called; the version's name is what that says beyond item and part
function plan(source, { folders, context, enabled = false, name, hint = "", owner = store.owner(source), managed = store.get(owner, files.BINDING_FIELD) ?? null }) {
  const directoryEntries = new Map(), documents = new Map();
  const entries = files.walk(source, { directoryEntries, includeStats: false });
  const { bindings, manifests } = files.readBindings(source, { directoryEntries, managed, capture: true, strict: true, documents });
  const { parts, raw } = placement.partition(entries, bindings, { bundles: files.BUNDLES, loadable: selection.LOADABLE });
  const metadata = parse(store.get(owner, "metadata"), {});
  const receipt = parse(store.get(owner, ORIGIN), {});
  const title = name || clean(path.basename(source));
  const keys = parse(store.get(owner, SELECTION));
  const active = Array.isArray(keys) ? new Set(selection.normalize(keys)) : null;
  const pieces = [
    ...parts.map(part => ({ ...part, key: part.key || "?" + title })),
    ...raw.map(file => ({ key: placement.rawKey(file.relative) || "?" + path.parse(file.name).name, kind: "raw", raw: true, resources: [{ file }] })),
  ];
  // A package without any resource (a note, a sound the PC client cannot load) is kept as it is.
  if (!pieces.length) pieces.push({ key: "?" + title, kind: "unknown", resources: [] });
  const reserved = new Set();
  const places = pieces.map(piece => placement.place(piece.key, context, hint));
  // A package for several outfits names them all. None of them tells its versions apart.
  const mentioned = [hint, ...places.flatMap(place => [place.item, place.part])];
  const versions = pieces.map((piece, at) => {
    const place = places[at];
    const folder = folders.folderFor(piece.key, place);
    const known = [...mentioned, path.basename(folder), path.basename(path.dirname(folder)), ...placement.internalNames(piece.key)];
    const label = placement.versionName(typeof metadata.displayName === "string" && metadata.displayName.trim() || title, known) ||
      placement.versionName(receipt.source, known);
    const merged = selection.mergedKey(piece.key);
    const on = enabled && !piece.raw && !!piece.resources.length && (!active || active.has(piece.key) || active.has(piece.bundle) || (merged && active.has(merged)));
    const target = path.join(folder, (on ? "" : layout.PREFIX) + availableName(folder, label, reserved));
    return { key: piece.key, itemId: place.itemId, raw: !!piece.raw, enabled: on, target, files: piece.resources.map(item => slash(item.file.relative)) };
  });
  const origin = receipt.source || clean(path.basename(source));
  if (versions.length === 1) return { source, owner, whole: true, origin, versions: [{ ...versions[0], files: undefined }] };
  const owned = new Set(versions.flatMap(version => version.files.map(lower)));
  const attachments = [];
  for (const entry of fs.readdirSync(source, { recursive: true, withFileTypes: true })) {
    if (entry.isSymbolicLink()) throw Error(t("arknights.errors.link"));
    if (!entry.isFile()) continue;
    const relative = slash(path.relative(source, path.join(entry.parentPath, entry.name)));
    if (entry.name !== files.RESOURCE_MANIFEST && !owned.has(lower(relative))) attachments.push(relative);
  }
  const cover = store.get(owner, "selection");
  for (const version of versions) {
    if (version.raw) continue;
    const selected = new Set(version.files.map(relative => lower(path.join(source, relative))));
    const own = manifests.flatMap(file => files.projectManifest(file, documents.get(file), selected, bindings))
      .map(file => ({ relative: slash(file.relative), content: file.content, mtimeMs: store.digest(file.content), ctimeMs: 0 }));
    if (own.length) version.managed = JSON.stringify({ schemaVersion: 2, documents: own });
  }
  // Attachments go with the first version. What describes the package, and a cover the user chose, goes with each.
  const shared = attachments.filter(relative => DOCUMENT.test(relative) || relative === cover);
  return { source, owner, whole: false, origin, versions, attachments, shared, manifests: manifests.filter(file => file.physical).map(file => slash(file.relative)) };
}

// The folder of a version now: it may have been switched since it was planned.
function live(target) {
  const other = path.join(path.dirname(target), (files.DISABLED.test(path.basename(target)) ? "" : layout.PREFIX) + clean(path.basename(target)));
  return !fs.existsSync(target) && fs.existsSync(other) ? other : target;
}
function inside(root, relative) {
  const file = path.join(root, ...relative.split("/"));
  if (!files.inside(file, root)) throw Error(t("arknights.errors.invalidPath"));
  return file;
}
// Moves what the plan names. A step that was already done is left as it is, so that a plan from
// the journal can be carried out from any point. Returns the steps done, for undo.
function perform(filed) {
  const done = [];
  const { source, versions } = filed;
  try {
    if (filed.whole) {
      const target = live(versions[0].target);
      if (fs.existsSync(source)) {
        if (fs.existsSync(target)) throw Error(t("arknights.errors.changed"));
        fs.mkdirSync(path.dirname(target), { recursive: true });
        files.renameDirectory(source, target);
        done.push([source, target]);
      } else if (!fs.existsSync(target)) throw Error(t("arknights.errors.changed"));
      return done;
    }
    const targets = versions.map(version => live(version.target));
    const move = (relative, target) => {
      const from = inside(source, relative), to = inside(target, relative);
      if (!fs.existsSync(from)) {
        if (!fs.existsSync(to)) throw Error(t("arknights.errors.changed"));
        return;
      }
      if (fs.existsSync(to)) throw Error(t("arknights.errors.changed"));
      files.assertNoLinks(from);
      fs.mkdirSync(path.dirname(to), { recursive: true });
      files.renameDirectory(from, to);
      done.push([from, to]);
    };
    for (const target of targets.slice(1)) for (const relative of filed.shared) {
      const from = inside(source, relative), to = inside(target, relative);
      if (fs.existsSync(to) || !fs.existsSync(from)) continue;
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.copyFileSync(from, to, fs.constants.COPYFILE_EXCL);
      done.push([null, to]);
    }
    versions.forEach((version, i) => { for (const relative of version.files) move(relative, targets[i]); });
    for (const relative of filed.attachments) move(relative, targets[0]);
    return done;
  } catch (error) {
    undo(done);
    throw error;
  }
}
function undo(done) {
  for (const [from, to] of [...done].reverse()) {
    if (!from) fs.rmSync(to, { force: true });
    else {
      fs.mkdirSync(path.dirname(from), { recursive: true });
      files.renameDirectory(to, from);
    }
    // The folders made on the way go too: an empty one would be listed as a version.
    for (let at = path.dirname(to); ; at = path.dirname(at)) try { fs.rmdirSync(at); } catch { break; }
  }
}
// The emptied package folder. Only folders and the binding documents, which are in the database, are left in it.
function discard(filed) {
  if (filed.whole || !fs.existsSync(filed.source)) return;
  for (const relative of filed.manifests || []) fs.rmSync(inside(filed.source, relative), { force: true });
  (function empty(directory) {
    for (const entry of fs.readdirSync(directory, { withFileTypes: true })) if (entry.isDirectory()) empty(path.join(directory, entry.name));
    try { fs.rmdirSync(directory); } catch { /* Something was added meanwhile. It stays where it is. */ }
  })(filed.source);
}

function moveRows(from, to) {
  if (from === to) return;
  for (const table of ["preferences", "archive"]) {
    store.sql("DELETE FROM " + table + " WHERE owner=?").run(to);
    store.sql("UPDATE " + table + " SET owner=? WHERE owner=?").run(to, from);
  }
}
const place = (owner, version, target) => {
  store.set(owner, PART, version.key);
  store.set(owner, ITEM, version.itemId);
  store.set(owner, FOLDER, identity(live(target)));
  store.set(owner, SELECTION, null);
};
// Hands what the database knows about the package to its versions, inside the caller's
// transaction. The rows of a package that was cut are kept under `saved`.
function record(filed, saved = "arknights-split/" + crypto.randomUUID()) {
  const { owner, versions, origin } = filed;
  if (filed.whole) {
    const [version] = versions;
    const target = store.owner(version.target);
    // Carried out before, by a run that stopped right after.
    if (store.get(target, PART) === version.key && !store.sql("SELECT 1 FROM preferences WHERE owner=?").get(owner)) return null;
    moveRows(owner, target);
    store.set(target, ORIGIN, JSON.stringify({ ...parse(store.get(target, ORIGIN), {}), source: origin, bundle: version.key.split("::", 1)[0] }));
    place(target, version, version.target);
    return null;
  }
  const rows = store.sql("SELECT field,value FROM preferences WHERE owner=?").all(owner);
  if (!rows.length && versions.every(version => store.get(store.owner(version.target), PART) === version.key)) return null;
  const preferences = Object.fromEntries(rows.map(({ field, value }) => [field, value]));
  const receipt = parse(preferences[ORIGIN], {});
  // A generated picture of the whole package is no picture of one part. It is drawn again.
  const generated = !preferences.previewPicked && typeof preferences.arknightsPreview === "number" && preferences.selection === ":custom";
  const plans = parse(preferences.conversion);
  for (const version of versions) {
    const target = store.owner(version.target);
    for (const [field, value] of Object.entries(preferences)) {
      if ([files.BINDING_FIELD, SELECTION, "arknightsPreview", "conversion", ORIGIN, PART, ITEM, FOLDER].includes(field)) continue;
      if (generated && ["selection", "mime", "image"].includes(field)) continue;
      store.set(target, field, value);
    }
    if (plans) {
      const names = new Set(version.files.map(lower));
      const own = (plans.plans || []).filter(item => item.target && names.has(lower(item.target.replaceAll("\\", "/"))));
      store.set(target, "conversion", JSON.stringify({ ...plans, plans: own, ...(plans.selectedIds ? { selectedIds: own.map(item => item.id) } : {}) }));
    }
    store.set(target, files.BINDING_FIELD, version.managed || null);
    store.set(target, ORIGIN, JSON.stringify({ ...receipt, source: origin, saved, bundle: version.key.split("::", 1)[0] }));
    place(target, version, version.target);
  }
  for (const table of ["preferences", "archive"]) {
    if (table === "archive") for (const version of versions)
      store.sql("INSERT OR IGNORE INTO archive SELECT ?,name,hash,created FROM archive WHERE owner=? AND name='tags.json'").run(store.owner(version.target), owner);
    store.sql("UPDATE " + table + " SET owner=? WHERE owner=?").run(saved, owner);
  }
  return saved;
}

// Files one package now, all or nothing. Returns its versions, in the plan's order.
function file(source, options) {
  const filed = plan(source, options);
  // Bindings written on disk by a converter move into the database with the package.
  if (filed.whole) files.storeBindings(source);
  const done = perform(filed);
  try { store.transaction(() => record(filed)); }
  catch (error) { undo(done); throw error; }
  if (filed.whole) for (const { relative } of physicalManifests(filed.versions[0].target)) fs.rmSync(inside(filed.versions[0].target, relative), { force: true });
  discard(filed);
  for (const version of filed.versions) options.folders.learn(version.target, version.key, version.itemId);
  layout.prune(options.folders.library, path.dirname(source));
  return filed.versions.map(({ key, raw, enabled, target }) => ({ key, raw, enabled, path: target }));
}
function physicalManifests(directory) {
  return files.readBindings(directory, { capture: true }).manifests.filter(manifest => manifest.physical).map(manifest => ({ relative: slash(manifest.relative) }));
}

// Switches a version by its folder. The caller sees to it that a part has one version in use.
function rename(directory, enabled) {
  const target = path.join(path.dirname(directory), (enabled ? "" : layout.PREFIX) + clean(path.basename(directory)));
  if (target !== directory) {
    if (fs.existsSync(target)) throw Error(t("arknights.errors.invalidPath"));
    files.renameDirectory(directory, target);
  }
  return target;
}

module.exports = { live, availableName, PART, ITEM, FOLDER, ORIGIN, SELECTION, Folders, plan, perform, undo, discard, record, file, rename, identity, moveRows, clean };
