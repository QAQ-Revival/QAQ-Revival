"use strict";

const path = require("node:path");
const store = require("../../mods/store.cjs");
const i18n = require("../../../shared/i18n/core.cjs");
const { groupResources, logicalKey, selectionKey, bundleOf, mergedKey, looseBinding } = require("./resource-groups.cjs");

const FIELD = "arknights-bundles";
const DISABLED = /^DISABLED?_/i;
const LOADABLE = new Set([".png", ".skel", ".atlas", ".json"]);

function normalize(keys) {
  if (keys === null) return null;
  if (!Array.isArray(keys) || !keys.length || keys.length > 20000) throw Error(i18n.t("arknights.errors.invalidManifest"));
  const unique = new Set();
  for (const value of keys) {
    const key = selectionKey(value);
    if (!key) throw Error(i18n.t("arknights.errors.invalidManifest"));
    unique.add(key);
  }
  // Existing presets may select the entire AB, or every stage of the default look's artwork
  // under its older single key. A child adds nothing beside its parent.
  return [...unique].filter(key => {
    const parent = bundleOf(key), merged = mergedKey(key);
    return (key === parent || !unique.has(parent)) && !(merged && unique.has(merged));
  }).sort();
}
function owner(dir) {
  return store.owner(path.join(path.dirname(dir), path.basename(dir).replace(DISABLED, "")));
}
// The folder name is the master switch. Its remembered selection survives a disable,
// and an absent preference keeps old libraries on the original whole-Mod behaviour.
function getSelection(dir) {
  if (!process.env.QAQR_DATA_DIR && process.type !== "browser") return null;
  const raw = store.get(owner(dir), FIELD);
  if (raw == null) return null;
  return normalize(JSON.parse(raw));
}
function setSelection(dir, keys) {
  store.set(owner(dir), FIELD, keys === null ? null : JSON.stringify(normalize(keys)));
}

function boundResources(entries, bindings) {
  const resources = [];
  for (const file of entries) {
    if (!LOADABLE.has(file.ext)) continue;
    const binding = bindings.get(file.path.toLowerCase()) || looseBinding(file.name);
    if (binding) resources.push({ ...binding, relative: file.relative, ext: file.ext, file });
  }
  return resources;
}
function expand(groups, keys) {
  const requested = new Set(keys);
  const found = new Set(), active = new Set();
  for (const { key, bundle } of groups) {
    const merged = mergedKey(key);
    if (requested.has(bundle)) found.add(bundle);
    if (merged && requested.has(merged)) found.add(merged);
    if (requested.has(key)) found.add(key);
    if (requested.has(key) || requested.has(bundle) || (merged && requested.has(merged))) active.add(key);
  }
  if (found.size !== requested.size) throw Error(i18n.t("arknights.errors.changed"));
  return active;
}

// Group all of a Mod's validated bindings together, including groups spanning several
// nested manifests. Only the chosen underlying files reach the worker.
function selectFiles(entries, bindings, keys) {
  const resources = boundResources(entries, bindings);
  const groups = groupResources(resources);
  const active = expand(groups, keys);
  const selected = new Set();
  for (const group of groups) if (active.has(group.key)) {
    for (const resource of group.resources) selected.add(resource.file);
  }
  return entries.filter(file => selected.has(file));
}
function describeBundles(dir, resources, enabled = !DISABLED.test(path.basename(dir))) {
  const eligible = [];
  for (const item of resources) {
    const ext = (item.ext || path.extname(item.relative || item.target || item.resource || "")).toLowerCase();
    if ([".ab", ".bundle", ".unity3d"].includes(ext)) return [];
    if (!LOADABLE.has(ext)) continue;
    if (logicalKey(item.bundle)) eligible.push(item);
    else if (!item.bundle) {
      const inferred = looseBinding(item.target || item.resource);
      if (inferred) eligible.push({ ...item, ...inferred });
    }
  }
  if (!eligible.length) return [];
  const selected = enabled && getSelection(dir);
  const active = selected && new Set(selected);
  const { resourceKey } = require("./files.cjs");
  return groupResources(eligible).map(({ key, bundle, kind, skin, stage, resources }) => ({
    key, bundle, kind, skin, ...(stage ? { stage } : {}),
    enabled: !!enabled && (!active || active.has(bundle) || active.has(key) || active.has(mergedKey(key))),
    targets: resources.map(item => resourceKey(item.target || item.resource))
  })).sort((a, b) => a.key.localeCompare(b.key));
}
function available(dir, wanted) {
  const files = require("./files.cjs");
  const directoryEntries = new Map();
  const entries = files.walk(dir, { directoryEntries, includeStats: false });
  if (entries.some(file => files.BUNDLES.has(file.ext))) throw Error(i18n.t("arknights.errors.convertFirst"));
  const { bindings } = files.readBindings(dir, { directoryEntries });
  const resources = entries.filter(file => LOADABLE.has(file.ext));
  const bound = boundResources(resources, bindings);
  return { bundles: describeBundles(dir, wanted ? bound.filter(item => wanted.has(item.bundle)) : bound), loose: bound.length !== resources.length };
}

