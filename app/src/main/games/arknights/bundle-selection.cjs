"use strict";

const path = require("node:path");
const i18n = require("../../../shared/i18n/core.cjs");
const { groupResources, logicalKey, selectionKey, bundleOf, mergedKey, looseBinding } = require("./resource-groups.cjs");

const DISABLED = /^DISABLED?_/i;
const LOADABLE = new Set([".png", ".skel", ".atlas", ".json"]);

// The parts a package of the older layout had switched on (see migration.cjs), in one spelling.
function normalize(keys) {
  if (keys === null) return null;
  if (!Array.isArray(keys) || !keys.length || keys.length > 20000) throw Error(i18n.t("arknights.errors.invalidManifest"));
  const unique = new Set();
  for (const value of keys) {
    const key = selectionKey(value);
    if (!key) throw Error(i18n.t("arknights.errors.invalidManifest"));
    unique.add(key);
  }
  return [...unique].sort();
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
// What a version holds, by part. A version that could be cut holds one.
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
  const { resourceKey } = require("./files.cjs");
  return groupResources(eligible).map(({ key, bundle, kind, skin, stage, picture, resources }) => ({
    key, bundle, kind, skin, ...(stage ? { stage } : {}), ...(picture ? { picture } : {}), enabled: !!enabled,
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

// Filing keeps an import together when even one loadable resource is unassigned.
// A part card is not authority to recycle the other resources in that directory.
function canRemovePart(dir, key) {
  const { bundles, loose } = available(dir);
  return !loose && bundles.length === 1 && bundles[0].key === key;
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

// A summon pack can hold unrelated skins with a single bundle-level key.
// A binding to one of them must not light every other tab in the pack.
function touchesMember(item, group) {
  if (!group.targets?.length || !item.name) return true;
  const stem = value => require("./files.cjs").resourceKey(value)
    .replace(/\.(?:png|atlas|skel|json)$/, "").replace(/\[alpha\]$/, "")
    .replace(/__(?:page|atlas)\d+$/, "").replace(/^(?:front|back|build)_/, "");
  const name = stem(item.name);
  if (!/^(?:token|trap|enemy)_/.test(name)) return true;
  return group.targets.some(target => stem(target) === name);
}

function replacements(index, enabledBundles) {
  const result = {}, owners = new Map();
  const wanted = new Set(index.bundles.map(logicalKey));
  for (const mod of enabledBundles(wanted)) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    for (const bundle of mod.bundles) {
      if (!wanted.has(bundle)) continue;
      const groups = mod.groups?.filter(group => group.bundle === bundle);
      (result[bundle] ||= []).push(groups ? { ...owner, key: bundle } : owner);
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
    if (key === bundle && !mods.some(mod => mod.groups?.some(group => group.targets?.length))) continue;
    result[item.id] = mods.flatMap(({ owner, groups }) => {
      if (!groups) return [owner];
      const group = groups.find(group => (group.key === key || group.key === bundle) && touchesMember(item, group));
      return group ? [{ ...owner, key: group.key }] : [];
    });
  }
  return result;
}

module.exports = { LOADABLE, logicalKey, selectionKey, bundleOf, mergedKey, normalize, describeBundles, available, canRemovePart, previewKey, replacements };
