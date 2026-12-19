"use strict";

// Overlay access to the controls that the loaded Mods declare, through the control pipes of EFMR and EFF. Only on
// request from the open overlay; nothing here polls the game.
const fs = require("node:fs");
const path = require("node:path");
const i18n = require("../../shared/i18n/core.cjs");
const { ControlError } = require("../games/endfield/control-pipe.cjs");
const { controlFor } = require("../games/endfield/efmr-control.cjs");
const { effControlFor } = require("../games/endfield/eff-control.cjs");
const { organizeControls } = require("../games/endfield/efmr-control-list.cjs");
const { organizeEffControls } = require("../games/endfield/eff-control-list.cjs");

const folders = directory => {
  try {
    return fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name);
  } catch {
    return [];
  }
};

// The runtime reports script paths in lower case; the folder names on disk give the Mod its real name.
function groupTitles(modsRoot) {
  const names = new Map();
  for (const first of folders(modsRoot)) {
    names.set(first.toLowerCase(), [first]);
    for (const second of folders(path.join(modsRoot, first))) names.set(`${first}\\${second}`.toLowerCase(), [first, second]);
  }
  return group => group.path ? (names.get(group.path.join("\\")) || group.path).join(" / ") : group.id;
}

// An EFF Mod is named by its folder below EFF's Mods folder, else by its ID.
function effTitle(modsRoot) {
  return mod => {
    const relative = typeof mod.root === "string" ? path.relative(modsRoot, mod.root) : "";
    return relative && !relative.startsWith("..") && !path.isAbsolute(relative) ? relative.split(path.sep).join(" / ") : String(mod.id || "");
  };
}

const sources = {
  efmr: {
    control: controlFor,
    present: (control, { status, list }) => organizeControls(list, { hidden: status.hidden === true, title: groupTitles(path.join(control.root, "Mods")) })
  },
  eff: {
    control: effControlFor,
    present: (control, { status, list }) => organizeEffControls(list, { hidden: status.hidden === true, title: effTitle(path.join(control.root, "Mods")) })
  }
};

function activeControls() {
  const gameId = require("../games/settings.cjs").getActiveGameScopeId();
  return Object.entries(sources).map(([id, source]) => ({ id, control: source.control(gameId) })).filter(item => item.control);
}

// Both runtimes' controls in one list. A runtime that is not in this game is skipped; one that cannot be reached is
// named in `notes` while the other's controls still show.
async function listControls(active, refreshed = null) {
  if (!active.length) throw new ControlError("notRunning", { texts: require("../games/endfield/efmr-control.cjs").spec.texts });
  const groups = [], notes = [];
  let hidden = false, firstError = null, listed = 0, partial = false;
  for (const { id, control } of active) {
    try {
      const result = refreshed?.id === id ? refreshed.result : await control.list();
      const controls = sources[id].present(control, result);
      if (id === "efmr" && result.list.truncated === true) partial = true;
      groups.push(...controls.groups);
      hidden ||= controls.hidden;
      listed++;
    } catch (error) {
      if (!(error instanceof ControlError)) throw error;
      firstError ||= error;
      if (error.code !== "notRunning") notes.push(error.message);
    }
  }
  if (!listed) throw firstError;
  // The overlay has no place for notes in its empty state. An incomplete list cannot prove there are no controls.
  if (partial && !groups.length) {
    return { success: false, code: "incomplete", error: [i18n.t("settings.efmrKeys.partialEmpty"), ...notes].join(" ") };
  }
  if (partial) notes.push(i18n.t("settings.efmrKeys.partialControls"));
  return { success: true, controls: { hidden, groups, notes } };
}

// use() already refreshes its runtime in the same session, including after a stale action.
async function useControl(action, active) {
  const item = active.find(entry => entry.id === action?.source);
  if (!item) throw Error("Invalid control source");
  const result = await item.control.use(action.generation, action);
  const { reply } = result;
  const listed = await listControls(active, { id: item.id, result });
  const error = !reply.ok && new ControlError("remote", { texts: item.control.spec.texts, remote: reply.error }).message;
  if (!listed.success) {
    const outcome = reply.ok ? i18n.t("overlay.controls.applied") : error;
    return { ...listed, applied: reply.ok, error: [outcome, listed.error].join(" · ") };
  }
  if (reply.ok) return listed;
  return { success: false, code: "remote", error, controls: listed.controls };
}

function registerIpc() {
  const electron = require("electron");
  const handle = (channel, action) => electron.ipcMain.handle(channel, async (_, ...args) => {
    try {
      return await action(...args);
    } catch (error) {
      if (!(error instanceof ControlError)) return { success: false, code: "failed", error: error.message };
      return { success: false, code: error.code, error: error.message };
    }
  });
  handle("overlay-mod-controls", () => listControls(activeControls()));
  handle("overlay-mod-control-use", action => useControl(action, activeControls()));
}

module.exports = { registerIpc, groupTitles, effTitle, listControls, useControl };
