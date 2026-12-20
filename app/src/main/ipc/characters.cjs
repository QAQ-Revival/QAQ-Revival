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
const configStore = require("../config/store.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopNotifications = require("../desktop/notifications.cjs");
const gamesNevernessLoader = require("../games/neverness/loader.cjs");
const gamesSettings = require("../games/settings.cjs");
const modsConflicts = require("../mods/conflicts.cjs");
const modsHotkeys = require("../mods/hotkeys.cjs");
const modsNevernessPaks = require("../games/neverness/paks.cjs");
const overlayWindow = require("../overlay/window.cjs");
const persistService = require("../persist/service.cjs");
const persistTracking = require("../persist/tracking.cjs");
const systemFiles = require("../system/files.cjs");
const systemPaths = require("../system/paths.cjs");
function readCharacterDirectoryStatus(gameId2) {
  if (!gamesNevernessLoader.isNevernessDx12Mode(gameId2)) return gamesSettings.getModsPathStatus();
  const modsPath = gamesNevernessLoader.getNevernessDx12Paths(gameId2).pakModsDir;
  if (!modsPath) return {
    ok: false,
    code: "MODS_PATH_NOT_SET",
    error: i18n.t("backend.ipc.characters.nevernessDirectoryMissing")
  };
  // An absent Pak directory is an empty list, not a reason to create folders.
  return {
    ok: true,
    modsPath
  };
}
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

// A part-exclusive switch may turn off another shared story resource. Use
// the same binding and byte comparison as selection.cjs, restricted to the
// character it can actually displace. Pending choices are not live changes.
async function displacedArknightsMods(modsPath, characterName, modName) {
  const files = require("../games/arknights/files.cjs");
  require("../games/arknights/service.cjs").validateLibrary(modsPath);
  const character = charactersDirectories.resolveCharacterEntry(characterName, "arknights");
  if (!character || charactersHidden.isCharacterHidden(character.displayName, "arknights")) return [];
  const root = character.characterRootPath;
  if (!files.inside(root, modsPath)) throw Error(i18n.t("arknights.errors.invalidPath"));
  files.assertNoLinks(root);
  const entries = [];
  let target;
  for (const child of fs.readdirSync(root, { withFileTypes: true })) {
    if (!child.isDirectory() || child.name.startsWith(".")) continue;
    const name = child.name.replace(files.DISABLED, "");
    const entry = { name, path: path.join(root, child.name) };
    if (name === modName) {
      if (!target || name === child.name) target = entry;
    } else if (name === child.name) entries.push(entry);
  }
  if (!target) throw Error(i18n.t("arknights.errors.modMissing"));
  const conflicts = await require("../games/arknights/appearance.cjs").inspectResourceConflicts([...entries, target]);
  const others = new Set(conflicts.filter(item => item.mods.includes(modName)).flatMap(item => item.mods));
  return entries.filter(entry => others.has(entry.name)).map(entry => entry.name);
}

async function readArknightsSubjects(modsPath, onlyCharacter, storyRefs, overview) {
  require("../games/arknights/service.cjs").validateLibrary(modsPath);
  // The script index is independent of the library. Start both reads together.
  if (overview) void stories.read();
  const ready = storyRefs ? stories.read() : null;
  const entries = [];
  const { entries: characters, listings } = onlyCharacter
    ? { entries: [charactersDirectories.resolveCharacterEntry(onlyCharacter, "arknights", false)].filter(Boolean), listings: new Map() }
    : await charactersDirectories.readCharacterInventory(modsPath, "arknights");
  for (const character of characters) {
    const characterName = character.displayName;
    if (charactersHidden.isCharacterHidden(characterName, "arknights")) continue;
    if (onlyCharacter) require("../games/arknights/files.cjs").assertNoLinks(character.characterRootPath);
    const hasOperator = !/^char_\d+_/i.test(characterName) && charactersCatalog.getCharacterAliasCandidates(characterName, "arknights", character)
      .some(alias => /^char_\d+_[a-z0-9]+$/i.test(alias));
    const children = listings.get(character.characterRootPath) || await fs.promises.readdir(character.characterRootPath, { withFileTypes: true });
    for (const mod of children) {
      if (!mod.isDirectory() || mod.name.startsWith(".")) continue;
      entries.push({
        directory: path.join(character.characterRootPath, mod.name),
        characterName, hasOperator,
        modName: mod.name.replace(/^DISABLED?_/i, ""),
        enabled: !/^DISABLED?_/i.test(mod.name)
      });
    }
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
    if (mod.subjects.length === 1 && mod.subjects[0].category === "cg") {
      const origin = require("../games/arknights/split.cjs").collectionName(dir, mod.subjects[0].key);
      if (origin) mod.collectionName = origin;
    }
    if (Object.hasOwn(mod, "bundleKeys")) continue;
    mod.bundleKeys = mod.bundles.length ? require("../games/arknights/bundle-selection.cjs").getSelection(dir) : null;
    const meta = require("../mods/metadata.cjs").readModMetadataFromDir(dir);
    if (typeof meta.displayName === "string" && meta.displayName.trim()) mod.displayName = meta.displayName;
    if (typeof meta.importDisplayName === "string" && meta.importDisplayName.trim()) mod.importDisplayName = meta.importDisplayName;
  }
  const conflicts = await require("../games/arknights/appearance.cjs").subjectConflicts(subjectFolders);
  const loaded = ready && await ready;
  const snapshot = stories.snapshot();
  const index = loaded || snapshot.index;
  const rows = mods.map(mod => {
    const refs = index && storyIndex.subjectRefs(index, mod);
    const subjects = refs ? mod.subjects.map(item => ({ ...item, ...refs[item.key] })) : mod.subjects;
    return { ...mod, subjects, bundles: mod.bundles.map(storyIndex.listedBundle) };
  });
  return {
    mods: rows, conflicts, storyVersion: snapshot.key,
    ...(scan.stats ? { cache: scan.stats } : {}),
    ...(overview && index ? { catalogue: { stories: index.stories, refs: index.refs, albums: index.albums, names: index.names || {} } } : {}),
    ...(storyRefs ? { stories: index.stories, titles: index.titles } : {}),
  };
}
async function readCurrentCharacters(options) {
  try {
    const gameId2 = gamesSettings.getActiveGameScopeId();
    const status = readCharacterDirectoryStatus(gameId2);
    if (!status.ok) return {
      success: false,
      error: status.error,
      code: status.code
    };
    if (gameId2 === "arknights" && options?.arknightsSubjects === true) {
      if (typeof options.displaceFor === "string") {
        const displaced = await displacedArknightsMods(status.modsPath, options.characterName, options.displaceFor);
        return { success: true, displaced };
      }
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
  const aliases = new Set(charactersCatalog.getCharacterAliasCandidates(canonical, gameId).map(charactersCatalog.normalizeCharacterFolderKey));
  const plan = [];
  const seen = new Set();
  const scanRoot = (root, pakPaths = null) => {
    if (!root || !fs.existsSync(root)) return;
    if (fs.lstatSync(root).isSymbolicLink()) throw new Error(i18n.t("backend.hiddenCharacters.linkedDirectory", {
      root
    }));
    for (const entry of fs.readdirSync(root, {
      withFileTypes: true
    })) {
      if (!aliases.has(charactersCatalog.normalizeCharacterFolderKey(entry.name))) continue;
      if (entry.isSymbolicLink()) throw new Error(i18n.t("backend.hiddenCharacters.linkedDirectory", {
        root: entry.name
      }));
      if (!entry.isDirectory()) continue;
      const charPath = path.join(root, entry.name);
      for (const mod of fs.readdirSync(charPath, {
        withFileTypes: true
      })) {
        if (!pakPaths && /^DISABLED_/i.test(mod.name)) continue;
        if (mod.isSymbolicLink()) throw new Error(i18n.t("backend.ipc.characters.linkedMod", {
          name: mod.name
        }));
        if (!mod.isDirectory()) continue;
        const from = path.join(charPath, mod.name);
        if (pakPaths && !modsNevernessPaks.getNevernessDx12ModDirectoryInfo(from, pakPaths)) continue;
        const key = path.resolve(from).toLowerCase();
        if (seen.has(key)) continue;
        seen.add(key);
        const to = pakPaths ? path.join(modsNevernessPaks.getNevernessDx12DisabledCharacterPath(canonical, pakPaths, {
          gameId
        }), mod.name.replace(/^DISABLED_/i, "")) : path.join(charPath, `DISABLED_${mod.name}`);
        plan.push({
          from,
          to,
          pak: !!pakPaths
        });
      }
    }
  };
  const modsPath = gamesSettings.getModsPath(gameId);
  const pakPaths = gameId === gamesNevernessLoader.NEVERNESS_GAME_ID ? gamesNevernessLoader.getNevernessDx12Paths(gameId) : null;
  const pakRoots = new Set(Object.values(pakPaths?.pakModsDirs || {}).filter(Boolean).map(root => path.resolve(root).toLowerCase()));
  if (modsPath && !pakRoots.has(path.resolve(modsPath).toLowerCase())) {
    scanRoot(modsPath);
    for (const container of charactersOrganization.LEGACY_CHARACTER_CONTAINER_NAMES) scanRoot(path.join(modsPath, container));
  }
  if (pakPaths) for (const root of Object.values(pakPaths.pakModsDirs)) scanRoot(root, pakPaths);
  return plan;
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
      const modsPath = gamesNevernessLoader.isNevernessDx12Mode(gameId) ? gamesNevernessLoader.getNevernessDx12Paths(gameId).pakModsDir : gamesSettings.getModsPath(gameId);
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
      const status = readCharacterDirectoryStatus(gameId2);
      if (!status.ok) return {
        success: false,
        error: status.error,
        code: status.code
      };
      if (gamesNevernessLoader.isNevernessDx12Mode(gameId2)) {
        return {
          success: true,
          legacyImport: {
            hasCandidates: false
          },
          looseRootFolders: null,
          misplacedModFolders: null
        };
      }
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
      const charDirs = fs.readdirSync(modsPath, {
        withFileTypes: true
      }).filter(d => d.isDirectory() && (!charFilter || charFilter.has(d.name)));
      for (const charDir of charDirs) {
        const charPath = path.join(modsPath, charDir.name);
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
    coverImagePath
  }) => {
    try {
      const gameId2 = gamesSettings.getActiveGameScopeId();
      name = charactersSkins.assertSafeAppearancePathSegment(name, i18n.t("backend.validation.characterName"));
      let charPath;
      if (gamesNevernessLoader.isNevernessDx12Mode(gameId2)) {
        gamesNevernessLoader.ensureNevernessDx12GamePaths(gameId2);
        charPath = modsNevernessPaks.getNevernessDx12CharacterPath(name, {
          gameId: gameId2
        });
      } else {
        const modsPathStatus = gamesSettings.getModsPathStatus({
          gameId: gameId2
        });
        if (!modsPathStatus.ok) return {
          error: modsPathStatus.error,
          code: modsPathStatus.code
        };
        charPath = path.join(modsPathStatus.modsPath, name);
        if (!systemPaths.isPathInsideDirectory(charPath, modsPathStatus.modsPath)) {
          return {
            error: i18n.t("backend.characters.directories.invalidCharacterPath")
          };
        }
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
  electron.ipcMain.handle("delete-character", async (_, characterName) => {
    try {
      const gameId2 = gamesSettings.getActiveGameScopeId();
      characterName = charactersSkins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
      let characterPaths = [];
      if (gamesNevernessLoader.isNevernessDx12Mode(gameId2)) {
        const paths = gamesNevernessLoader.getNevernessDx12Paths(gameId2);
        characterPaths = [modsNevernessPaks.getNevernessDx12CharacterPath(characterName, {
          gameId: gameId2
        }), modsNevernessPaks.getNevernessDx12DisabledCharacterPath(characterName, paths, {
          gameId: gameId2
        })];
      } else {
        const modsPathStatus = gamesSettings.getModsPathStatus({
          gameId: gameId2
        });
        if (!modsPathStatus.ok) {
          return {
            error: modsPathStatus.error,
            code: modsPathStatus.code
          };
        }
        characterPaths = [charactersDirectories.resolveCharacterPath(characterName, gameId2) || path.join(modsPathStatus.modsPath, characterName)];
      }
      characterPaths = Array.from(new Set(characterPaths.filter(Boolean))).filter(targetPath => fs.existsSync(targetPath));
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
      let renamePairs = [];
      if (gamesNevernessLoader.isNevernessDx12Mode(gameId2)) {
        const paths = gamesNevernessLoader.getNevernessDx12Paths(gameId2);
        renamePairs = [{
          oldPath: modsNevernessPaks.getNevernessDx12CharacterPath(oldName, {
            gameId: gameId2
          }),
          newPath: modsNevernessPaks.getNevernessDx12CharacterPath(trimmed, {
            gameId: gameId2
          })
        }, {
          oldPath: modsNevernessPaks.getNevernessDx12DisabledCharacterPath(oldName, paths, {
            gameId: gameId2
          }),
          newPath: modsNevernessPaks.getNevernessDx12DisabledCharacterPath(trimmed, paths, {
            gameId: gameId2
          })
        }].filter(pair => pair.oldPath && fs.existsSync(pair.oldPath));
      } else {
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
        renamePairs = [{
          oldPath: charactersDirectories.resolveCharacterPath(oldName, gameId2) || path.join(modsPath, oldName),
          newPath: path.join(modsPath, trimmed)
        }].filter(pair => pair.oldPath && fs.existsSync(pair.oldPath));
      }
      if (renamePairs.length === 0) return {
        error: i18n.t("backend.ipc.characters.characterMissing")
      };
      const conflictingPair = renamePairs.find(pair => fs.existsSync(pair.newPath));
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
          fs.mkdirSync(path.dirname(pair.newPath), {
            recursive: true
          });
          fs.renameSync(pair.oldPath, pair.newPath);
          renamedPairs.push(pair);
          require("../mods/store.cjs").move(pair.oldPath, pair.newPath);
          pair.metadataMoved = true;
        }
      } catch (error) {
        for (const pair of renamedPairs.reverse()) {
          try {
            if (fs.existsSync(pair.newPath) && !fs.existsSync(pair.oldPath)) {
              fs.renameSync(pair.newPath, pair.oldPath);
              if (pair.metadataMoved) require("../mods/store.cjs").move(pair.newPath, pair.oldPath);
            }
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
  // The operator a story portrait shows, once the game's scripts have been read.
  portraitOperator: bundle => stories.snapshot().index?.refs?.[bundle]?.operatorId || null
};