// The library and the game's extracted preview use the same grouping. A game
// illustration can be named after its texture, without the worker's "illust_" prefix.
function previewKey(item, bundle) {
  let target = item.name || item.subject || "";
  if (item.kind === "image" && /^char_\d+_/i.test(target) && !/__texture_/i.test(target)) target = "illust_" + target;
  if (item.kind === "spine" && /^(front|back|build|battle)$/.test(item.role) && !/^(front|back|build)_/i.test(target)) {
    // A single battle skeleton without a side shares the front/back selection.
    target = (item.role === "battle" ? "front" : item.role) + "_" + target;
  }
  const [group] = groupResources([{ bundle, target }]);
  return group.key;
}

function replacements(index, enabledBundles) {
  const result = {}, owners = new Map();
  const wanted = new Set(index.bundles.map(logicalKey));
  for (const mod of enabledBundles(wanted)) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    for (const bundle of mod.bundles) {
      if (!wanted.has(bundle)) continue;
      const groups = mod.groups?.filter(group => group.bundle === bundle);
      (result[bundle] ||= []).push(groups ? { ...owner, key: bundle, conflict: groups.some(group => group.conflict) } : owner);
      if (!owners.has(bundle)) owners.set(bundle, []);
      owners.get(bundle).push({ owner, groups });
    }
  }
  for (const item of index.items) {
    const bundle = logicalKey(item.source);
    const mods = owners.get(bundle);
    if (!mods?.some(mod => mod.groups)) continue;
    const key = previewKey(item, bundle);
    // Unknown item names and older tools still use the AB-level entry. An empty
    // item array is intentional: a different part of this AB was selected.
    if (key === bundle) continue;
    result[item.id] = mods.flatMap(({ owner, groups }) => {
      if (!groups) return [owner];
      const group = groups.find(group => group.key === key || group.key === bundle);
      return group ? [{ ...owner, key: group.key, conflict: !!group.conflict }] : [];
    });
  }
  return result;
}

// IPC switches change only the named groups. A preset's array is an absolute selection.
function change(dir, keys, enable) {
  if (typeof enable !== "boolean") throw Error(i18n.t("arknights.errors.invalidPath"));
  const { bundles, loose } = available(dir);
  // An unrecognized resource still has a folder switch until it can be bound.
  // The normal deployment still validates the files before enabling.
  if (!bundles.length && loose && keys === null) return { enabled: enable, bundleKeys: undefined, bundles };
  if (!bundles.length) throw Error(i18n.t("arknights.errors.noResources"));
  const wanted = keys === null ? null : expand(bundles, normalize(keys));
  for (const item of bundles) if (!wanted || wanted.has(item.key)) item.enabled = enable;
  const active = bundles.filter(item => item.enabled);
  if (!active.length) return { enabled: false, bundleKeys: getSelection(dir), bundles };
  // A parent key must first expand before deselecting one child. Only still-complete
  // sibling ABs may collapse back to the older parent spelling.
  const partial = new Set(bundles.filter(item => !item.enabled).map(item => item.bundle));
  const bundleKeys = !loose && active.length === bundles.length ? null :
    normalize(active.map(item => partial.has(item.bundle) ? item.key : item.bundle));
  return { enabled: true, bundleKeys, bundles };
}

// The groups of one Mod that stand for a part of the game. A part is an outfit's
// art or model (`bundle::role::outfit`) or a whole logical bundle. A Mod that
// could not be split holds the bundle as one group and covers each of its parts.
function covering(bundles, part) {
  const bundle = bundleOf(part);
  return bundles.filter(item => item.key === part || item.key === bundle || (part === bundle && item.bundle === bundle) || mergedKey(item.key) === part);
}

// One part is given to one Mod, or back to the game when no Mod is chosen.
// Every other Mod listed loses just that part and keeps the rest of its own
// selection. Only the Mods whose state changes are returned.
function usePart(mods, key, chosen) {
  const part = selectionKey(key);
  if (!part) throw Error(i18n.t("arknights.errors.invalidPath"));
  const plan = [];
  let found = chosen == null;
  for (const mod of mods) {
    const take = mod === chosen;
    const { bundles } = available(mod.directory);
    const keys = covering(bundles, part).filter(item => item.enabled !== take).map(item => item.key);
    if (take) found = covering(bundles, part).length > 0;
    if (!keys.length) continue;
    const next = change(mod.directory, keys, take);
    plan.push({ ...mod, enable: next.enabled, bundleKeys: next.bundleKeys });
  }
  if (!found) throw Error(i18n.t("arknights.errors.changed"));
  return plan;
}

module.exports = { LOADABLE, logicalKey, selectionKey, bundleOf, mergedKey, normalize, getSelection, setSelection, selectFiles, describeBundles, available, previewKey, replacements, change, covering, usePart };
