"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const electron = require("electron");
const path = require("path");
const fs = require("fs");
const {
  applyDisablePlan
} = require("../characters/hidden-store.cjs");
const charactersCatalog = require("../characters/catalog.cjs");
const charactersDirectories = require("../characters/directories.cjs");
const charactersHidden = require("../characters/hidden.cjs");
const charactersImages = require("../characters/images.cjs");
const charactersOrganization = require("../characters/organization.cjs");
const charactersSkins = require("../characters/skins.cjs");
const shelves = require("../characters/shelves.cjs");
const { moveItem } = require("../characters/item-moves.cjs");
const configStore = require("../config/store.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopNotifications = require("../desktop/notifications.cjs");
const gamesSettings = require("../games/settings.cjs");
const modsConflicts = require("../mods/conflicts.cjs");
const modsHotkeys = require("../mods/hotkeys.cjs");
const overlayWindow = require("../overlay/window.cjs");
const persistService = require("../persist/service.cjs");
const persistTracking = require("../persist/tracking.cjs");
const systemFiles = require("../system/files.cjs");
const systemPaths = require("../system/paths.cjs");
// Only paths from the current subject listing can supply a cover. Sending all
// the library's PNGs with the index would block the window on every refresh.
let subjectLibrary = "";
const subjectFolders = new Map();
async function readSubjectCover(modsPath, id, key, storyId) {
  const folder = subjectLibrary === modsPath && subjectFolders.get(id);
  const dir = folder?.directory;
  if (!dir) return null;
  require("../games/arknights/files.cjs").assertNoLinks(dir);
  const subject = folder.subjects.find(item => item.key === key);
  if (subject && (subject.category === "cg" || subject.category === "interface")) {
    const art = require("../games/arknights/art-cover.cjs");
    const images = storyId && stories.snapshot().index?.albums[key];
    const file = await require("../games/arknights/appearance.cjs").previewTask("cover", { dir, key, storyId, images });
    if (file) return art.thumbnail(file);
  }
  // Only viewport requests reach this point. Reuse the validated index
  // instead of enumerating the NPC folder or sweeping the whole library.
  const slash = id.indexOf("/");
  require("../games/arknights/service.cjs").requestCardPreview?.({
    path: dir, characterName: id.slice(0, slash), modName: id.slice(slash + 1)
  });
  return require("../mods/preview-gallery.cjs").cardUrl(dir);
}

const storyIndex = require("../games/arknights/story-index.cjs");
const stories = storyIndex.createStoryIndex({
  cacheDir: () => path.join(require("../mods/store.cjs").directory(), "cache", "arknights"),
  paths: () => require("../games/arknights/service.cjs").paths(),
  tools: () => require("../games/arknights/service.cjs").toolsStamp?.() || "",
  runWorker: request => require("../games/arknights/service.cjs").runWorker(request)
});

async function readArknightsSubjects(modsPath, onlyCharacter, storyRefs, overview) {
  const service = require("../games/arknights/service.cjs");
  await service.ready();
  // The script index is independent of the library. Start both reads together.
  if (overview) void stories.read();
  const ready = storyRefs ? stories.read() : null;
  const entries = [];
  let found = onlyCharacter
    ? { entries: [charactersDirectories.resolveCharacterEntry(onlyCharacter, "arknights", false)].filter(Boolean), listings: new Map() }
    : await charactersDirectories.readCharacterInventory(modsPath, "arknights");
  // Folders renamed, moved or added in Explorer are recognised before the library is shown.
  if (!onlyCharacter && await service.tend(found)) found = await charactersDirectories.readCharacterInventory(modsPath, "arknights");
  const { entries: characters, listings } = found;
  for (const character of characters) {
    const characterName = character.displayName;
    if (charactersHidden.isCharacterHidden(characterName, "arknights")) continue;
    if (onlyCharacter) require("../games/arknights/files.cjs").assertNoLinks(character.characterRootPath);
    const hasOperator = !/^char_\d+_/i.test(characterName) && charactersCatalog.getCharacterAliasCandidates(characterName, "arknights", character)
      .some(alias => /^char_\d+_[a-z0-9]+$/i.test(alias));
    for (const mod of listings.get(character.characterRootPath) || charactersDirectories.modFolders(character.characterRootPath, "arknights"))
      if (mod.isDirectory()) entries.push({ directory: mod.path, characterName, hasOperator, modName: mod.modName, enabled: mod.enabled });
  }
  const scan = await require("../games/arknights/appearance.cjs").inspectLibrarySubjects(entries, {
    library: onlyCharacter ? null : modsPath, fast: overview,
  });
  const mods = scan.result || scan;
  if (!onlyCharacter || subjectLibrary !== modsPath) subjectFolders.clear();
  else for (const id of subjectFolders.keys()) if (id.startsWith((characters[0]?.displayName || onlyCharacter) + "/")) subjectFolders.delete(id);
  subjectLibrary = modsPath;
  const dirs = new Map(entries.map(entry => [entry.characterName + "/" + entry.modName, entry.directory]));
  for (const mod of mods) {
    const id = mod.characterName + "/" + mod.modName;
    const dir = dirs.get(id);
    subjectFolders.set(id, { directory: dir, bundles: mod.bundles, subjects: mod.subjects });
  }
  const loaded = ready && await ready;
  const snapshot = stories.snapshot();
  const index = loaded || snapshot.index;
  const rows = mods.map(mod => {
    const refs = index && storyIndex.subjectRefs(index, mod);
    const subjects = refs ? mod.subjects.map(item => ({ ...item, ...refs[item.key] })) : mod.subjects;
    return { ...mod, subjects, bundles: mod.bundles.map(storyIndex.listedBundle) };
  });
  return {
    mods: rows, storyVersion: snapshot.key,
    ...(scan.stats ? { cache: scan.stats } : {}),
    ...(overview && index ? { catalogue: { stories: index.stories, refs: index.refs, albums: index.albums, names: index.names || {} } } : {}),
    ...(storyRefs ? { stories: index.stories, titles: index.titles } : {}),
  };
}
async function readCurrentCharacters(options) {
  try {
    const gameId2 = gamesSettings.getActiveGameScopeId();
    const status = gamesSettings.getModsPathStatus({ gameId: gameId2 });
    if (!status.ok) return {
      success: false,
      error: status.error,
      code: status.code
    };
    if (gameId2 === "arknights" && options?.arknightsSubjects === true) {
      if (options.storyTitles === true) {
        const index = await stories.read();
        return { success: true, ...storyIndex.catalogue(index, subjectLibrary === status.modsPath ? subjectFolders : []) };
      }
      if (typeof options.cover === "string") return { success: true, url: await readSubjectCover(status.modsPath, options.cover, options.coverKey, options.storyId) };
      // Only names from the game's own list leave this process, never a path.
      if (typeof options.gameBundles === "string") {
        const { gamePath } = require("../games/arknights/service.cjs").paths();
        const bundles = await require("../games/arknights/appearance.cjs").previewTask("listing", { gamePath, prefix: options.gameBundles });
        return { success: true, bundles };
      }
      return { success: true, ...await readArknightsSubjects(status.modsPath, options.characterName, options.storyRefs === true, options.overview === true && !options.characterName) };
    }
    if (gameId2 === "arknights") await require("../games/arknights/service.cjs").ready();
    try {
      await require("../characters/libraries.cjs").open(status.modsPath, gameId2);
    } catch (error) {
      coreLogger.logger.warn("The library could not be prepared:", error.message);
    }
    return {
      success: true,
      ...await charactersDirectories.buildCharacterRefreshResponse(status.modsPath, gameId2)
    };
  } catch (error) {
    return {
      success: false,
      error: error.message
    };
  }
}
function buildCharacterDisablePlan(characterName, gameId) {
  const canonical = charactersCatalog.getCharacterMappingEntry(characterName, gameId)?.displayName || characterName;
  if (gameId === "arknights") {
    const root = charactersDirectories.resolveCharacterPath(canonical, gameId);
    return root ? charactersDirectories.modFolders(root, gameId).filter(version => version.enabled)
      .map(({ path: from }) => ({ from, to: path.join(path.dirname(from), "DISABLED_" + path.basename(from)), pak: false })) : [];
  }
  const aliases = new Set(charactersCatalog.getCharacterAliasCandidates(canonical, gameId).map(charactersCatalog.normalizeCharacterFolderKey));
  const plan = [];
  const seen = new Set();
  const scanRoot = root => {
    if (!root || !fs.existsSync(root)) return;
    if (fs.lstatSync(root).isSymbolicLink()) throw new Error(i18n.t("backend.hiddenCharacters.linkedDirectory", {
      root
    }));
    for (const entry of shelves.items(root)) {
      if (!aliases.has(charactersCatalog.normalizeCharacterFolderKey(entry.name))) continue;
      const charPath = entry.root;
      for (const mod of fs.readdirSync(charPath, {
        withFileTypes: true
      })) {
        if (/^DISABLED_/i.test(mod.name)) continue;
        if (mod.isSymbolicLink()) throw new Error(i18n.t("backend.ipc.characters.linkedMod", {
          name: mod.name
        }));
        if (!mod.isDirectory()) continue;
        const from = path.join(charPath, mod.name);
        const key = path.resolve(from).toLowerCase();
        if (seen.has(key)) continue;
        seen.add(key);
        const to = path.join(charPath, `DISABLED_${mod.name}`);
        plan.push({
          from,
          to
        });
      }
    }
  };
  const modsPath = gamesSettings.getModsPath(gameId);
  if (modsPath) {
    scanRoot(modsPath);
    for (const container of charactersOrganization.LEGACY_CHARACTER_CONTAINER_NAMES) scanRoot(path.join(modsPath, container));
  }
  return plan;
}
// The tab, and the kind below it, a request names; null for none. Both become folder names.
function placeFrom(place) {
  if (!place || typeof place !== "object" || !place.tab) return null;
  const safe = value => charactersSkins.assertSafeAppearancePathSegment(value, i18n.t("characters.categories.choose"));
  return { tab: safe(place.tab), kind: place.kind ? safe(place.kind) : null };
}
function registerIpc() {
  electron.ipcMain.handle("character:refresh", async (_, options) => {
    if (options?.arknightsSubjects === true) return readCurrentCharacters(options);
    modsHotkeys.invalidateHotkeysForGame();
    return readCurrentCharacters();
  });
  electron.ipcMain.handle("character:context-menu", require("../characters/context-menu.cjs").showCharacterContextMenu);
  electron.ipcMain.handle("character:list-hidden", async (_, requestedGameId) => {
    try {
      const gameId = gamesSettings.getSettingsGame(requestedGameId)?.id;
      if (!gameId) throw new Error(i18n.t("backend.ipc.characters.gameMissing"));
      return {
        success: true,
        gameId,
        characters: charactersHidden.hiddenCharacters.list(gameId).map(name => ({
          name,
          coverUrl: charactersImages.getCharacterCoverUrl(name, gameId)
        }))
      };
    } catch (error) {
      return {
        success: false,
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("character:set-hidden", async (_, {
    characterName,
    hidden,
    gameId: requestedGameId
  } = {}) => {
    try {
      const gameId = gamesSettings.getSettingsGame(requestedGameId)?.id;
      if (!gameId) throw new Error(i18n.t("backend.ipc.characters.gameMissing"));
      if (typeof hidden !== "boolean") throw new Error(i18n.t("backend.ipc.characters.invalidHiddenState"));
      characterName = charactersSkins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
      characterName = charactersCatalog.getCharacterMappingEntry(characterName, gameId)?.displayName || characterName;
      const plan = hidden ? buildCharacterDisablePlan(characterName, gameId) : [];
      if (plan.length && persistTracking.isPersistBridgeEnabled(gameId)) await persistService.prepare(gameId, { publish: false });
      const disabledCount = applyDisablePlan(plan, () => charactersHidden.hiddenCharacters.set(gameId, characterName, hidden), systemFiles.moveDirectoryWithFallback);
      if (disabledCount && persistTracking.isPersistBridgeEnabled(gameId)) await persistService.prepare(gameId);
      modsConflicts.clearConflictCache(characterName, gameId);
      desktopNotifications.notifyCharacterListChanged(characterName, {
        gameId,
        reason: hidden ? "character-hidden" : "character-restored",
        resourcesChanged: disabledCount > 0
      });
      if (hidden && gameId === gamesSettings.getActiveGameScopeId()) overlayWindow.hideSideWindow();
      return {
        success: true,
        gameId,
        hidden,
        disabledCount
      };
    } catch (error) {
      return {
        success: false,
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("get-characters", readCurrentCharacters);
  electron.ipcMain.handle("character:update-catalog", async (_, requestedGameId) => {
    const gameId = requestedGameId || gamesSettings.getActiveGameScopeId();
    modsHotkeys.invalidateHotkeysForGame(gameId);
    const result = await charactersCatalog.characterCatalogService.refresh(gameId, true);
    const skins = await charactersSkins.characterSkinCatalogService.refresh(gameId, charactersSkins.readBundledCharacterSkinCatalog(gameId), charactersCatalog.getCharacterConfigForGame(gameId));
    const messages = [];
    if (result.success) messages.push(i18n.t("backend.ipc.characters.catalogUpdated"));else messages.push(result.error);
    if (skins.success) messages.push(i18n.t("backend.ipc.characters.appearancesUpdated", {
      added: skins.added,
      count: skins.count
    }));else messages.push(skins.error);
    if (!result.success && !skins.success) return {
      success: false,
      gameId,
      error: messages.join("；"),
      skins
    };
    try {
      const modsPath = gamesSettings.getModsPath(gameId);
      const added = result.success && modsPath && fs.existsSync(modsPath) ? charactersDirectories.ensureDefaultCharacterFolders(modsPath, gameId).createdCount : 0;
      desktopNotifications.notifyCharacterListChanged("__all__", {
        gameId,
        reason: "character-catalog-updated"
      });
      return {
        ...result,
        success: true,
        gameId,
        added,
        skins,
        message: messages.join("；")
      };
    } catch (error) {
      return {
        success: false,
        gameId,
        error: i18n.t("backend.ipc.characters.defaultFoldersFailed", {
          reason: error.message
        })
      };
    }
  });
  electron.ipcMain.handle("character:organize-preview", async () => {
    try {
      const gameId2 = gamesSettings.getActiveGameScopeId();
      const status = gamesSettings.getModsPathStatus({ gameId: gameId2 });
      if (!status.ok) return {
        success: false,
        error: status.error,
        code: status.code
      };
      return {
        success: true,
        ...charactersDirectories.buildCharacterOrganizePreview(status.modsPath, gameId2)
      };
    } catch (error) {
      return {
        success: false,
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("dev:list-local-mods", async (_, {
    characters
  } = {}) => {
    try {
      const modsPathStatus = gamesSettings.getModsPathStatus();
      if (!modsPathStatus.ok) return {
        success: false,
        error: modsPathStatus.error
      };
      const {
        modsPath
      } = modsPathStatus;
      const charFilter = characters && characters.length > 0 ? new Set(characters) : null;
      const result = [];
      for (const charDir of shelves.items(modsPath).filter(d => !charFilter || charFilter.has(d.name))) {
        const charPath = charDir.root;
        const modDirs = fs.readdirSync(charPath, {
          withFileTypes: true
        }).filter(d => d.isDirectory());
        for (const modDir of modDirs) {
          const cleanName = modDir.name.replace(/^DISABLED_/, "");
          const idFile = path.join(charPath, modDir.name, ".qaqmod_id");
          let modId = null;
          try {
            modId = parseInt(fs.readFileSync(idFile, "utf-8").trim()) || null;
          } catch (_2) {}
          result.push({
            char: charDir.name,
            modName: cleanName,
            folderName: modDir.name,
            modId
          });
        }
      }
      return {
        success: true,
        mods: result
      };
    } catch (e) {
      return {
        success: false,
        error: e.message
      };
    }
  });
  electron.ipcMain.handle("get-default-characters", async (_, {
    gameId: gameId2
  } = {}) => {
    try {
      const targetGameId = gameId2 || gamesSettings.getActiveGameScopeId();
      const characters = charactersCatalog.getDefaultCharactersForGame(targetGameId);
      const characterDetails = characters.map(name => ({
        name,
        coverUrl: charactersImages.getCharacterCoverUrl(name, targetGameId),
        aliases: charactersCatalog.getCharacterAliasCandidates(name, targetGameId).filter(alias => alias && alias !== name)
      }));
      return {
        success: true,
        characters,
        characterDetails
      };
    } catch (error) {
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("save-character-order", async (_, characterOrder) => {
    try {
      gamesSettings.setScopedCharacterOrder(characterOrder);
      return {
        success: true
      };
    } catch (error) {
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("save-mod-order", async (_, {
    characterName,
    modOrder
  }) => {
    try {
      if (!configStore.currentConfig.modOrders) {
        configStore.currentConfig.modOrders = {};
      }
      const canonicalCharacterName = charactersDirectories.getCanonicalCharacterConfigKey(characterName);
      configStore.currentConfig.modOrders[canonicalCharacterName] = modOrder;
      configStore.saveConfig(configStore.currentConfig);
      return {
        success: true
      };
    } catch (error) {
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("add-character", async (_, {
    name,
    coverImagePath,
    place
  }) => {
    try {
      const gameId2 = gamesSettings.getActiveGameScopeId();
      name = charactersSkins.assertSafeAppearancePathSegment(name, i18n.t("backend.validation.characterName"));
      const modsPathStatus = gamesSettings.getModsPathStatus({
        gameId: gameId2
      });
      if (!modsPathStatus.ok) return {
        error: modsPathStatus.error,
        code: modsPathStatus.code
      };
      const charPath = shelves.newRoot(modsPathStatus.modsPath, name, placeFrom(place));
      if (!systemPaths.isPathInsideDirectory(charPath, modsPathStatus.modsPath)) {
        return {
          error: i18n.t("backend.characters.directories.invalidCharacterPath")
        };
      }
      if (charactersDirectories.resolveCharacterEntry(name, gameId2) || fs.existsSync(charPath)) {
        return {
          error: i18n.t("backend.ipc.characters.characterAlreadyExists")
        };
      }
      fs.mkdirSync(charPath, {
        recursive: true
      });
      if (coverImagePath) {
        const imageDir = charactersImages.getScopedCharacterImagesDir(name, gameId2);
        fs.mkdirSync(imageDir, { recursive: true });
        if (coverImagePath.startsWith("data:")) {
          const matches = coverImagePath.match(/^data:([A-Za-z-+\/]+);base64,(.+)$/);
          if (matches && matches.length === 3) {
            const type = matches[1];
            const buffer = Buffer.from(matches[2], "base64");
            let ext = ".png";
            if (type === "image/jpeg") ext = ".jpg";else if (type === "image/gif") ext = ".gif";
            const targetCover = path.join(imageDir, `_cover${ext}`);
            fs.writeFileSync(targetCover, buffer);
          }
        } else {
          const ext = path.extname(coverImagePath);
          const targetCover = path.join(imageDir, `_cover${ext}`);
          fs.copyFileSync(coverImagePath, targetCover);
        }
      }
      modsConflicts.clearConflictCache(name, gameId2);
      desktopNotifications.notifyCharacterListChanged(name, {
        reason: "character-created"
      });
      return {
        success: true
      };
    } catch (error) {
      console.error("add-character error:", error);
      return {
        error: error.message
      };
    }
  });
  // Puts an item under another tab or kind.
  electron.ipcMain.handle("character:set-place", async (_, { characterName, place } = {}) => {
    try {
      const gameId = gamesSettings.getActiveGameScopeId(), status = gamesSettings.getModsPathStatus({ gameId });
      if (!status.ok) throw new Error(status.error);
      const target = placeFrom(place), root = charactersDirectories.resolveCharacterPath(characterName, gameId);
      if (!target || !root || gameId === "arknights" || !shelves.isShelved(status.modsPath)) throw new Error(i18n.t("backend.ipc.characters.characterNotFound"));
      const to = path.join(shelves.directoryOf(status.modsPath, target), path.basename(root));
      if (path.resolve(to).toLowerCase() !== path.resolve(root).toLowerCase()) moveItem(gameId, status.modsPath, root, to);
      modsConflicts.clearConflictCache("__all__", gameId);
      desktopNotifications.notifyCharacterListChanged(characterName, { reason: "character-moved" });
      return { success: true };
    } catch (error) {
      return { success: false, error: error.code === "EEXIST" ? i18n.t("backend.ipc.characters.characterAlreadyExists") : error.message };
    }
  });
  electron.ipcMain.handle("delete-character", async (_, characterName) => {
    try {
      const gameId2 = gamesSettings.getActiveGameScopeId();
      characterName = charactersSkins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
      const modsPathStatus = gamesSettings.getModsPathStatus({
        gameId: gameId2
      });
      if (!modsPathStatus.ok) {
        return {
          error: modsPathStatus.error,
          code: modsPathStatus.code
        };
      }
      const characterPaths = [charactersDirectories.resolveCharacterPath(characterName, gameId2)].filter(Boolean);
      if (characterPaths.length === 0) {
        return {
          error: i18n.t("backend.ipc.characters.characterNotFound")
        };
      }
      for (const targetPath of characterPaths) {
        await systemFiles.movePathToRecycleBin(targetPath, "delete character");
      }
      const scopedCharacterOrder = gamesSettings.getScopedCharacterOrder();
      if (scopedCharacterOrder.includes(characterName)) {
        gamesSettings.setScopedCharacterOrder(scopedCharacterOrder.filter(name => name !== characterName));
      }
      if (configStore.currentConfig.pinnedMods) {
        const {
          key,
          value
        } = charactersDirectories.getCharacterConfigStoreValue(configStore.currentConfig.pinnedMods, characterName, [], gameId2);
        if (Array.isArray(value) && value.length > 0) {
          delete configStore.currentConfig.pinnedMods[key];
          configStore.saveConfig(configStore.currentConfig);
        }
      }
      if (charactersSkins.getCustomAppearanceSections(characterName, gameId2).length > 0) {
        charactersSkins.setCustomAppearanceSections(characterName, [], gameId2);
      }
      charactersSkins.deletePersistedCharacterSkinCatalogIdentity(characterName, gameId2);
      const scopedCharacterImagesDir = charactersImages.getScopedCharacterImagesDir(characterName, gameId2);
      if (fs.existsSync(scopedCharacterImagesDir)) {
        try {
          await systemFiles.movePathToRecycleBin(scopedCharacterImagesDir, "delete character appearance covers");
        } catch (error) {
          coreLogger.logger.warn(`Failed to recycle character appearance covers for ${characterName}: ${error?.message || error}`);
        }
      }
      configStore.saveConfig(configStore.currentConfig);
      modsConflicts.clearConflictCache(characterName, gameId2);
      desktopNotifications.notifyCharacterListChanged(characterName, {
        reason: "character-deleted"
      });
      coreLogger.logger.info(`Deleted character to Recycle Bin: ${characterName}`);
      return {
        success: true,
        recycled: true,
        recycledCount: characterPaths.length
      };
    } catch (error) {
      console.error("delete-character error:", error);
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("rename-character", async (_, {
    oldName,
    newName
  }) => {
    try {
      if (!newName || !newName.trim()) return {
        error: i18n.t("backend.ipc.characters.nameEmpty")
      };
      const gameId2 = gamesSettings.getActiveGameScopeId();
      oldName = charactersSkins.assertSafeAppearancePathSegment(oldName, i18n.t("backend.validation.oldCharacterName"));
      const trimmed = charactersSkins.assertSafeAppearancePathSegment(newName, i18n.t("backend.validation.newCharacterName"));
      if (trimmed === oldName) return {
        success: true
      };
      const previousCatalogEntry = charactersSkins.getCharacterSkinCatalogEntry(oldName, gameId2);
      const previousCatalogIdentity = charactersSkins.getPersistedCharacterSkinCatalogIdentity(oldName, gameId2) || previousCatalogEntry?.nameZh || previousCatalogEntry?.nameEn || previousCatalogEntry?.characterId || "";
      const resolvedEntry = charactersDirectories.resolveCharacterEntry(oldName, gameId2);
      const mappingEntry = charactersCatalog.getCharacterMappingEntry(oldName, gameId2);
      if (gameId2 === "wuthering-waves" && resolvedEntry?.diskName && mappingEntry) {
        return {
          error: i18n.t("backend.ipc.characters.wuwaMappedCharacterRenameUnsupported")
        };
      }
      const modsPathStatus = gamesSettings.getModsPathStatus({
        gameId: gameId2
      });
      if (!modsPathStatus.ok) {
        return {
          error: modsPathStatus.error,
          code: modsPathStatus.code
        };
      }
      const {
        modsPath
      } = modsPathStatus;
      // An item stays under its tab.
      const oldPath = charactersDirectories.resolveCharacterPath(oldName, gameId2);
      const renamePairs = [{
        oldPath,
        newPath: path.join(gameId2 === "arknights" ? require("../games/arknights/layout.cjs").operatorBase(modsPath) : path.dirname(oldPath || path.join(modsPath, oldName)), trimmed)
      }].filter(pair => pair.oldPath && fs.existsSync(pair.oldPath));
      if (renamePairs.length === 0) return {
        error: i18n.t("backend.ipc.characters.characterMissing")
      };
      const conflictingPair = renamePairs.find(pair => fs.existsSync(pair.newPath) || gameId2 !== "arknights" && shelves.rootOf(modsPath, trimmed));
      if (conflictingPair) return {
        error: i18n.t("backend.ipc.characters.namedCharacterAlreadyExists", {
          trimmed
        })
      };
      const characterSectionStore = charactersSkins.getCharacterSectionGameStore(gameId2);
      const oldCharacterSectionEntry = charactersDirectories.getCharacterStoreEntry(characterSectionStore, oldName, gameId2);
      const renamedPairs = [];
      try {
        for (const pair of renamePairs) {
          moveItem(gameId2, modsPath, pair.oldPath, pair.newPath);
          renamedPairs.push(pair);
        }
      } catch (error) {
        for (const pair of renamedPairs.reverse()) {
          try {
            if (fs.existsSync(pair.newPath) && !fs.existsSync(pair.oldPath)) moveItem(gameId2, modsPath, pair.newPath, pair.oldPath);
          } catch (rollbackError) {
            coreLogger.logger.warn(`Failed to rollback character rename ${pair.newPath}: ${rollbackError?.message || rollbackError}`);
          }
        }
        throw error;
      }
      const scopedCharacterOrder = gamesSettings.getScopedCharacterOrder();
      if (scopedCharacterOrder.length > 0) {
        if (!configStore.currentConfig.characterOrdersByGame || typeof configStore.currentConfig.characterOrdersByGame !== "object") {
          configStore.currentConfig.characterOrdersByGame = {};
        }
        configStore.currentConfig.characterOrdersByGame[gameId2] = scopedCharacterOrder.map(c => c === oldName ? trimmed : c);
        if (gameId2 === "endfield") {
          configStore.currentConfig.characterOrder = configStore.currentConfig.characterOrdersByGame[gameId2];
        }
      }
      if (configStore.currentConfig.modOrders) {
        const oldModOrder = charactersDirectories.getCharacterConfigStoreValue(configStore.currentConfig.modOrders, oldName, [], gameId2).value;
        if (Array.isArray(oldModOrder) && oldModOrder.length > 0) {
          configStore.currentConfig.modOrders[trimmed] = oldModOrder;
          const oldModOrderEntry = charactersDirectories.getCharacterStoreEntry(configStore.currentConfig.modOrders, oldName, gameId2);
          delete configStore.currentConfig.modOrders[oldModOrderEntry.key];
        }
      }
      if (configStore.currentConfig.pinnedMods) {
        const oldPinnedMods = charactersDirectories.getCharacterConfigStoreValue(configStore.currentConfig.pinnedMods, oldName, [], gameId2).value;
        if (Array.isArray(oldPinnedMods) && oldPinnedMods.length > 0) {
          configStore.currentConfig.pinnedMods[trimmed] = oldPinnedMods;
          const oldPinnedEntry = charactersDirectories.getCharacterStoreEntry(configStore.currentConfig.pinnedMods, oldName, gameId2);
          delete configStore.currentConfig.pinnedMods[oldPinnedEntry.key];
        }
      }
      if (configStore.currentConfig.characterUsage) {
        const oldUsageEntry = charactersDirectories.getCharacterStoreEntry(configStore.currentConfig.characterUsage, oldName, gameId2);
        if (oldUsageEntry.value !== void 0) {
          configStore.currentConfig.characterUsage[trimmed] = oldUsageEntry.value;
          delete configStore.currentConfig.characterUsage[oldUsageEntry.key];
        }
      }
      if (Array.isArray(oldCharacterSectionEntry.value)) {
        const writableSectionStore = charactersSkins.getCharacterSectionGameStore(gameId2, {
          ensure: true
        });
        writableSectionStore[trimmed] = oldCharacterSectionEntry.value;
        if (oldCharacterSectionEntry.key && oldCharacterSectionEntry.key !== trimmed) {
          delete writableSectionStore[oldCharacterSectionEntry.key];
        }
      }
      const scopedOldImgDir = charactersImages.getScopedCharacterImagesDir(oldName, gameId2);
      const scopedNewImgDir = charactersImages.getScopedCharacterImagesDir(trimmed, gameId2);
      if (fs.existsSync(scopedOldImgDir) && !fs.existsSync(scopedNewImgDir)) {
        fs.mkdirSync(path.dirname(scopedNewImgDir), {
          recursive: true
        });
        fs.renameSync(scopedOldImgDir, scopedNewImgDir);
      }
      const legacyOldImgDir = path.join(charactersImages.IMAGES_PATH, oldName);
      const legacyNewImgDir = path.join(charactersImages.IMAGES_PATH, trimmed);
      if (fs.existsSync(legacyOldImgDir) && !fs.existsSync(legacyNewImgDir)) {
        fs.renameSync(legacyOldImgDir, legacyNewImgDir);
      }
      charactersSkins.deletePersistedCharacterSkinCatalogIdentity(oldName, gameId2);
      if (previousCatalogIdentity) {
        charactersSkins.setPersistedCharacterSkinCatalogIdentity(trimmed, previousCatalogIdentity, gameId2);
      }
      configStore.saveConfig(configStore.currentConfig);
      modsConflicts.clearConflictCache(oldName, gameId2);
      modsConflicts.clearConflictCache(trimmed, gameId2);
      desktopNotifications.notifyCharacterListChanged(trimmed, {
        reason: "character-renamed",
        previousCharacterName: oldName
      });
      console.log(`Renamed character: ${oldName} -> ${trimmed}`);
      return {
        success: true
      };
    } catch (error) {
      console.error("rename-character error:", error);
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("set-character-cover", async (_, {
    characterName,
    imagePath
  }) => {
    try {
      const charImagesPath = charactersImages.getScopedCharacterImagesDir(characterName, gamesSettings.getActiveGameScopeId());
      if (!fs.existsSync(charImagesPath)) {
        fs.mkdirSync(charImagesPath, {
          recursive: true
        });
      }
      let targetPath;
      let mimeType;
      let buffer;
      if (imagePath.startsWith("data:")) {
        const matches = imagePath.match(/^data:([A-Za-z-+\/]+);base64,(.+)$/);
        if (!matches || matches.length !== 3) {
          return {
            error: i18n.t("backend.ipc.characters.invalidDataURL")
          };
        }
        mimeType = matches[1];
        buffer = Buffer.from(matches[2], "base64");
        let ext = ".png";
        if (mimeType === "image/jpeg") ext = ".jpg";else if (mimeType === "image/gif") ext = ".gif";else if (mimeType === "image/webp") ext = ".webp";
        targetPath = path.join(charImagesPath, `_cover${ext}`);
        fs.writeFileSync(targetPath, buffer);
      } else {
        if (!fs.existsSync(imagePath)) {
          return {
            error: i18n.t("backend.ipc.characters.imageFileNotFound")
          };
        }
        const ext = path.extname(imagePath).toLowerCase();
        targetPath = path.join(charImagesPath, `_cover${ext}`);
        buffer = fs.readFileSync(imagePath);
        fs.writeFileSync(targetPath, buffer);
        mimeType = {
          ".jpg": "image/jpeg",
          ".jpeg": "image/jpeg",
          ".png": "image/png",
          ".gif": "image/gif",
          ".webp": "image/webp"
        }[ext] || "image/jpeg";
      }
      console.log(`Character cover saved: ${targetPath}`);
      const base64 = buffer.toString("base64");
      const coverUrl = `data:${mimeType};base64,${base64}`;
      if (overlayWindow.overlayWindow && !overlayWindow.overlayWindow.isDestroyed()) {
        overlayWindow.overlayWindow.webContents.send("covers-changed");
      }
      return {
        success: true,
        coverUrl
      };
    } catch (error) {
      console.error("set-character-cover error:", error);
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("get-character-cover", async (_, characterName) => {
    try {
      const coverPath = charactersImages.findCharacterCoverFilePath(characterName, gamesSettings.getActiveGameScopeId(), gamesSettings.getModsPath());
      if (coverPath && fs.existsSync(coverPath)) {
        const ext = path.extname(coverPath).toLowerCase();
        const mimeType = {
          ".jpg": "image/jpeg",
          ".jpeg": "image/jpeg",
          ".png": "image/png",
          ".gif": "image/gif",
          ".webp": "image/webp"
        }[ext] || "image/jpeg";
        const imageBuffer = fs.readFileSync(coverPath);
        const base64 = imageBuffer.toString("base64");
        const coverUrl = `data:${mimeType};base64,${base64}`;
        return {
          success: true,
          coverUrl
        };
      }
      return {
        success: true,
        coverUrl: null
      };
    } catch (error) {
      console.error("get-character-cover error:", error);
      return {
        error: error.message
      };
    }
  });
}
module.exports = {
  registerIpc,
  // The game's stories, pictures and names, read from its files once per version.
  storyCatalogue: () => stories.read()
};
