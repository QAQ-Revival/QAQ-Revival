"use strict";
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const files = require("./files.cjs");
const selection = require("./bundle-selection.cjs");
const store = require("../../mods/store.cjs");
const { groupResources } = require("./resource-groups.cjs");
const { t } = require("../../../shared/i18n/core.cjs");

const ORIGIN = "arknights-split";
const slash = value => value.split(path.sep).join("/");
const keyOf = value => value.toLowerCase();
const cleanName = name => name.replace(files.DISABLED, "");

// Only the matching split receipt can identify the collection this AB
// came from. A new Mod can reuse a folder name after an import.
function collectionName(directory, bundle) {
  const value = store.get(store.owner(directory), ORIGIN);
  if (!value) return "";
  try {
    const receipt = JSON.parse(value);
    return receipt.bundle === bundle && typeof receipt.source === "string" ? receipt.source : "";
  } catch { return ""; }
}

// Partition the *complete* binding set. Several manifests can contribute to
// one game AB; neither a subfolder nor an outfit is a package boundary.
function partition(root, managed) {
  const directoryEntries = new Map(), documents = new Map();
  const entries = files.walk(root, { directoryEntries, includeStats: false });
  const { bindings, manifests } = files.readBindings(root, {
    directoryEntries, managed, capture: true, strict: true, documents,
  });
  const parts = new Map();
  const loose = [];
  for (const file of entries) {
    const binding = bindings.get(keyOf(file.path));
    const raw = !binding && files.BUNDLES.has(file.ext);
    if (!binding && !raw) {
      if (files.RESOURCES.has(file.ext) && file.ext !== ".txt") loose.push(file.relative);
      continue;
    }
    const bundle = raw ? slash(file.relative) : binding.bundle;
    const id = raw ? "raw:" + keyOf(bundle) : bundle;
    if (!parts.has(id)) parts.set(id, { bundle, raw, entries: [] });
    parts.get(id).entries.push({ file: slash(file.relative), ...binding });
  }
  if (parts.size < 2) return [];
  // Don't invent a parent AB for an unbound texture, script or audio file.
  if (loose.length || bindings.size !== [...parts.values()].filter(p => !p.raw).reduce((n, p) => n + p.entries.length, 0))
    throw Error(t("arknights.errors.splitUnbound"));
  const result = [];
  for (const part of parts.values()) {
    if (!part.raw) {
      const selected = new Set(part.entries.map(item => keyOf(path.join(root, item.file))));
      const docs = manifests.flatMap(file => files.projectManifest(file, documents.get(file), selected, bindings))
        .map(file => ({ relative: slash(file.relative), content: file.content, mtimeMs: store.digest(file.content), ctimeMs: 0 }));
      if (!docs.length) throw Error(t("arknights.errors.invalidManifest"));
      part.managed = JSON.stringify({ schemaVersion: 2, documents: docs });
    }
    result.push(part);
  }
  return result.sort((a, b) => a.bundle.localeCompare(b.bundle, "en", { numeric: true }));
}

