"use strict";

// Picture enhancement of a game: NVIDIA's own overrides in the driver profile, and OptiScaler for what a driver
// cannot add (XeSS, DLSS 5).
const fs = require("node:fs");
const path = require("node:path");
const childProcess = require("node:child_process");
const electron = require("electron");
const i18n = require("../../../shared/i18n/core.cjs");
const { logger } = require("../../core/logger.cjs");
const gamesSettings = require("../settings.cjs");
const gamesDefinitions = require("../definitions.cjs");
const installXxmi = require("../../install/xxmi.cjs");
const runtimeDataPaths = require("../../runtime/data-paths.cjs");
const { createDriverProfile } = require("./driver-profile.cjs");
const { findDlss } = require("./dlss-files.cjs");
const { createOptiScalerService } = require("./optiscaler.cjs");
const { downloadModel, MODEL } = require("./model-download.cjs");
const { jobs } = require("../../core/jobs.cjs");
// The executable each NVIDIA profile names. Wuthering Waves' profile lists its launcher next to the generic name of
// the game process, which alone finds no profile. Azur Promilia is left out: NVIDIA has no profile of it.
const EXECUTABLES = {
  endfield: "Endfield.exe", "wuthering-waves": "Wuthering Waves.exe", zzz: "ZenlessZoneZero.exe",
  "honkai-star-rail": "StarRail.exe", "neverness-to-everness": "HTGame.exe", "silver-palace": "SilverPalaceClient-Win64-Shipping.exe", "genshin-impact": "GenshinImpact.exe"
};
const driver = createDriverProfile();
let optiScaler, downloading = null;
const literal = value => "'" + String(value).replace(/'/g, "''") + "'";
const fail = key => Error(i18n.t(`backend.enhance.${key}`));

function assertStopped(processName) {
  const powershell = path.join(process.env.SystemRoot || "C:\\Windows", "System32/WindowsPowerShell/v1.0/powershell.exe");
  const script = `@(Get-Process -Name ${literal(processName)} -ErrorAction SilentlyContinue).Count`;
  return new Promise((resolve, reject) => childProcess.execFile(powershell, ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], {
    windowsHide: true, timeout: 8000
  }, (error, stdout) => {
    if (error) reject(fail("processUnknown"));
    else if (String(stdout).trim() !== "0") reject(fail("closeGame"));
    else resolve();
  }));
}
const gameFolder = gameId => {
  const { gamePath } = gamesSettings.getSettingsGame(gameId) || {};
  return gamePath ? path.dirname(gamePath) : "";
};
function wuwaBinaries() {
  const directory = path.join(gameFolder("wuthering-waves"), "Client/Binaries/Win64");
  return fs.existsSync(path.join(directory, "Client-Win64-Shipping.exe")) ? directory : "";
}

