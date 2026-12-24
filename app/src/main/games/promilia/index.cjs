"use strict";

// APMI wired to the manager.
const electron = require("electron");
const { bundledPackage } = require("../importer-launch.cjs");
const { runningPrograms } = require("../running-programs.cjs");
const { createApmiService } = require("./service.cjs");
const paths = require("./paths.cjs");
const GAME_ID = "azur-promilia";
let service = null;
function apmiService() {
  if (!service) {
    const settings = require("../settings.cjs"), installXxmi = require("../../install/xxmi.cjs");
    service = createApmiService({
      root: require("../../runtime/data-paths.cjs").getLoaderDataRoot("APMI"),
      runtimePackage: installXxmi.componentPackages("xxmi-runtime"),
      corePackage: bundledPackage(installXxmi.componentRoots, "apmi-core", "https://github.com/myparsleycat/APMI-Package"),
      loaderPackage: installXxmi.componentPackages("efmr"),
      resolveGame: () => settings.getResolvedGamePaths(GAME_ID),
      describeClient: paths.describeClient, officialLaunchers: paths.officialLaunchers,
      runningPrograms,
      startLoader: require("../../system/windows.cjs").launchElevated,
      notifyChanged: settings.notifyGamesChanged
    });
  }
  return service;
}
function registerIpc() {
  for (const [channel, action] of Object.entries({ "apmi:status": () => apmiService().status(), "apmi:install": () => apmiService().install() })) {
    electron.ipcMain.handle(channel, async () => {
      try {
        return await action();
      } catch (error) {
        return { success: false, error: error.message };
      }
    });
  }
}

module.exports = { registerIpc, get service() { return apmiService(); } };
