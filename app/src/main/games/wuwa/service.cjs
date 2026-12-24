"use strict";

const i18n = require("../../../shared/i18n/core.cjs");
const electron = require("electron");
const path = require("path");
const {
  createWuwaDx12Packages,
  createWuwaDx12Components
} = require("./dx12-components.cjs");
const {
  createWuwaDx12Service,
  resolveWuwaDx12Paths
} = require("./dx12.cjs");
const configStore = require("../../config/store.cjs");
const desktopWindows = require("../../desktop/windows.cjs");
const gamesSettings = require("../settings.cjs");
const { runningPrograms } = require("../running-programs.cjs");
const { PROFILES, wuwaRoot } = require("../importers/profiles.cjs");
const runtimePaths = require("../../runtime/paths.cjs");
const systemWindows = require("../../system/windows.cjs");

const wuwaDx12StateDir = path.join(electron.app.getPath("userData"), "wuwa-dx12");
let wuwaDx12Packages;
let wuwaDx12Components;
let wuwaDx12Service;
let wuwaTuningService;
function initialize() {
  const forkPackage = require("../../install/xxmi.cjs").componentPackages("wwmi-dx12-qaqr");
  wuwaDx12Packages = createWuwaDx12Packages({
    bundledDir: path.join(electron.app.isPackaged ? path.dirname(process.execPath) : path.resolve(runtimePaths.mainDir, "../../.."), "local-components", "wwmi-dx12"),
    cacheDir: path.join(wuwaDx12StateDir, "packages"),
    fetch: (...args) => electron.net.fetch(...args),
    // The newer of the add-on QAQR ships and one the fork released since.
    loadFork: () => {
      try {
        return forkPackage.active();
      } catch {
        return null;
      }
    }
  });
  wuwaDx12Components = createWuwaDx12Components({
    stateDir: path.join(wuwaDx12StateDir, "components"),
    getPackage: wuwaDx12Packages
  });
  wuwaDx12Service = createWuwaDx12Service({
    components: wuwaDx12Components,
    packages: wuwaDx12Packages,
    forkPackage,
    backupDir: path.join(wuwaDx12StateDir, "config-backups"),
    resolvePaths: () => {
      const game = gamesSettings.getSettingsGame("wuthering-waves");
      return resolveWuwaDx12Paths({ gamePath: game.gamePath, modsPath: game.modFolderPath });
    },
    getEnabled: () => gamesSettings.getSettingsGame("wuthering-waves").wuwaDx12Enabled,
    saveEnabled: enabled => {
      const game = gamesSettings.getSettingsGame("wuthering-waves"),
        previous = game.wuwaDx12Enabled;
      game.wuwaDx12Enabled = enabled;
      try {
        if (!configStore.saveConfig(configStore.currentConfig)) throw Error(i18n.t("backend.games.wuwaServices.saveDx12Failed"));
      } catch (error) {
        game.wuwaDx12Enabled = previous;
        throw error;
      }
      gamesSettings.notifyGamesChanged();
    },
    launchProcess: (file, cwd, args) => systemWindows.windowsLauncher.launch(file, cwd, args, {
      requireElevation: false
    })
  });
  wuwaTuningService = require("./tuning.cjs").createWuwaTuningService({
    backupDir: path.join(electron.app.getPath("userData"), "game-settings-backups", "wuthering-waves"),
    resolvePaths: () => {
      const game = gamesSettings.getSettingsGame("wuthering-waves");
      return { gameRoot: game.gamePath ? wuwaRoot(game.gamePath) : "" };
    },
    assertStopped: async () => {
      if (runningPrograms(PROFILES["wuthering-waves"].programs).length) throw new Error(i18n.t("backend.games.wuwaServices.closeBeforeTuning"));
    }
  });
}
function registerIpc() {
  for (const [channel, action] of Object.entries({
    "wuwa:dx12-status": () => wuwaDx12Service.status(),
    "wuwa:dx12-set-enabled": enabled => wuwaDx12Service.setEnabled(enabled),
    "wuwa:dx12-set-channel": target => wuwaDx12Service.setChannel(target),
    "wuwa:dx12-update-component": kind => wuwaDx12Service.updateComponent(kind),
    "wuwa:dx12-update-fork": () => wuwaDx12Service.updateFork()
  })) {
    electron.ipcMain.handle(channel, async (_, payload) => {
      try {
        return await action(payload);
      } catch (error) {
        return {
          success: false,
          error: error.message
        };
      }
    });
  }
  for (const [channel, action] of Object.entries({
    "wuwa:get-tuning": () => wuwaTuningService.get(),
    "wuwa:apply-tuning": payload => wuwaTuningService.apply(payload),
    "wuwa:restore-tuning": payload => wuwaTuningService.restore(payload)
  })) {
    electron.ipcMain.handle(channel, async (_, payload) => {
      try {
        return await action(payload);
      } catch (error) {
        return {
          success: false,
          error: error.message
        };
      }
    });
  }
  electron.ipcMain.handle("wuwa:import-device-profile", async (_, {
    revision
  } = {}) => {
    try {
      const selected = await electron.dialog.showOpenDialog(desktopWindows.mainWindowRef, {
        title: i18n.t("backend.games.wuwaServices.chooseDeviceProfile"),
        properties: ["openFile"],
        filters: [{
          name: i18n.t("backend.games.wuwaServices.deviceProfileFilter"),
          extensions: ["ini"]
        }]
      });
      if (selected.canceled || !selected.filePaths?.length) return {
        success: false,
        canceled: true
      };
      return await wuwaTuningService.apply({
        preset: "device-profile",
        revision,
        deviceProfilePath: selected.filePaths[0]
      });
    } catch (error) {
      return {
        success: false,
        error: error.message
      };
    }
  });
}
module.exports = {
  registerIpc,
  initialize,
  get wuwaDx12Service() {
    return wuwaDx12Service;
  }
};