function initialize() {
  optiScaler = createOptiScalerService({
    root: runtimeDataPaths.getLoaderDataRoot("OptiScaler"),
    packageDirectory: () => {
      const found = installXxmi.componentRoots().map(root => path.join(root, "local-components/optiscaler")).find(directory => fs.existsSync(path.join(directory, "component.json")));
      if (!found) throw fail("packageMissing");
      return found;
    },
    hosts: {
      endfield: {
        kind: "loader", reason: "needsEfmr",
        ready: () => gamesDefinitions.currentPrimaryLoader(gamesSettings.getGameById("endfield") || { id: "endfield" })?.id === "efmr",
        assertStopped: () => assertStopped("Endfield")
      },
      "wuthering-waves": {
        kind: "proxy", reason: "gameMissing", ready: () => !!wuwaBinaries(), directory: wuwaBinaries,
        assertStopped: () => assertStopped("Client-Win64-Shipping")
      }
    }
  });
}
const executableOf = gameId => {
  if (!Object.hasOwn(EXECUTABLES, gameId)) throw fail("unsupported");
  // The two builds of Genshin Impact have a profile each.
  const { gamePath } = gamesSettings.getSettingsGame(gameId) || {};
  return gameId === "genshin-impact" && /YuanShen\.exe$/i.test(gamePath || "") ? "YuanShen.exe" : EXECUTABLES[gameId];
};
async function view(gameId, profile) {
  const executable = executableOf(gameId);
  let error = null;
  if (!profile) {
    try { profile = await driver.read(executable); } catch (failure) {
      logger.warn("[Enhance] Reading the NVIDIA profile failed:", failure.message);
      profile = { supported: true, gpu: null, driver: null, series: 0, maxFrames: 1, profile: null };
      error = i18n.t("backend.enhance.driverUnreadable");
    }
  }
  const files = findDlss(gameFolder(gameId));
  return {
    success: true, gameId, driver: { ...profile, error },
    files: { upscaling: !!files.upscaling, frameGeneration: !!files.frameGeneration },
    injection: optiScaler.status(gameId, profile),
    // The release QAQR can fetch, and whether the model in use is already that one.
    download: { version: MODEL.version, page: MODEL.page, active: !!downloading }
  };
}
// The multiplier and model NVIDIA's newest DLL offers on this card. Frame generation stays the game's switch.
async function recommend(gameId) {
  const before = await driver.read(executableOf(gameId));
  const files = findDlss(gameFolder(gameId));
  return setDriver(gameId, { model: "latest", ...(files.frameGeneration && before.maxFrames > 2 ? { frames: "4" } : {}) });
}
async function setDriver(gameId, change) {
  let profile;
  try { profile = await driver.write(executableOf(gameId), change); } catch (error) {
    logger.warn("[Enhance] Writing the NVIDIA profile failed:", error.message);
    throw Error(i18n.t("backend.enhance.driverRefused", { reason: error.message }));
  }
  return view(gameId, profile);
}
async function importModel(gameId) {
  const chosen = await electron.dialog.showOpenDialog(require("../../desktop/windows.cjs").mainWindowRef, {
    title: i18n.t("backend.enhance.chooseModel"), properties: ["openFile"], filters: [{ name: "nvngx_dlssnr.dll", extensions: ["dll"] }]
  });
  if (chosen.canceled || !chosen.filePaths?.length) return { success: false, canceled: true };
  await optiScaler.importModel(chosen.filePaths[0]);
  return view(gameId);
}
async function fetchModel(gameId) {
  if (downloading) throw fail("busy");
  const controller = new AbortController(), directory = path.join(path.dirname(optiScaler.model), ".incoming");
  downloading = controller;
  try {
    await jobs.track({ kind: "component-update", title: "downloads.jobs.kinds.componentUpdate", values: { name: i18n.t("backend.enhance.download.name"), version: MODEL.version }, cancel: () => controller.abort() }, async job => {
      const file = await downloadModel({
        fetch: (...args) => electron.net.fetch(...args), directory, signal: controller.signal,
        onBytes: (done, total) => job.progress({ phase: "downloads.jobs.phases.download", done, total, bytes: true })
      });
      job.progress({ phase: "downloads.jobs.phases.install" });
      await optiScaler.importModel(file);
    });
  } catch (error) {
    if (error.canceled) return { success: false, canceled: true };
    throw error;
  } finally {
    downloading = null;
    fs.rmSync(directory, { recursive: true, force: true });
  }
  return view(gameId);
}
// The overlay belongs to the game it shows.
const overlayGame = () => gamesSettings.getActiveGameScopeId();
async function overlaySet(change) {
  const gameId = overlayGame(), { live, ...rest } = change || {};
  if (typeof live === "boolean") await optiScaler.setLive(gameId, live);
  // Turning DLSS 5 on for good is the settings page's to do, where its requirements are checked.
  delete rest.neural;
  delete rest.upscaler;
  if (Object.keys(rest).length) await optiScaler.setOptions(gameId, rest);
  return { success: true, ...optiScaler.panel(gameId) };
}
// Files of a launch and what to say when the game goes without them. Enhancement never keeps a game from starting.
function prepareLaunch(gameId) {
  try {
    return { libraries: optiScaler.prepareLaunch(gameId), notice: null };
  } catch (error) {
    logger.warn("[Enhance] Launching without OptiScaler:", error.message);
    return { libraries: [], notice: i18n.t("backend.enhance.skipped", { reason: error.message }) };
  }
}
function registerIpc() {
  for (const [channel, action] of Object.entries({
    "enhance:status": gameId => view(gameId),
    "enhance:recommend": gameId => recommend(gameId),
    "enhance:set-driver": ({ gameId, change }) => setDriver(gameId, change),
    "enhance:set-options": async ({ gameId, change }) => {
      await optiScaler.setOptions(gameId, change, change.neural ? await driver.read(executableOf(gameId)) : undefined);
      return view(gameId);
    },
    "enhance:import-model": gameId => importModel(gameId),
    "enhance:download-model": gameId => fetchModel(gameId),
    "enhance:cancel-download": () => { downloading?.abort(); return { success: true }; },
    "enhance:set-live": async ({ gameId, enabled }) => { await optiScaler.setLive(gameId, enabled); return { success: true, injection: optiScaler.panel(gameId) }; },
    "enhance:set-hotkey": async ({ gameId, hotkey }) => { await optiScaler.setHotkey(hotkey); return view(gameId); },
    "enhance:live": gameId => ({ success: true, ...optiScaler.panel(gameId) }),
    "overlay-dlss5": () => ({ success: true, ...optiScaler.panel(overlayGame()) }),
    "overlay-dlss5-set": change => overlaySet(change)
  })) {
    electron.ipcMain.handle(channel, async (_, payload) => {
      try { return await action(payload); } catch (error) { return { success: false, error: error.message }; }
    });
  }
}
module.exports = { initialize, registerIpc, prepareLaunch };
