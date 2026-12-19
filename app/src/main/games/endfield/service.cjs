"use strict";

const i18n = require("../../../shared/i18n/core.cjs");
const electron = require("electron");
const path = require("path");
const childProcess = require("child_process");
const { createEfmiVulkanPackages } = require("./vulkan-packages.cjs");
const { createEfmiVulkanService, assertEndfieldStopped } = require("./vulkan.cjs");
const { readPresentMethod } = require("./present-method.cjs");
const { createEffPackages } = require("./eff-packages.cjs");
const { createEffService } = require("./eff.cjs");
const { createEfmrService } = require("./efmr.cjs");
const { migrateLegacyNative, fallsBackToEfmi } = require("./efmr-migration.cjs");
const { createEndfieldHdrService } = require("./hdr.cjs");
const { createWindowsHdrPreferences } = require("./hdr-windows.cjs");
const { runtimeBackend } = require("../../install/mi-forks.cjs");
const archivesExtract = require("../../archives/extract.cjs");
const systemFiles = require("../../system/files.cjs");
const fs = require("fs");
const gamesSettings = require("../settings.cjs");
const gamesDefinitions = require("../definitions.cjs");
const installXxmi = require("../../install/xxmi.cjs");
const modLoaders = require("../../mods/loaders.cjs");
const runtimePaths = require("../../runtime/paths.cjs");
const { getLoaderDataRoot } = require("../../runtime/data-paths.cjs");
const systemWindows = require("../../system/windows.cjs");
const { logger } = require("../../core/logger.cjs");
let efmiVulkanService, effService, hdrService, efmrService;
function runPowerShell(script) {
  const powershell = path.join(process.env.SystemRoot || "C:\\Windows", "System32/WindowsPowerShell/v1.0/powershell.exe");
  return new Promise((resolve, reject) => childProcess.execFile(powershell, ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], {
    windowsHide: true,
    timeout: 8000
  }, (error, stdout) => error ? reject(new Error(i18n.t("backend.efmiVulkan.processStateUnknown"))) : resolve(String(stdout))));
}
const efmrCurrent = () => gamesDefinitions.currentPrimaryLoader(gamesSettings.getGameById("endfield") || { id: "endfield" })?.id === "efmr";
// The vendor does not change while the manager runs; an unknown answer is asked again.
let present = null;
async function readVendor() {
  if (present) return present;
  const result = await readPresentMethod();
  if (result.vendor !== "unknown") present = result;
  return result;
}
function initialize() {
  const installRoot = electron.app.isPackaged ? path.dirname(process.execPath) : path.resolve(runtimePaths.mainDir, "../../..");
  const notify = source => () => {
    for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send("xxmi:changed", { gameId: "endfield", source });
    gamesSettings.notifyGamesChanged();
  };
  const resolveInstallation = () => {
    const game = gamesSettings.getSettingsGame("endfield");
    const installation = installXxmi.resolveInstallation("endfield");
    return { ...installation, gamePath: game.gamePath };
  };
  const assertStopped = paths => assertEndfieldStopped(paths, runPowerShell);
  const efmrRoot = getLoaderDataRoot(gamesDefinitions.getGameLoader("endfield", "efmr").dataRoot);
  hdrService = createEndfieldHdrService({
    storageRoot: getLoaderDataRoot("RenoDX/Endfield"),
    efmrRoot,
    bundleRoots: installXxmi.componentRoots,
    forkPackage: installXxmi.componentPackages("endfield-hdr"),
    resolveInstallation,
    preferences: createWindowsHdrPreferences(),
    assertStopped: paths => assertStopped({ launcher: paths.launcherRoot }),
    notifyChanged: notify("hdr")
  });
  efmiVulkanService = createEfmiVulkanService({
    packages: createEfmiVulkanPackages({
      bundledDir: path.join(installRoot, "local-components", "efmi-vulkan"),
      cacheDir: path.join(electron.app.getPath("userData"), "efmi-vulkan", "packages"),
      fetch: (...args) => electron.net.fetch(...args)
    }),
    miForks: installXxmi.miForks,
    bundleRoots: installXxmi.componentRoots,
    forkPackage: installXxmi.componentPackages("xxmi-runtime-vulkan"),
    readPresent: readPresentMethod,
    assertStopped,
    resolveInstallation,
    notifyChanged: notify("vulkan")
  });
  const effRoot = getLoaderDataRoot(gamesDefinitions.getGameLoader("endfield", "eff").dataRoot);
  const legacyEffRoot = path.join(electron.app.getPath("userData"), "eff");
  effService = createEffService({
    storageRoot: effRoot,
    packages: createEffPackages({
      cacheDir: path.join(effRoot, "packages"),
      fetch: (...args) => electron.net.fetch(...args)
    }),
    bundleRoots: installXxmi.componentRoots,
    forkPackage: installXxmi.componentPackages("eff"),
    resolveGame: resolveInstallation,
    // A Vulkan loader runs beside EFF: EFMR as the current loader, or EFMI with its bridge runtime on disk.
    efmiVulkanActive: () => {
      if (efmrCurrent()) return true;
      const { miRoot } = installXxmi.resolveInstallation("endfield") || {};
      try {
        return !!miRoot && runtimeBackend(fs.readFileSync(path.join(miRoot, "d3d11.dll"))) === "vulkan";
      } catch {
        return false;
      }
    },
    assertStopped: () => assertStopped({ launcher: resolveInstallation().launcherRoot }),
    stateFile: path.join(effRoot, "state.json"),
    backupDir: path.join(effRoot, "backup"),
    legacyStateFile: path.join(legacyEffRoot, "state.json"),
    legacyBackupDir: path.join(legacyEffRoot, "backup"),
    startLoader: async ({ executable, gamePath, dll, request, storageRoot, launchParent }) => {
      // With launchParent the loader starts the game itself, under the official launcher's Games.exe.
      const args = ["--game", gamePath, "--dll", dll, "--request", request, ...(launchParent ? ["--launch", launchParent] : [])];
      const result = await systemWindows.launchElevated(executable, storageRoot, args);
      if (!result?.success) throw Error(result?.error || i18n.t("backend.eff.loaderFailed", { code: "start" }));
      const deadline = Date.now() + 8000;
      while (Date.now() < deadline) {
        let state;
        try { state = JSON.parse(fs.readFileSync(path.join(storageRoot, "loader-status.json"), "utf8")); } catch { /* The helper has not published readiness yet. */ }
        if (state?.request === request) {
          if (["waiting", "loaded"].includes(state.state)) return;
          throw Error(i18n.t("backend.eff.loaderFailed", { code: state.error }));
        }
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      throw Error(i18n.t("backend.eff.loaderFailed", { code: "timeout" }));
    },
    trash: target => systemFiles.movePathToRecycleBin(target, "eff-mod"),
    extract: (archive, target) => archivesExtract.extractArchiveWithExternalTool(archive, target, { flatten: false }),
    notifyChanged: notify("eff")
  });
  modLoaders.register("endfield", "eff", effService);
  effService.sync().catch(error => logger.warn("[EFF] Managed data migration pending:", error.message));
  efmrService = createEfmrService({
    root: efmrRoot,
    componentPackage: installXxmi.componentPackages("efmr"),
    resolveGame: resolveInstallation,
    readPresent: readVendor,
    assertStopped: () => assertStopped({ launcher: "" }),
    startLoader: (executable, cwd, args) => systemWindows.launchElevated(executable, cwd, args),
    isCurrent: efmrCurrent,
    isEnabled: () => modLoaders.primaryEnabled("endfield"),
    notifyChanged: notify("efmr")
  });
  // Becoming the current loader installs EFMR first.
  modLoaders.register("endfield", "efmr", { activate: () => efmrService.prepareLaunch() });
  initializeEfmr().catch(error => logger.warn("[EFMR] Start-up check pending:", error.message));
}
// At start-up: move users of the native runtime in EFMI over to EFMR, and fall back to EFMI as the default where
// EFMR cannot run.
async function initializeEfmr() {
  const game = gamesSettings.getGameById("endfield");
  if (!game) return;
  const { miRoot } = installXxmi.resolveInstallation("endfield") || {};
  const efmiMods = gamesSettings.getResolvedGamePaths("endfield").folderModsPath;
  const result = await migrateLegacyNative({
    efmiRoot: miRoot || (efmiMods ? path.dirname(efmiMods) : ""),
    efmiMods,
    efmrRoot: efmrService.root,
    assertStopped: () => assertEndfieldStopped({ launcher: "" }, runPowerShell),
    install: () => efmrService.prepareLaunch(),
    restoreDx11: () => efmiVulkanService.setBackend("dx11"),
    isDone: () => game.efmrMigrated === true,
    finish: () => gamesSettings.updateActiveGameConfig({
      efmrMigrated: true, primaryLoader: "efmr", loaderPicked: true,
      disabledLoaders: (game.disabledLoaders || []).filter(id => id !== "efmr")
    }, "endfield"),
    log: logger
  }).catch(error => {
    logger.warn("[EFMR] Moving the native runtime out of EFMI is left for the next start:", error.message);
    return { migrated: false };
  });
  if (result.migrated) {
    logger.info(`[EFMR] Native runtime users moved over: ${result.mods.length} Mods`);
    gamesSettings.notifyGamesChanged();
    return;
  }
  const decide = vendor => fallsBackToEfmi({ current: efmrCurrent() ? "efmr" : "efmi", picked: game.loaderPicked, vendor });
  // Only asks for the GPU when the answer could change something; the user may have picked a loader meanwhile.
  if (decide("other") && decide((await readVendor()).vendor)) gamesSettings.updateActiveGameConfig({ primaryLoader: "efmi" }, "endfield");
}
function registerIpc() {
  for (const [channel, action] of Object.entries({
    "endfield:hdr-status": () => hdrService.status(),
    "endfield:hdr-set-mode": mode => hdrService.setMode(mode),
    "endfield:hdr-set-vulkan": change => hdrService.setVulkan(change),
    "endfield:hdr-install": () => hdrService.install(),
    "endfield:hdr-update-fork": () => hdrService.updateFork(),
    "efmi:vulkan-status": () => efmiVulkanService.status(),
    "efmi:set-backend": ({ backend, confirmed } = {}) => efmiVulkanService.setBackend(backend, { confirmed: confirmed === true }),
    "efmr:status": () => efmrService.status(),
    "efmr:runtime": () => efmrService.runtime(),
    "efmr:set-uid": change => efmrService.setUid(change),
    "efmr:set-option": change => efmrService.setOption(change),
    "efmr:set-camera": change => efmrService.setCamera(change),
    "efmr:hotkeys": () => efmrService.hotkeys(),
    "efmr:loaded-scripts": generation => efmrService.loadedScripts(generation),
    "efmr:update": () => efmrService.update(),
    "efmr:install": () => efmrService.install(),
    "efmi:vulkan-set-enabled": async ({ enabled, confirmed } = {}) => {
      const result = await efmiVulkanService.setEnabled(enabled, { confirmed: confirmed === true });
      return result;
    },
    "efmi:vulkan-set-channel": target => efmiVulkanService.setChannel(target),
    "efmi:vulkan-update": () => efmiVulkanService.update(),
    "efmi:vulkan-update-fork": () => efmiVulkanService.updateFork(),
    "eff:status": () => effService.status(),
    "eff:set-installed": installed => effService.setInstalled(installed === true),
    "eff:set-enabled": enabled => effService.setEnabled(enabled),
    "eff:set-menu-only": enabled => effService.setMenuOnly(enabled),
    "eff:set-channel": target => effService.setChannel(target),
    "eff:update": () => effService.update(),
    "eff:update-fork": () => effService.updateFork()
  })) {
    electron.ipcMain.handle(channel, async (_, payload) => {
      try {
        if (installXxmi.isBusy()) throw new Error(i18n.t("settings.mi.busy"));
        return await action(payload);
      } catch (error) {
        return {
          success: false,
          error: error.message
        };
      }
    });
  }
}
module.exports = {
  registerIpc,
  initialize,
  get efmiVulkanService() {
    return efmiVulkanService;
  },
  get effService() {
    return effService;
  },
  get hdrService() {
    return hdrService;
  },
  get efmrService() {
    return efmrService;
  }
};
