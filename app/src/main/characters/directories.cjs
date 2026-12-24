"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  listCharacterDirectories,
  readCharacterInventory,
  readCharacterList,
  sortCharacterEntries,
  resolveCharacterEntry,
  resolveCharacterPath,
  resolveCanonicalCharacterInstallTarget,
  resolveCharacterModPath,
  resolveExistingStandardModDirectory,
  modFolders,
  modFolderPath,
  getCanonicalCharacterConfigKey,
  getCharacterStoreEntry,
  getCharacterConfigStoreValue,
  getCharacterModCacheKeys,
  trackCharacterUsage,
  ensureDefaultCharacterFolders,
  buildLegacyImportResponse,
  buildCharacterRefreshResponse,
  buildCharacterOrganizePreview
};
const path = require("path");
const fs = require("fs");
const charactersCatalog = require("./catalog.cjs");
const shelves = require("./shelves.cjs");
const charactersCleanup = require("./cleanup.cjs");
const charactersFallbacks = require("./fallbacks.cjs");
const charactersHidden = require("./hidden.cjs");
const charactersImages = require("./images.cjs");
const charactersOrganization = require("./organization.cjs");
const charactersSkins = require("./skins.cjs");
const configStore = require("../config/store.cjs");
const gamesSettings = require("../games/settings.cjs");
const modLoaders = require("../mods/loaders.cjs");
const systemPaths = require("../system/paths.cjs");
const systemWindows = require("../system/windows.cjs");
const { libraryOf, mapBatches } = require("./library.cjs");
function modFolders(characterRootPath, gameId2 = gamesSettings.getActiveGameScopeId()) {
  return libraryOf(gameId2).mods(characterRootPath);
}
function modFolderPath(characterRootPath, name, gameId2 = gamesSettings.getActiveGameScopeId()) {
  return libraryOf(gameId2).modPath(characterRootPath, name);
}
const CHARACTER_DIRECTORY_STATS_CACHE = new Map();
function directoryStats(entries) {
  let modCount = 0, enabledCount = 0, hasInfoJson = false;
  for (const entry of entries) {
    if (entry.isDirectory()) {
      modCount++;
      if (!entry.name.startsWith("DISABLED_")) enabledCount++;
    } else if (entry.isFile() && /^info\.json$/i.test(entry.name)) hasInfoJson = true;
  }
  return { modCount, enabledCount, fileCount: entries.length, hasInfoJson };
}
function getCharacterDirectoryStats(characterRootPath, directoryEntries, gameId = gamesSettings.getActiveGameScopeId()) {
  try {
    const library = libraryOf(gameId);
    if (!library.modsBelowItem) {
      const mods = library.mods(characterRootPath);
      directoryEntries?.set(characterRootPath, mods);
      return directoryStats(mods);
    }
    const cacheKey = gamesSettings.getActiveGameScopeId() + "|" + characterRootPath;
    const stamp = !directoryEntries ? fs.statSync(characterRootPath, { bigint: true }) : null;
    const cached = stamp && CHARACTER_DIRECTORY_STATS_CACHE.get(cacheKey);
    if (cached && cached.stamp.ino === stamp.ino && cached.stamp.mtimeNs === stamp.mtimeNs && cached.stamp.ctimeNs === stamp.ctimeNs)
      return cached.stats;
    const entries = fs.readdirSync(characterRootPath, {
      withFileTypes: true
    });
    directoryEntries?.set(characterRootPath, entries);
    const stats = directoryStats(entries);
    if (stamp) CHARACTER_DIRECTORY_STATS_CACHE.set(cacheKey, { stamp, stats });
    if (CHARACTER_DIRECTORY_STATS_CACHE.size > 2048) CHARACTER_DIRECTORY_STATS_CACHE.delete(CHARACTER_DIRECTORY_STATS_CACHE.keys().next().value);
    return stats;
  } catch (_) {
    return {
      modCount: 0,
      enabledCount: 0,
      fileCount: 0,
      hasInfoJson: false
    };
  }
}
function compareCharacterDirectoryEntries(left, right) {
  const score = entry => {
    const hasModsBonus = entry.modCount > 0 ? 1e5 : 0;
    const mappedBonus = entry.mapped ? 1e3 : 0;
    const infoBonus = entry.hasInfoJson ? 100 : 0;
    const fileBonus = entry.fileCount > 0 ? 10 : 0;
    return hasModsBonus + mappedBonus + infoBonus + fileBonus + entry.modCount;
  };
  const scoreDiff = score(left) - score(right);
  if (scoreDiff !== 0) return scoreDiff;
  if (left.enabledCount !== right.enabledCount) {
    return left.enabledCount - right.enabledCount;
  }
  const leftKey = charactersCatalog.normalizeCharacterFolderKey(left.diskName);
  const rightKey = charactersCatalog.normalizeCharacterFolderKey(right.diskName);
  return rightKey.localeCompare(leftKey);
}
// UI readers share an in-flight listing, never a stale snapshot after a
// completed scan. Large flat libraries use the native reader off-thread.
const reading = new Map();
function readCharacterInventory(modsPath, gameId) {
  const key = gameId + "|" + modsPath;
  if (reading.has(key)) return reading.get(key);
  const task = (async () => {
    const found = await libraryOf(gameId).inventory(modsPath);
    return { entries: characterEntries(modsPath, gameId, found.characters, found.listings, true), ...found };
  })().finally(() => reading.delete(key));
  reading.set(key, task);
  return task;
}
function listCharacterDirectories(modsPath, gameId2 = gamesSettings.getActiveGameScopeId(), directoryEntries) {
  if (!modsPath || !fs.existsSync(modsPath)) return [];
  const { snapshot } = libraryOf(gameId2);
  if (snapshot) {
    const { characters, listings } = snapshot(modsPath);
    if (directoryEntries) for (const [root, mods] of listings) directoryEntries.set(root, mods);
    return characterEntries(modsPath, gameId2, characters, listings, true);
  }
  return characterEntries(modsPath, gameId2, shelves.items(modsPath), directoryEntries, false);
}
function characterEntries(characterBasePath, gameId2, entries, directoryEntries, scanned) {
  const foreignDefaults = getForeignDefaultCharacters(gameId2);
  const deduped = new Map();
  entries.forEach(entry => {
    if (!scanned && (!entry.isDirectory() || entry.name.startsWith(".") || charactersOrganization.isLegacyCharacterContainerName(entry.name))) return;
    const mappingEntry = charactersCatalog.getCharacterMappingEntry(entry.name, gameId2);
    const characterRootPath = entry.root || path.join(characterBasePath, entry.name);
    const stats = scanned ? directoryStats(directoryEntries.get(characterRootPath)) : getCharacterDirectoryStats(characterRootPath, directoryEntries, gameId2);
    if (foreignDefaults.has(entry.name) && (scanned ? !stats.modCount && !stats.hasInfoJson :
        shouldHideForeignDefaultCharacterFolder(characterRootPath, entry.name, gameId2, foreignDefaults))) return;
    const characterEntry = {
      displayName: mappingEntry?.displayName || entry.name,
      diskName: entry.name,
      canonicalEnName: mappingEntry?.canonicalEnName || null,
      mapped: !!mappingEntry,
      characterRootPath,
      ...(entry.tab ? { tab: entry.tab, kind: entry.kind } : {}),
      ...stats
    };
    const existing = deduped.get(characterEntry.displayName);
    if (!existing || compareCharacterDirectoryEntries(characterEntry, existing) > 0) {
      deduped.set(characterEntry.displayName, characterEntry);
    }
  });
  return Array.from(deduped.values());
}
let characterNames;
function sortCharacterEntries(entries, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const customOrder = Array.isArray(configStore.currentConfig.characterOrdersByGame?.[gameId2]) ? configStore.currentConfig.characterOrdersByGame[gameId2] : gameId2 === "endfield" && Array.isArray(configStore.currentConfig.characterOrder) ? configStore.currentConfig.characterOrder : [];
  // Folder keys and collation were recomputed on every comparator call.
  characterNames ||= new Intl.Collator("zh");
  const orderIndex = new Map();
  if (customOrder.length) {
    const ranks = new Map(customOrder.map((name, index) => [charactersCatalog.normalizeCharacterFolderKey(charactersCatalog.getCharacterMappingEntry(name, gameId2)?.displayName || name), index]));
    for (const entry of entries) orderIndex.set(entry, ranks.get(charactersCatalog.normalizeCharacterFolderKey(entry.displayName)));
  }
  return [...entries].sort((left, right) => {
    const leftIndex = orderIndex.get(left);
    const rightIndex = orderIndex.get(right);
    const hasLeftIndex = Number.isInteger(leftIndex);
    const hasRightIndex = Number.isInteger(rightIndex);
    if (hasLeftIndex && hasRightIndex && leftIndex !== rightIndex) {
      return leftIndex - rightIndex;
    }
    if (hasLeftIndex !== hasRightIndex) {
      return hasLeftIndex ? -1 : 1;
    }
    if (right.modCount !== left.modCount) return right.modCount - left.modCount;
    return characterNames.compare(left.displayName, right.displayName);
  });
}
function resolveCharacterEntryDirect(characterName, gameId2 = gamesSettings.getActiveGameScopeId(), withStats = true) {
  if (!charactersSkins.isSafeAppearancePathSegment(characterName)) return null;
  const modsPath = gamesSettings.getModsPath(gameId2), library = libraryOf(gameId2);
  library.assertUsable(modsPath);
  if (!modsPath || !fs.existsSync(modsPath)) return null;
  const mappingEntry = charactersCatalog.getCharacterMappingEntry(characterName, gameId2);
  const candidates = [characterName, mappingEntry?.displayName, mappingEntry?.canonicalEnName, mappingEntry?.jasmName, ...(Array.isArray(mappingEntry?.aliases) ? mappingEntry.aliases : [])].map(name => String(name || "").trim()).filter(charactersSkins.isSafeAppearancePathSegment);
  const seen = new Set(), find = library.finder(modsPath);
  let best = null;
  for (const candidateName of candidates) {
    const key = charactersCatalog.normalizeCharacterFolderKey(candidateName);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    const candidatePath = find(candidateName);
    try {
      if (!candidatePath || !fs.existsSync(candidatePath) || !fs.statSync(candidatePath).isDirectory()) continue;
    } catch (_) {
      continue;
    }
    const candidateMapping = charactersCatalog.getCharacterMappingEntry(candidateName, gameId2) || mappingEntry;
    const found = {
      displayName: candidateMapping?.displayName || candidateName,
      diskName: candidateName,
      canonicalEnName: candidateMapping?.canonicalEnName || null,
      mapped: !!candidateMapping,
      characterRootPath: candidatePath
    };
    // Two folders of one character: open the one the character list shows.
    if (best || withStats) Object.assign(found, getCharacterDirectoryStats(candidatePath, undefined, gameId2));
    if (best && best.modCount === undefined) Object.assign(best, getCharacterDirectoryStats(best.characterRootPath, undefined, gameId2));
    if (!best || compareCharacterDirectoryEntries(found, best) > 0) best = found;
  }
  return best;
}
function resolveCharacterEntry(characterName, gameId2 = gamesSettings.getActiveGameScopeId(), withStats = true) {
  if (!charactersSkins.isSafeAppearancePathSegment(characterName)) return null;
  const modsPath = gamesSettings.getModsPath(gameId2);
  if (!modsPath || !fs.existsSync(modsPath)) return null;
  const directResolved = resolveCharacterEntryDirect(characterName, gameId2, withStats);
  if (directResolved) return directResolved;
  const aliases = charactersCatalog.getCharacterAliasCandidates(characterName, gameId2);
  const aliasKeys = new Set(aliases.map(alias => charactersCatalog.normalizeCharacterFolderKey(alias)));
  const entries = listCharacterDirectories(modsPath, gameId2);
  const resolved = entries.find(entry => aliasKeys.has(charactersCatalog.normalizeCharacterFolderKey(entry.displayName)) || aliasKeys.has(charactersCatalog.normalizeCharacterFolderKey(entry.diskName)));
  if (resolved) return resolved;
  const directPath = libraryOf(gameId2).finder(modsPath)(characterName);
  if (directPath && fs.existsSync(directPath)) {
    const mappingEntry = charactersCatalog.getCharacterMappingEntry(characterName, gameId2);
    return {
      displayName: mappingEntry?.displayName || characterName,
      diskName: characterName,
      canonicalEnName: mappingEntry?.canonicalEnName || null,
      mapped: !!mappingEntry,
      characterRootPath: directPath,
      ...getCharacterDirectoryStats(directPath, undefined, gameId2)
    };
  }
  return null;
}
function resolveCharacterPath(characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  // Resolving a single Mod or preview never needs the counts of its siblings.
  return resolveCharacterEntry(characterName, gameId2, false)?.characterRootPath || null;
}
function resolveCanonicalCharacterInstallTarget(characterName, gameId2 = gamesSettings.getActiveGameScopeId(), {
  ensure = true
} = {}) {
  const rawName = charactersSkins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
  if (ensure) charactersHidden.assertCharacterVisible(rawName, gameId2);
  if (!rawName) return {
    characterName: "",
    characterPath: null
  };
  const canonicalCharacterName = charactersSkins.assertSafeAppearancePathSegment(getCanonicalCharacterConfigKey(rawName, gameId2), i18n.t("backend.validation.canonicalCharacterName"));
  const modsPath = gamesSettings.getModsPath(gameId2);
  if (ensure && modsPath && !fs.existsSync(modsPath)) fs.mkdirSync(modsPath, { recursive: true });
  const library = libraryOf(gameId2);
  library.assertUsable(modsPath);
  if (!modsPath) {
    return {
      characterName: canonicalCharacterName,
      characterPath: null
    };
  }
  // GIMI collections commonly use aliases such as Ayaka or Raiden. Keep all
  // imports in the existing directory so detail/actions see the same Mods.
  const characterPath = library.incomingRoot?.(modsPath, canonicalCharacterName)
    || resolveCharacterPath(rawName, gameId2) || library.newRoot(modsPath, canonicalCharacterName);
  if (!systemPaths.isPathInsideDirectory(characterPath, modsPath)) {
    throw new Error(i18n.t("backend.characters.directories.invalidCharacterPath"));
  }
  if (ensure) {
    systemWindows.probeWritableDirectory(characterPath, i18n.t("backend.validation.characterDirectory", {
      canonicalCharacterName
    }));
  }
  return {
    characterName: canonicalCharacterName,
    characterPath
  };
}
function resolveCharacterModPath(characterName, modName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const safeModName = charactersSkins.assertSafeAppearancePathSegment(modName, i18n.t("backend.validation.modName"));
  const charPath = resolveCharacterPath(characterName, gameId2);
  if (!charPath) return null;
  const library = libraryOf(gameId2);
  return library.findMod(charPath, safeModName)?.modPath || library.modPath(charPath, safeModName);
}
function resolveExistingStandardModDirectory(characterName, modName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const safeModName = charactersSkins.assertSafeAppearancePathSegment(modName, i18n.t("backend.validation.modName"));
  charactersOrganization.organizeLegacyCharacterFoldersIfNeeded(gameId2);
  const charPath = resolveCharacterPath(characterName, gameId2);
  if (!charPath) return null;
  return libraryOf(gameId2).findMod(charPath, safeModName);
}
function getCanonicalCharacterConfigKey(characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const mapping = charactersCatalog.getCharacterMappingEntry(characterName, gameId2);
  if (mapping) return mapping.displayName;
  const resolvedEntry = resolveCharacterEntry(characterName, gameId2);
  if (resolvedEntry?.displayName) return resolvedEntry.displayName;
  return characterName;
}
function getCharacterStoreEntry(store, characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  if (!store || typeof store !== "object") {
    return {
      key: getCanonicalCharacterConfigKey(characterName, gameId2),
      value: void 0
    };
  }
  const resolvedEntry = resolveCharacterEntry(characterName, gameId2);
  const canonicalKey = resolvedEntry?.displayName || charactersCatalog.getCharacterMappingEntry(characterName, gameId2)?.displayName || characterName;
  const aliases = charactersCatalog.getCharacterAliasCandidates(characterName, gameId2, resolvedEntry);
  for (const alias of aliases) {
    if (Object.prototype.hasOwnProperty.call(store, alias)) {
      return {
        key: alias,
        value: store[alias],
        canonicalKey
      };
    }
  }
  const normalizedAliasKeys = new Set(aliases.map(alias => charactersCatalog.normalizeCharacterFolderKey(alias)));
  for (const key of Object.keys(store)) {
    if (normalizedAliasKeys.has(charactersCatalog.normalizeCharacterFolderKey(key))) {
      return {
        key,
        value: store[key],
        canonicalKey
      };
    }
  }
  return {
    key: canonicalKey,
    value: void 0,
    canonicalKey
  };
}
function moveCharacterStoreValueToCanonicalKey(store, characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  if (!store || typeof store !== "object") return {
    key: getCanonicalCharacterConfigKey(characterName, gameId2),
    value: void 0
  };
  const {
    key,
    value,
    canonicalKey
  } = getCharacterStoreEntry(store, characterName, gameId2);
  if (key && canonicalKey && key !== canonicalKey && value !== void 0) {
    store[canonicalKey] = value;
    delete store[key];
    configStore.saveConfig(configStore.currentConfig);
    return {
      key: canonicalKey,
      value,
      canonicalKey
    };
  }
  return {
    key: canonicalKey || key,
    value,
    canonicalKey: canonicalKey || key
  };
}
function getCharacterConfigStoreValue(store, characterName, fallbackValue, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const {
    key,
    value,
    canonicalKey
  } = moveCharacterStoreValueToCanonicalKey(store, characterName, gameId2);
  return {
    key: canonicalKey || key,
    value: value !== void 0 ? value : fallbackValue
  };
}
function getCharacterModCacheKeys(characterName, modName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  return charactersCatalog.getCharacterAliasCandidates(characterName, gameId2, resolveCharacterEntry(characterName, gameId2)).map(alias => `${gameId2 === "genshin-impact" ? "genshin-impact/" : ""}${alias}/${modName}`);
}
function trackCharacterUsage(characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  if (!configStore.currentConfig.characterUsage) configStore.currentConfig.characterUsage = {};
  const canonicalCharacterName = getCanonicalCharacterConfigKey(characterName, gameId2);
  configStore.currentConfig.characterUsage[canonicalCharacterName] = Date.now();
  configStore.saveConfig(configStore.currentConfig);
  return canonicalCharacterName;
}
function getForeignDefaultCharacters(gameId2) {
  const ownDefaults = new Set(charactersCatalog.getDefaultCharactersForGame(gameId2));
  const foreignDefaults = new Set();
  Object.entries(charactersFallbacks.FALLBACK_DEFAULT_CHARACTERS_BY_GAME).forEach(([targetGameId]) => {
    const characters = charactersCatalog.getDefaultCharactersForGame(targetGameId);
    if (targetGameId === gameId2) return;
    characters.forEach(characterName => {
      if (!ownDefaults.has(characterName)) {
        foreignDefaults.add(characterName);
      }
    });
  });
  return foreignDefaults;
}
function shouldHideForeignDefaultCharacterFolder(charDir, characterName, gameId2 = gamesSettings.getActiveGameScopeId(), foreignDefaults = getForeignDefaultCharacters(gameId2)) {
  if (!foreignDefaults.has(characterName)) return false;
  if (!fs.existsSync(charDir)) return false;
  try {
    const entries = fs.readdirSync(charDir, {
      withFileTypes: true
    });
    const hasNestedFolders = entries.some(entry => entry.isDirectory());
    if (hasNestedFolders) return false;
    const hasInfoJson = entries.some(entry => entry.isFile() && /^info\.json$/i.test(entry.name));
    if (hasInfoJson) return false;
    return true;
  } catch (_) {
    return false;
  }
}
function ensureDefaultCharacterFolders(modsPath, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const library = libraryOf(gameId2);
  library.assertUsable(modsPath);
  if (!modsPath) return {
    createdCount: 0,
    copiedCoverCount: 0
  };
  fs.mkdirSync(modsPath, { recursive: true });
  const existingEntries = listCharacterDirectories(modsPath, gameId2);
  const existingByKey = new Map();
  existingEntries.forEach(entry => {
    charactersCatalog.getCharacterAliasCandidates(entry.displayName, gameId2, entry).forEach(alias => {
      existingByKey.set(charactersCatalog.normalizeCharacterFolderKey(alias), entry);
    });
    existingByKey.set(charactersCatalog.normalizeCharacterFolderKey(entry.diskName), entry);
  });
  let createdCount = 0;
  let copiedCoverCount = 0;
  charactersCatalog.getDefaultCharactersForGame(gameId2).forEach(charName => {
    if (charactersHidden.isCharacterHidden(charName, gameId2)) return;
    if (library.skipsDefault(modsPath, charName)) return;
    const existingEntry = existingByKey.get(charactersCatalog.normalizeCharacterFolderKey(charName));
    const charDir = existingEntry?.characterRootPath || library.newRoot(modsPath, charName);
    if (!fs.existsSync(charDir)) {
      fs.mkdirSync(charDir, {
        recursive: true
      });
      createdCount += 1;
    }
  });
  return {
    createdCount,
    copiedCoverCount
  };
}
function buildLegacyImportResponse(modsPath, gameId2 = gamesSettings.getActiveGameScopeId()) {
  return charactersOrganization.buildImportPreview(charactersOrganization.scanImportCandidates(modsPath, gameId2), modsPath);
}
async function buildCharacterRefreshResponse(modsPath, gameId = gamesSettings.getActiveGameScopeId()) {
  const { characters } = await readCharacterList(modsPath, gameId);
  const hiddenCount = charactersHidden.hiddenCharacters.list(gameId).length;
  const { overview } = libraryOf(gameId);
  if (!overview) return { characters, hiddenCount };
  const { tabs, sorted, placeOf } = overview(modsPath, charactersCatalog.getDefaultCharactersForGame(gameId), characters.map(row => row.name));
  return {
    // Sorting a library removes the empty folders that stood for a tab. Until then they are left out here.
    characters: sorted ? characters : characters.map(row => ({ ...row, ...placeOf(row.name), loose: shelves.isLoose(row.name) })).filter(row => !row.loose || row.modCount),
    library: { tabs, sorted }, hiddenCount
  };
}
async function readCharacterList(modsPath, gameId, overlay = false) {
  // A refresh always lists disk state.
  CHARACTER_DIRECTORY_STATS_CACHE.clear();
  const { entries, listings } = await readCharacterInventory(modsPath, gameId);
  const cover = await charactersImages.createCoverLookup(gameId, listings);
  const visible = sortCharacterEntries(modLoaders.withCounts(entries, gameId), gameId)
    .filter(entry => !charactersHidden.isCharacterHidden(entry.displayName, gameId));
  const parts = listings && await libraryOf(gameId).partCounts?.(modsPath, listings);
  const characters = await mapBatches(visible, async entry => {
    const name = entry.displayName;
    const searchTerms = charactersCatalog.getCharacterAliasCandidates(name, gameId, entry);
    const basic = { name, modCount: entry.modCount, enabledCount: entry.enabledCount, coverUrl: await cover(entry, searchTerms) };
    if (parts) Object.assign(basic, parts(entry, searchTerms));
    if (overlay) return { ...basic, searchText: searchTerms.join(" ") };
    return {
      ...basic,
      ...(entry.loaders ? { loaders: entry.loaders } : {}),
      ...(entry.tab ? { tab: entry.tab, kind: entry.kind, loose: shelves.isLoose(entry.diskName) } : {}),
      skinCount: charactersSkins.getCharacterOfficialSkinCount(name, gameId),
      searchTerms
    };
  });
  return { characters, entries };
}
function buildCharacterOrganizePreview(modsPath, gameId2 = gamesSettings.getActiveGameScopeId()) {
  return {
    legacyImport: charactersOrganization.previewOrganization(modsPath, gameId2),
    looseRootFolders: charactersCleanup.scanLooseRootModFolders(modsPath, gameId2),
    misplacedModFolders: charactersCleanup.scanMisplacedModFolders(modsPath, gameId2)
  };
}
Object.assign(module.exports, {
  CHARACTER_DIRECTORY_STATS_CACHE
});
