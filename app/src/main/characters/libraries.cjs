"use strict";

// Brings the libraries of every game into the layout by tabs (shelves.cjs): older ones are sorted when the manager
// starts, and a new one gets its tabs and the game's characters when it is first opened.
const fs = require("node:fs");
const path = require("node:path");
const { Worker } = require("node:worker_threads");
const { logger } = require("../core/logger.cjs");
const { jobs } = require("../core/jobs.cjs");
const config = require("../config/store.cjs");
const catalog = require("./catalog.cjs");
const directories = require("./directories.cjs");
const hidden = require("./hidden.cjs");
const { libraryOf } = require("./library.cjs");
const shelves = require("./shelves.cjs");
const migration = require("./shelf-migration.cjs");
const settings = require("../games/settings.cjs");
const { BUILTIN_GAMES } = require("../games/definitions.cjs");
const { hasLegacyNative } = require("../games/endfield/efmr-migration.cjs");
const { runningPrograms } = require("../games/running-programs.cjs");
const loaders = require("../mods/loaders.cjs");

const tried = new Set();
// The executables that mean a game is open. Unreal games run as <Project>-Win64-Shipping.exe.
const EXTRA = {
  "wuthering-waves": ["Client-Win64-Shipping.exe"],
  "silver-palace": ["SilverPalaceClient-Win64-Shipping.exe"],
  "neverness-to-everness": ["HTGame.exe"]
};
// They hold the libraries as well, also before the game has started.
const LOADERS = ["EFMRLoader.exe", "EFFLoader.exe", "3DMigoto Loader.exe", "Aurora.exe"];
function programsOf(gameId) {
  const definition = BUILTIN_GAMES.find(game => game.id === gameId), game = settings.getGameById(gameId);
  return [path.basename(game?.gamePath || ""), ...String(definition?.executableHint || "").split("/"), ...(EXTRA[gameId] || [])].map(name => name.trim()).filter(Boolean);
}
// Every folder a game's loaders keep Mods in.
function rootsOf(gameId) {
  const definitions = BUILTIN_GAMES.find(game => game.id === gameId)?.loaders || [];
  const roots = [settings.getModsPath(gameId), settings.getResolvedGamePaths(gameId).folderModsPath,
    ...definitions.map(loader => loaders.loaderModsRoot(gameId, loader))].filter(Boolean);
  return [...new Map(roots.map(root => [path.resolve(root).toLowerCase(), root])).values()];
}
const isFlat = root => !shelves.isShelved(root) && shelves.folders(shelves.read(root)).length > 0;
const isInterrupted = root => fs.existsSync(path.join(root, migration.STAGING));
const isRunning = gameId => runningPrograms([...programsOf(gameId), ...LOADERS]).length > 0;
const scan = root => new Promise((resolve, reject) => {
  const worker = new Worker(path.join(__dirname, "script-scan-worker.cjs"), { workerData: root });
  worker.once("message", resolve);
  worker.once("error", reject);
  worker.once("exit", code => reject(Error("Reading the scripts stopped (" + code + ")")));
});

// EFMI still has the native runtime of before EFMR: its Mods and options move to EFMR first (games/endfield).
const isMoving = gameId => gameId === "endfield" && hasLegacyNative(path.dirname(settings.getResolvedGamePaths(gameId).folderModsPath || ""));
// The libraries of a game that still have to be sorted, unless that has to wait for the next start.
const toSort = gameId => !libraryOf(gameId).foldersDecide || isMoving(gameId) ? [] : rootsOf(gameId).filter(root => !tried.has(root) && (isFlat(root) || isInterrupted(root)));
async function sort(gameId) {
  const roster = catalog.getDefaultCharactersForGame(gameId);
  for (const root of toSort(gameId)) {
    if (isRunning(gameId)) break;
    tried.add(root);
    try {
      const found = isInterrupted(root) ? undefined : await scan(root);
      if (isRunning(gameId)) break;
      const result = migration.sortLibrary(root, { gameId, roster, found, isItem: name => !!catalog.getCharacterMappingEntry(name, gameId) });
      if (result.sorted) logger.info(`[Library] ${gameId}: sorted ${result.items} folders into tabs, removed ${result.removed.length} empty ones: ${root}`);
    } catch (error) {
      // A folder that is in use now is left for the next start.
      logger.warn(`[Library] ${gameId}: the library keeps its older layout until the next start: ${root}:`, error.message);
    }
  }
  forgetGroups(gameId);
}
// Everything that reads or changes a library waits for this (ipc/contract.cjs). Null while nothing is being sorted.
let working = null;
function sortAll(gameIds) {
  const waiting = gameIds.filter(id => {
    try {
      return toSort(id).length > 0;
    } catch (error) {
      logger.warn(`[Library] ${id}: the library could not be checked:`, error.message);
      return false;
    }
  });
  if (!waiting.length) return;
  const run = (working || Promise.resolve()).then(() => jobs.track({ kind: "library-sort", title: "downloads.jobs.kinds.librarySort" }, async job => {
    for (const [index, id] of waiting.entries()) {
      job.progress({ done: index, total: waiting.length });
      await sort(id);
    }
  })).catch(error => logger.warn("[Library] The libraries could not be sorted:", error.message)).finally(() => { if (working === run) working = null; });
  working = run;
}
const pending = () => working;
// Groups such as 武器 could be hidden like a character. A tab cannot, so the note goes with the folder.
function forgetGroups(gameId) {
  const root = settings.getModsPath(gameId);
  if (!root || !shelves.isShelved(root)) return;
  for (const name of hidden.hiddenCharacters.list(gameId)) {
    if (shelves.isLoose(name) && !shelves.rootOf(root, name)) hidden.hiddenCharacters.set(gameId, name, false);
  }
}
// Called whenever the library of a game is about to be shown.
async function open(modsPath, gameId) {
  if (!libraryOf(gameId).foldersDecide || shelves.isShelved(modsPath)) return;
  sortAll([gameId]);
  await working;
  prepareEmpty(modsPath, gameId);
}
function prepareEmpty(modsPath, gameId) {
  if (shelves.isShelved(modsPath) || shelves.folders(shelves.read(modsPath)).length || isInterrupted(modsPath)) return;
  shelves.createTabs(modsPath, catalog.getDefaultCharactersForGame(gameId));
  shelves.writeMarker(modsPath);
  directories.ensureDefaultCharacterFolders(modsPath, gameId);
}
function initialize() {
  // A game nothing was kept for yet has its tabs from the start as well.
  for (const { id } of config.currentConfig.games || []) {
    const root = libraryOf(id).foldersDecide ? settings.getModsPath(id) : "";
    if (!root || !fs.existsSync(root)) continue;
    try {
      prepareEmpty(root, id);
    } catch (error) {
      logger.warn(`[Library] ${id}: the tabs could not be made:`, error.message);
    }
  }
  const active = settings.getActiveGameScopeId(), games = (config.currentConfig.games || []).map(game => game.id);
  sortAll([...games].sort((a, b) => (b === active) - (a === active)));
}
module.exports = { initialize, open, pending };
