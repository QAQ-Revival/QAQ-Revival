"use strict";

module.exports = {
  getPinnedModsForCharacter,
  setPinnedModsForCharacter,
  applyPinnedStateToMods,
  movePinnedModsToTop,
  readModTagsFromDir,
  writeModTagsToDir,
  updateMetadata,
  readModMetadataFromDir
};
const path = require("path");
const fs = require("fs");
function normalizePinnedModNames(value, availableNames = null) {
  const list = Array.isArray(value) ? value : [];
  const seen = new Set();
  const availableSet = Array.isArray(availableNames) ? new Set(availableNames) : null;
  const normalized = [];
  for (const item of list) {
    const name = String(item || "").trim();
    if (!name || seen.has(name)) continue;
    if (availableSet && !availableSet.has(name)) continue;
    seen.add(name);
    normalized.push(name);
  }
  return normalized;
}
function getPinnedModsForCharacter(characterName, availableNames = null) {
  const charactersDirectories = require("../characters/directories.cjs");
  const configStore = require("../config/store.cjs");
  if (!configStore.currentConfig.pinnedMods) configStore.currentConfig.pinnedMods = {};
  const {
    key,
    value
  } = charactersDirectories.getCharacterConfigStoreValue(configStore.currentConfig.pinnedMods, characterName, []);
  const normalized = normalizePinnedModNames(value, availableNames);
  const existing = Array.isArray(value) ? value : [];
  if (existing.length !== normalized.length || existing.some((name, index) => name !== normalized[index])) {
    if (normalized.length > 0) {
      configStore.currentConfig.pinnedMods[key] = normalized;
    } else {
      delete configStore.currentConfig.pinnedMods[key];
    }
    configStore.saveConfig(configStore.currentConfig);
  }
  return normalized;
}
function setPinnedModsForCharacter(characterName, pinnedMods) {
  const charactersDirectories = require("../characters/directories.cjs");
  const configStore = require("../config/store.cjs");
  const normalized = normalizePinnedModNames(pinnedMods);
  if (!configStore.currentConfig.pinnedMods) configStore.currentConfig.pinnedMods = {};
  const {
    key,
    value
  } = charactersDirectories.getCharacterConfigStoreValue(configStore.currentConfig.pinnedMods, characterName, []);
  const existing = Array.isArray(value) ? value : [];
  const changed = existing.length !== normalized.length || existing.some((name, index) => name !== normalized[index]);
  if (!changed) return normalized;
  if (normalized.length > 0) {
    configStore.currentConfig.pinnedMods[key] = normalized;
  } else {
    delete configStore.currentConfig.pinnedMods[key];
  }
  configStore.saveConfig(configStore.currentConfig);
  return normalized;
}
function applyPinnedStateToMods(characterName, mods) {
  const pinnedNames = getPinnedModsForCharacter(characterName, mods.map(mod => mod.name));
  const pinnedIndexMap = new Map(pinnedNames.map((name, index) => [name, index]));
  return mods.map(mod => ({
    ...mod,
    pinned: pinnedIndexMap.has(mod.name),
    pinnedIndex: pinnedIndexMap.has(mod.name) ? pinnedIndexMap.get(mod.name) : -1
  }));
}
function movePinnedModsToTop(mods) {
  const pinned = [];
  const normal = [];
  for (const mod of mods) {
    if (mod.pinned) pinned.push(mod);else normal.push(mod);
  }
  pinned.sort((a, b) => {
    const indexDiff = (a.pinnedIndex ?? Number.MAX_SAFE_INTEGER) - (b.pinnedIndex ?? Number.MAX_SAFE_INTEGER);
    if (indexDiff !== 0) return indexDiff;
    return a.name.localeCompare(b.name, "zh-CN");
  });
  return [...pinned, ...normal];
}
function normalizeModTags(tags) {
  return Array.isArray(tags) ? tags.map(tag => typeof tag === "string" ? tag : tag && tag.name ? String(tag.name) : "").filter(Boolean) : [];
}
const store = require("./store.cjs");
const labels = require("./arknights-import-labels.cjs");
function readModTagsFromDir(modDir) {
  return normalizeModTags(readModMetadataFromDir(modDir).tags);
}
function writeModTagsToDir(modDir, tags) {
  const normalized = normalizeModTags(tags);
  updateMetadata(modDir, { tags: normalized });
  return normalized;
}
function updateMetadata(modDir, patch) {
  const key = store.owner(modDir);
  const overrides = JSON.parse(store.get(key, "metadata") || "{}");
  store.set(key, "metadata", JSON.stringify({ ...overrides, ...patch }));
}
function readModMetadataFromDir(modDir) {
  const owner = store.owner(modDir);
  let author = {}, imported = {};
  try {
    const file = path.join(modDir, "tags.json");
    const exists = fs.existsSync(file);
    const fallback = !exists && store.get(owner, "tagsSource");
    if (fallback || exists) {
      const bytes = fallback ? store.loadBytes(fallback) : fs.readFileSync(file);
      const data = JSON.parse(bytes);
      if (data && typeof data === "object" && !Array.isArray(data)) author = data;
      if (labels.knownBatch(author)) {
        const rule = store.get(owner, labels.FIELD);
        if (rule) imported = labels.present(author, fallback || store.digest(bytes), labels.folderName(modDir), JSON.parse(rule));
      }
    }
  } catch { /* Keep user notes accessible if an author's file cannot be parsed. */ }
  // Explicit edits (even empty values) always take precedence over imported defaults.
  const metadata = { ...author, ...imported, ...JSON.parse(store.get(owner, "metadata") || "{}") };
  // These two hints belong to the verified import receipt alone. Neither
  // tags.json nor a generic metadata patch can supply a substitute title.
  delete metadata.importDisplayName;
  delete metadata.importNameConflict;
  if (!Object.hasOwn(metadata, "displayName")) {
    if (imported.importDisplayName) metadata.importDisplayName = imported.importDisplayName;
    if (imported.importNameConflict) metadata.importNameConflict = true;
  }
  return metadata;
}
