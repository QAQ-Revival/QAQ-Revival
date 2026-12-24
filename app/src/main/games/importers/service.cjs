"use strict";

// Starts a game with its 3DMigoto importer (EFMI, WWMI, GIMI, SRMI or ZZMI), without any other launcher: the folder is
// installed if it is not there yet, d3dx.ini names the game, the settings Mods depend on are set, and EFMRLoader
// brings the runtime in.
const fs = require("node:fs");
const path = require("node:path");
const i18n = require("../../../shared/i18n/core.cjs");
const { PROFILES } = require("./profiles.cjs");
const files = require("./files.cjs");
const gameSettings = require("./game-settings.cjs");
const { RUNTIME, isFile, createLoaderLaunch } = require("../importer-launch.cjs");
const { runtimeBackend } = require("../../install/mi-forks.cjs");
const TEXTS = "backend.importers";
const fail = (key, values) => Error(i18n.t(`${TEXTS}.${key}`, values));

function createImporterService({
  // gameId => the importer's folder.
  resolveRoot,
  // Downloads and installs the importer into its folder.
  install,
  loaderPackage, startLoader,
  // names => [{ name, file }]
  runningPrograms,
  // () => { width, height } of the main screen in pixels, for a runtime that cannot tell the window's size.
  screenSize = () => null,
  adjustSettings = gameSettings.adjust,
  log = () => {},
  ...timing
}) {
  const start = createLoaderLaunch({ loaderPackage, startLoader, texts: TEXTS, ...timing });
  function backendOf(root) {
    try {
      return runtimeBackend(fs.readFileSync(path.join(root, RUNTIME)));
    } catch {
      return "dx11";
    }
  }
  // Everything up to the start. The bridges and other tools write into the folder between this and launch().
  // `replace` starts another program than the configured one, and `method` or `manual` start it another way; these are
  // for Genshin Impact's own options.
  async function prepareLaunch(game, { gamePath = game.gamePath, args = [], launchParent = null, replace = null, method = null, manual = false } = {}) {
    const profile = PROFILES[game.id];
    if (!profile) throw fail("unsupported");
    if (!isFile(gamePath)) throw fail("gameRequired");
    const running = runningPrograms([...profile.programs, "XXMI Launcher.exe"]);
    if (running.length) throw fail("closeFirst", { name: running[0].name });
    const root = resolveRoot(game.id);
    if (!files.isInstalled(root, game.id)) await install(game.id);
    const plan = profile.start({ gamePath: replace || gamePath, args, launchParent, backend: backendOf(root), resourceTier: game.wuwaResourceTier });
    if (!plan) throw fail("gameRequired");
    if (method) plan.method = method === "hook" ? "hook" : null;
    if (manual) plan.start = "manual";
    files.prepareConfig(root, game.id, { target: plan.target, screen: screenSize() });
    let notice = "";
    if (game.adjustGameSettings !== false) {
      try {
        await adjustSettings(game.id, { gamePath });
      } catch (error) {
        // The game starts all the same; its Mods may not look right until the settings are.
        log("Game settings for Mods could not be set:", error.message);
        notice = i18n.t(`${TEXTS}.${error.code === "startOnce" ? "settingsStartOnce" : "settingsFailed"}`);
      }
    }
    return { root, ...plan, notice };
  }
  // `earlier` and `libraries` are DLLs of other tools to load before and after the runtime.
  const launch = ({ root, program, process, method, start: way, folder, parent, args }, { earlier = [], libraries = [] } = {}) =>
    start({ root, gamePath: program, process, method, start: way, folder, launchParent: parent, args, earlier, libraries });
  return { prepareLaunch, launch };
}

let service = null;
module.exports = {
  createImporterService,
  get service() {
    if (!service) {
      const installXxmi = require("../../install/xxmi.cjs");
      service = createImporterService({
        resolveRoot: installXxmi.importerRoot,
        install: gameId => installXxmi.install({ gameId }),
        loaderPackage: installXxmi.componentPackages("efmr"),
        startLoader: require("../../system/windows.cjs").launchElevated,
        runningPrograms: require("../running-programs.cjs").runningPrograms,
        screenSize: () => {
          const { size, scaleFactor } = require("electron").screen.getPrimaryDisplay();
          return { width: Math.round(size.width * scaleFactor), height: Math.round(size.height * scaleFactor) };
        },
        log: (...words) => require("../../core/logger.cjs").logger.warn("[Importer]", ...words)
      });
    }
    return service;
  }
};