function describe(part) {
  if (part.raw) return path.parse(part.bundle).name;
  const kinds = new Set(groupResources(part.entries).map(g => g.kind));
  if (kinds.has("dynamic")) return "动态立绘";
  if (kinds.has("illustration")) return kinds.size > 1 ? "立绘＋小人" : "立绘";
  if (kinds.has("battle") || kinds.has("base")) return "小人";
  if (/^arts\/dynchars\//.test(part.bundle)) return "动态立绘";
  if (/^(?:skinpack|chararts)\/char_/.test(part.bundle)) return "立绘＋小人";
  return path.parse(part.bundle).name;
}

// Format titles only from a safe directory name and a verified binding. The
// original name stays in the receipt even if a short title is displayed.
function title(source, part) {
  const type = describe(part);
  const stem = path.parse(part.bundle).name;
  if (/^avg\/characters\//.test(part.bundle)) {
    const npc = stem.match(/^avg(?:new)?_npc_(\d+)(.*)$/i);
    const person = npc ? "NPC " + npc[1] + npc[2].replaceAll("_", " · ") : stem.replace(/^(avg(?:new)?|char)_/i, "");
    return t("arknights.parts.sections.story") + " · " + person;
  }
  if (/^avg\/(?:images|imgs|bg|backgrounds)\//.test(part.bundle)) {
    const id = stem.replace(/^(?:avg_img_|pic_)/, "").replace(/^rogue_(\d+)_/, "集成战略 $1 · ");
    return t("arknights.parts.sections.cg") + " · " + id;
  }
  if (/\/token_/.test(part.bundle)) return t("arknights.categories.groups.summons") + " · " + stem;
  if (/动态立绘[＋+]小人|立绘[＋+]小人/.test(source))
    return source.replace(/(?:动态)?立绘[＋+]小人/, type) + (/多职业/.test(source) ? " · " + stem : "");
  return source + " · " + type;
}

function availableName(parent, proposed, reserved, occupied) {
  const safe = cleanName(proposed).replace(/[\\/:*?"<>|\x00-\x1f]/g, "_").slice(0, 110).trim().replace(/[. ]+$/, "");
  if (!safe || safe.startsWith(".") || /^(?:con|prn|aux|nul|com\d|lpt\d)(?:\.|$)/i.test(safe))
    throw Error(t("arknights.errors.invalidPath"));
  for (let i = 1; i <= 10000; i++) {
    const name = i === 1 ? safe : safe + " (" + i + ")";
    const id = keyOf(name);
    if (reserved.has(id) || occupied(path.join(parent, name))) continue;
    reserved.add(id);
    return name;
  }
  throw Error(t("arknights.errors.tooLarge"));
}

function planParts(root, parts, { source, keys, reserved, occupied, label = title }) {
  const enabled = !files.DISABLED.test(path.basename(root));
  const parent = path.dirname(root);
  const matched = new Set();
  const result = parts.map(part => {
    const wanted = keys?.filter(key => selection.bundleOf(key) === part.bundle);
    const selected = !keys || !!wanted.length;
    const partial = selected && wanted && !wanted.includes(part.bundle) ? wanted : null;
    if (partial) {
      // A choice saved before the default look's artwork had a key per elite stage names them all.
      const groups = groupResources(part.entries).map(group => group.key);
      if (partial.some(key => !groups.some(group => group === key || selection.mergedKey(group) === key))) throw Error(t("arknights.errors.changed"));
    }
    for (const key of wanted || []) matched.add(key);
    const name = availableName(parent, label(source, part), reserved, occupied);
    return { ...part, name, folder: (enabled && selected ? "" : "DISABLED_") + name, keys: partial };
  });
  if (keys && matched.size !== keys.length) throw Error(t("arknights.errors.changed"));
  return result;
}

function copyFile(root, output, relative) {
  const from = path.join(root, relative), to = path.join(output, relative);
  if (!files.inside(from, root) || !files.inside(to, output)) throw Error(t("arknights.errors.invalidPath"));
  files.assertNoLinks(from);
  files.assertNoLinks(to);
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.copyFileSync(from, to, fs.constants.COPYFILE_EXCL);
}

// Never reuse an automatically generated picture of the whole collection.
// Explicit user choices belong to the user and survive the split.
function writePart(owner, part, preferences, origin) {
  const selected = preferences.selection;
  const generated = !preferences.previewPicked && typeof preferences.arknightsPreview === "number" && selected === ":custom";
  for (const [field, value] of Object.entries(preferences)) {
    if ([files.BINDING_FIELD, "arknights-bundles", "arknightsPreview", ORIGIN].includes(field)) continue;
    if (generated && ["selection", "mime", "image"].includes(field)) continue;
    if (field === "conversion") {
      const conversion = JSON.parse(value);
      const names = new Set(part.entries.map(r => keyOf(r.file)));
      conversion.plans = (conversion.plans || []).filter(p => p.target && names.has(keyOf(p.target.replaceAll("\\", "/"))));
      if (conversion.selectedIds) conversion.selectedIds = conversion.plans.map(p => p.id);
      store.set(owner, field, JSON.stringify(conversion));
    } else store.set(owner, field, value);
  }
  store.set(owner, ORIGIN, JSON.stringify({ ...origin, bundle: part.bundle }));
  if (part.managed) store.set(owner, files.BINDING_FIELD, part.managed);
  if (part.keys) store.set(owner, "arknights-bundles", JSON.stringify(part.keys));
}
function materialize(root, target, part, attachments = []) {
  files.assertNoLinks(target);
  fs.mkdirSync(target);
  for (const entry of part.entries) copyFile(root, target, entry.file);
  for (const name of attachments) copyFile(root, target, name);
  const { bindings } = files.readBindings(target, { managed: part.managed ?? null, virtualOnly: true });
  if (!part.raw && (bindings.size !== part.entries.length ||
      [...bindings.values()].some(b => b.bundle !== part.bundle))) throw Error(t("arknights.errors.invalidManifest"));
}

function occupied(db, key) {
  return ["preferences", "archive", "bindings"].some(table =>
    db.prepare("SELECT 1 FROM " + table + " WHERE owner=? LIMIT 1").get(key));
}

function archiveOwner(db, key, saved) {
  if (occupied(db, saved) || db.prepare("SELECT 1 FROM bindings WHERE owner=?").get(key))
    throw Error(t("arknights.errors.changed"));
  for (const table of ["preferences", "archive"])
    db.prepare("UPDATE " + table + " SET owner=? WHERE owner=?").run(saved, key);
}

// This path only handles freshly imported, disabled packages. Existing
// libraries use the separately audited migration with an external archive.
function splitImported(root) {
  const parts = partition(root);
  if (!parts.length) return [root];
  if (!files.DISABLED.test(path.basename(root))) throw Error(t("arknights.errors.changed"));
  const db = store.database(), parent = path.dirname(root), owner = store.owner(root);
  const preferences = Object.fromEntries(db.prepare("SELECT field,value FROM preferences WHERE owner=?").all(owner)
    .map(({ field, value }) => [field, value]));
  const reserved = new Set(fs.readdirSync(parent).map(n => keyOf(cleanName(n))));
  const source = cleanName(path.basename(root));
  const plans = planParts(root, parts, { source, keys: selection.getSelection(root), reserved,
    occupied: dir => occupied(db, store.owner(dir)) });
  const saved = "arknights-split/" + crypto.randomUUID();
  const mapped = new Set(parts.flatMap(p => p.entries.map(e => keyOf(e.file))));
  const extras = [];
  const manifests = [];
  for (const entry of fs.readdirSync(root, { recursive: true, withFileTypes: true })) {
    if (entry.isSymbolicLink()) throw Error(t("arknights.errors.link"));
    if (entry.isDirectory()) continue;
    if (!entry.isFile()) throw Error(t("arknights.errors.invalidPath"));
    const rel = slash(path.relative(root, path.join(entry.parentPath, entry.name)));
    if (entry.name === files.RESOURCE_MANIFEST) manifests.push(rel);
    else if (!mapped.has(keyOf(rel))) extras.push(rel);
  }
  const work = fs.mkdtempSync(path.join(parent, ".qaqr-split-"));
  const original = path.join(work, "original"), moved = [];
  const destinations = plans.map(part => path.join(parent, part.folder));
  let committed = false;
  try {
    for (const [i, part] of plans.entries()) {
      // Keep arbitrary attachments once. Author metadata, licences and
      // explicitly selected covers must be accessible on each new item.
      const docs = i === 0 ? extras : extras.filter(name =>
        /^(?:tags\.json|info\.json|(?:readme|licen[cs]e|copying|preview|_cover)(?:\.|$))/i.test(name) ||
        name === preferences.selection);
      materialize(root, path.join(work, String(i)), part, docs);
    }
    store.transaction(() => {
      archiveOwner(db, owner, saved);
      for (const name of manifests) store.archive(saved, name, fs.readFileSync(path.join(root, name)));
      fs.renameSync(root, original);
      for (const [i, part] of plans.entries()) {
        const target = destinations[i];
        if (fs.existsSync(target) || fs.existsSync(path.join(parent, part.name))) throw Error(t("arknights.errors.changed"));
        writePart(store.owner(target), part, preferences, { source, saved });
        const staged = path.join(work, String(i));
        fs.renameSync(staged, target);
        moved.push([staged, target]);
      }
    });
    committed = true;
    return destinations;
  } catch (error) {
    for (const [staged, target] of moved.reverse()) fs.renameSync(target, staged);
    if (fs.existsSync(original)) fs.renameSync(original, root);
    throw error;
  } finally {
    // Never discard the only remaining original after a failed rollback.
    if (committed || !fs.existsSync(original)) {
      try { fs.rmSync(work, { recursive: true, force: true }); } catch { /* Hidden private staging only. */ }
    }
  }
}
module.exports = { ORIGIN, collectionName, partition, describe, title, planParts, copyFile, writePart, cleanName,
  materialize, occupied, archiveOwner, splitImported };
