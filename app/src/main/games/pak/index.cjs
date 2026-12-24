"use strict";

// The games with a Pak loader, wired to the manager.
const i18n = require("../../../shared/i18n/core.cjs");
const electron = require("electron");
const { hasPackages } = require("./files.cjs");
const { runningPrograms } = require("../running-programs.cjs");
const aurora = require("./aurora.cjs");
const { createPakService } = require("./service.cjs");
const nevernessPaths = require("../neverness/paths.cjs");
const nevernessLoader = require("../neverness/loader.cjs");
const silverPalacePaths = require("../silver-palace/paths.cjs");
const { isPakGame, getGameLoader } = require("../definitions.cjs");
const { getLoaderDataRoot } = require("../../runtime/data-paths.cjs");
const { logger } = require("../../core/logger.cjs");
const PROFILES = {
  "neverness-to-everness": {
    engine: "bundled", dataRoot: "NTE", folder: ["MOD", "QAQR"],
    process: nevernessPaths.PROCESS, launcherProcesses: nevernessPaths.LAUNCHERS, describe: nevernessPaths.describe,
    loader: nevernessLoader
  },
  "silver-palace": {
    // Aurora's engine watches AuroraMods, and shows a folder with this prefix as a group of Mods.
    engine: "aurora", dataRoot: "SilverPalace", folder: ["AuroraMods", "AU GRP - QAQR"],
    process: silverPalacePaths.PROCESS, launcherProcesses: silverPalacePaths.LAUNCHERS.map(name => name + ".exe"), describe: silverPalacePaths.describe,
    loader: {
      defaultName: aurora.EXECUTABLE,
      find: aurora.find,
      silent: true,
      prepare({ file, client }) {
        if (runningPrograms([aurora.EXECUTABLE]).length) throw Error(i18n.t("backend.pak.auroraRunning"));
        aurora.selectGame("sp", client.root);
        return { file, args: ["--quick-start"], extras: [] };
      }
    }
  }
};
const services = new Map();
// Which of the named programs run, in lower case.
const processes = async names => new Set(runningPrograms(names).map(program => program.name.toLowerCase()));
// These games load nothing but packages. Anything else is refused before it gets into the library.
function assertPackages(gameId, folder) {
  if (isPakGame(gameId) && !hasPackages(folder)) throw Error(i18n.t("backend.pak.packagesMissing"));
}
function service(gameId) {
  if (!isPakGame(gameId)) throw Error(i18n.t("backend.pak.unsupported"));
  if (!services.has(gameId)) {
    const settings = require("../settings.cjs"), systemWindows = require("../../system/windows.cjs");
    services.set(gameId, createPakService({
      profile: { ...PROFILES[gameId], gameId },
      stateRoot: getLoaderDataRoot(PROFILES[gameId].dataRoot),
      modsRoot: () => require("../../mods/loaders.cjs").loaderModsRoot(gameId, getGameLoader(gameId, "pak")),
      game: () => settings.getGameById(gameId),
      saveGame: updates => settings.updateActiveGameConfig(updates, gameId),
      processes, startLoader: systemWindows.launchElevated,
      isHidden: character => require("../../characters/hidden.cjs").isCharacterHidden(character, gameId),
      notifyChanged: settings.notifyGamesChanged
    }));
  }
  return services.get(gameId);
}
function initialize() {
  for (const gameId of Object.keys(PROFILES)) service(gameId).recover().catch(error => logger.warn(`[Pak] ${gameId}: Mods of the last run are still in the game:`, error.message))
    .then(() => gameId === "neverness-to-everness" ? migrateNeverness() : undefined)
    .catch(error => logger.warn("[Pak] Moving the older Pak Mods is left for the next start:", error.message));
}
// Once: the Pak Mods of earlier versions move out of the game folder into the library.
async function migrateNeverness() {
  const settings = require("../settings.cjs");
  const game = settings.getGameById("neverness-to-everness");
  if (!game || game.pakMigrated) return;
  const { migratePakMods, legacyFolders } = require("../neverness/migration.cjs");
  const client = nevernessPaths.describe(game.gamePath || ""), target = service(game.id).modsRoot();
  const sources = legacyFolders(game, client, getLoaderDataRoot("NEMI"));
  if (sources.length && runningPrograms([nevernessPaths.PROCESS]).length) return;
  const count = await migratePakMods({
    sources, target,
    characterName: name => require("../../characters/catalog.cjs").getCharacterMappingEntry(name, game.id)?.displayName || name,
    moved: (from, to) => require("../../mods/store.cjs").move(from, to)
  });
  // The enabled ones were in the game, so this is not over before its folder is known.
  settings.updateActiveGameConfig({ pakMigrated: client.found }, game.id);
  if (count) logger.info(`[Pak] ${count} Neverness to Everness Mods moved into ${target}`);
}
function registerIpc() {
  for (const [channel, action] of Object.entries({
    "pak:status": gameId => service(gameId).status(),
    "pak:select-loader": async gameId => {
      const target = service(gameId);
      const result = await electron.dialog.showOpenDialog({
        title: i18n.t("backend.pak.selectLoader", { name: PROFILES[gameId].loader.defaultName }),
        properties: ["openFile"], filters: [{ name: "Executables", extensions: ["exe"] }]
      });
      return result.canceled || !result.filePaths[0] ? { success: false, canceled: true } : target.selectLoader(result.filePaths[0]);
    },
    "pak:reset-loader": gameId => service(gameId).resetLoader(),
    "pak:open-mods-folder": async gameId => {
      const error = await electron.shell.openPath(service(gameId).modsRoot());
      return error ? { success: false, error } : { success: true };
    },
    "pak:open-loader-page": async gameId => {
      if (PROFILES[gameId]?.engine !== "aurora") throw Error(i18n.t("backend.pak.unsupported"));
      await electron.shell.openExternal(aurora.PAGE);
      return { success: true };
    },
    "pak:restore-game": gameId => service(gameId).restore()
  })) {
    electron.ipcMain.handle(channel, async (_, gameId) => {
      try {
        return await action(gameId);
      } catch (error) {
        return { success: false, error: error.message };
      }
    });
  }
}
module.exports = { PROFILES, isPakGame, assertPackages, service, initialize, registerIpc, processes };
