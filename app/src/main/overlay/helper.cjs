"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  triggerOverlayReload,
  applyOverlayHotkey
};
const fs = require("fs");
const child_process = require("child_process");
const configStore = require("../config/store.cjs");
const coreLogger = require("../core/logger.cjs");
const overlayActivity = require("./activity.cjs");
const overlayHelperPaths = require("./helper-paths.cjs");
const overlayHotkeyExpression = require("./hotkey-expression.cjs");
function runBundledHelperProcess(command, args = []) {
  return new Promise((resolve, reject) => {
    const child = child_process.spawn(command, args, {
      windowsHide: true,
      stdio: ["ignore", "ignore", "pipe"]
    });
    let stderr = "";
    child.stderr?.on("data", chunk => {
      stderr += chunk.toString();
    });
    child.on("error", error => reject(error));
    child.on("close", code => {
      if (code === 0) {
        resolve();
        return;
      }
      reject(new Error(stderr.trim() || i18n.t("backend.overlay.helper.helperExitedWithCode", {
        code
      })));
    });
  });
}
async function runManagedOverlayHelper(kind, hotkeyBase64 = "") {
  let lastError = null;
  const helperExePath = overlayHelperPaths.resolveBundledHelperPath("QaqrKeyHelper.exe");
  if (helperExePath && /qaqrkeyhelper\.exe$/i.test(helperExePath) && fs.existsSync(helperExePath)) {
    const args = kind === "reload" ? ["f10"] : ["hotkey", hotkeyBase64];
    try {
      await runBundledHelperProcess(helperExePath, args);
      return true;
    } catch (error) {
      lastError = error;
    }
  }
  const scriptPath = overlayHelperPaths.resolveBundledHelperPath(kind === "reload" ? "press_f10.ps1" : "press_hotkey.ps1");
  if (scriptPath && /\.ps1$/i.test(scriptPath) && fs.existsSync(scriptPath)) {
    const args = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", scriptPath];
    if (kind !== "reload") {
      args.push(hotkeyBase64);
    }
    try {
      await runBundledHelperProcess("powershell.exe", args);
      return true;
    } catch (error) {
      lastError = error;
    }
  }
  if (lastError) throw lastError;
  return false;
}
// EFMR reloads through its control pipe and answers when the reload has settled: { route: "channel", scripts,
// failures, ... }, or a rejection with the reason it kept the old scripts. Other loaders, and an EFMR the pipe cannot
// reach, get the reload key: { route: "keys" }. `beforeKeys` runs only before a key is sent.
// EFF runs beside EFMR in the same game and listens for the same key. When EFMR goes by its pipe, EFF goes by its own
// too and its result comes as `eff`; an EFF without a pipe makes the whole reload go by the key, as it did before.
async function triggerOverlayReload({ gameId = null, beforeKeys = null } = {}) {
  overlayActivity.overlayActivity.invalidate();
  await overlayActivity.prepareOverlayActivity();
  const pipe = require("../games/endfield/control-pipe.cjs");
  const game = gameId || require("../games/settings.cjs").getActiveGameScopeId();
  const control = require("../games/endfield/efmr-control.cjs").controlFor(game);
  const byKeys = async () => {
    if (beforeKeys) await beforeKeys();
    await reloadByKeys();
    return { route: "keys" };
  };
  if (!control) return byKeys();
  const eff = require("../games/endfield/eff-control.cjs").effControlFor(game);
  let effReply = null, effError = null;
  if (eff) {
    try {
      effReply = await eff.reload();
    } catch (error) {
      if (!pipe.isUnreachable(error)) effError = error;
      // Not loaded into this game: nothing of EFF to reload.
      else if (error.code !== "notRunning") return byKeys();
    }
  }
  const result = await pipe.preferChannel(async () => {
    const { generation, scripts, nativeEntries, fallbackPacks, shaderConflicts, failures, ms } = await control.reload();
    return { route: "channel", generation, scripts, nativeEntries, fallbackPacks, shaderConflicts, failures, ms };
  }, byKeys);
  if (effError) throw effError;
  if (!effReply) return result;
  const { mods, refreshed, failed, ms } = effReply;
  return { ...result, eff: { mods, refreshed, failed, ms } };
}
async function reloadByKeys() {
  const cmd = (configStore.currentConfig.overlayAutoReloadCommand || "").trim();
  if (!cmd) return;
  if (overlayHelperPaths.isManagedOverlayHelperCommand(cmd, "press_f10")) {
    // The reload key may have been changed from F10 in the loader's key settings.
    const custom = require("../games/loader-hotkeys.cjs").customReloadKeys();
    const payload = custom && overlayHotkeyExpression.resolveHotkeyApplyPayload([custom]);
    const handled = payload && overlayHotkeyExpression.canAutoApplyHotkeyPayload(payload)
      ? await runManagedOverlayHelper("hotkey", Buffer.from(JSON.stringify(payload), "utf-8").toString("base64url"))
      : await runManagedOverlayHelper("reload");
    if (handled) return;
  }
  return new Promise(resolve => {
    child_process.exec(cmd, error => {
      if (error) {
        coreLogger.logger.warn("Auto reload command failed:", error.message || error);
      }
      resolve();
    });
  });
}
async function applyOverlayHotkey(hotkey) {
  const payload = overlayHotkeyExpression.resolveHotkeyApplyPayload(hotkey);
  if (!payload) {
    throw new Error(overlayHotkeyExpression.getApplyHotkeyUnsupportedMessage(hotkey));
  }
  if (!overlayHotkeyExpression.canAutoApplyHotkeyPayload(payload)) {
    throw new Error(overlayHotkeyExpression.getApplyHotkeyUnsupportedMessage(payload));
  }
  const template = (configStore.currentConfig.overlayHotkeyCommandTemplate || "").trim();
  if (!template) {
    throw new Error(i18n.t("backend.overlay.helper.hotkeyScriptMissing"));
  }
  const serialized = overlayHotkeyExpression.serializeHotkeyForCommand(payload);
  const display = Array.isArray(payload.displayKeys) && payload.displayKeys.length > 0 ? payload.displayKeys.join(" + ") : serialized;
  const original = payload.original || display || serialized;
  const hotkeyBase64 = Buffer.from(JSON.stringify(payload), "utf-8").toString("base64url");
  if (overlayHelperPaths.isManagedOverlayHelperCommand(template, "press_hotkey")) {
    const handled = await runManagedOverlayHelper("hotkey", hotkeyBase64);
    if (handled) return;
  }
  const replacements = {
    keys: serialized,
    display,
    raw: original,
    rawEncoded: encodeURIComponent(original),
    displayEncoded: encodeURIComponent(display),
    hotkeyBase64,
    keysBase64: hotkeyBase64
  };
  let cmd = template;
  Object.entries(replacements).forEach(([name, value]) => {
    cmd = cmd.replace(new RegExp(`\\{${name}\\}`, "g"), value);
  });
  return new Promise((resolve, reject) => {
    child_process.exec(cmd, error => {
      if (error) {
        coreLogger.logger.warn("Hotkey command failed:", error.message || error);
        return reject(error);
      }
      resolve();
    });
  });
}
