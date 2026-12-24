"use strict";

const electron = require("electron");
const path = require("node:path");
const i18n = require("../../shared/i18n/core.cjs");
const config = require("../config/store.cjs");
const settings = require("../games/settings.cjs");
const catalog = require("../characters/catalog.cjs");
const directories = require("../characters/directories.cjs");
const shelves = require("../characters/shelves.cjs");
const skins = require("../characters/skins.cjs");
const { createPersistManager } = require("./manager.cjs");
const store = require("../mods/store.cjs");

let manager;
function initialize() {
  manager = createPersistManager({
    userData: electron.app.getPath("userData"),
    getConfig: () => config.currentConfig,
    saveConfig: config.saveConfig,
    getGame: settings.getSettingsGame,
    getModsPath: settings.getModsPath,
    resolveMod: (gameId, character, mod) => directories.resolveExistingStandardModDirectory(character, mod, gameId),
    characterName: (gameId, name) => catalog.getCharacterMappingEntry(name, gameId)?.displayName || name,
    describeSource(gameId, mods, file) {
      const parts = path.relative(mods, file).split(path.sep), depth = shelves.modDepth(mods, parts);
      const item = shelves.isShelved(mods) ? shelves.identify(mods, file)?.name : parts[depth - 2];
      if (!item || parts.length <= depth) return {};
      parts.splice(0, depth - 1, item);
      return {
        characterName: catalog.getCharacterMappingEntry(parts[0], gameId)?.displayName || parts[0],
        modName: parts[1].replace(/^DISABLED_/i, ""),
        iniPath: parts.slice(2).join("/")
      };
    }
  });
  electron.app.once("will-quit", store.close);
}
function prepare(gameId = settings.getActiveGameScopeId(), options) {
  return manager.prepare(gameId, options);
}
const safe = value => skins.assertSafeAppearancePathSegment(value, i18n.t("backend.validation.modName"));
function registerIpc() {
  const handle = (channel, action) => electron.ipcMain.handle("persist-bridge-" + channel, async (_, ...args) => {
    try { return await action(...args); }
    catch (error) { return { success: false, error: error.message }; }
  });
  handle("games", () => ({ success: true, games: manager.listGames() }));
  handle("list", (gameId, options = {}) => manager.list(gameId, {
    metadataOnly: options.metadataOnly === true, ids: Array.isArray(options.ids) ? options.ids : undefined,
    refresh: options.refresh === true
  }));
  handle("mod", ({ gameId, characterName, modName, refresh }) => manager.mod(settings.getSettingsGame(gameId).id, safe(characterName), safe(modName), refresh === true));
  handle("set-enabled", async ({ gameId, enabled }) => {
    await manager.setEnabled(gameId, enabled);
    return { success: true, restartRequired: true };
  });
  handle("export-legacy", gameId => manager.exportLegacy(gameId));
  handle("clear-cache", gameId => manager.remove(gameId));
  handle("delete", ({ gameId, ids }) => {
    if (!Array.isArray(ids)) throw Error(i18n.t("backend.persist.service.selectSavedItems"));
    return manager.remove(gameId, ids);
  });
  handle("restore", ({ gameId, id }) => {
    if (!Number.isSafeInteger(id) || id < 1) throw Error(i18n.t("backend.persistManager.savedItemMissing"));
    return manager.restore(gameId, id);
  });
  async function reset(characterName, modName) {
    const gameId = settings.getActiveGameScopeId();
    const dir = modName ? directories.resolveExistingStandardModDirectory(safe(characterName), safe(modName), gameId)?.modPath
      : directories.resolveCharacterPath(safe(characterName), gameId);
    if (!dir) throw Error(i18n.t("backend.ipc.mods.modFolderNotFound"));
    const { entries } = await manager.list(gameId, { dirs: [dir], characterName, modName, metadataOnly: true });
    return { success: true, restoredCount: entries.length };
  }
  handle("reset-mod", ({ characterName, modName }) => reset(characterName, safe(modName)));
  handle("reset-character", character => reset(character));
}
module.exports = { initialize, registerIpc, prepare, get persistManager() { return manager; } };
