"use strict";

// One-off move for users who ran the native Vulkan runtime as EFMI's d3d11.dll before it became EFMR. Each step can
// run again: a later start after a partial run finishes the rest.
//   1. install EFMR into its folder;
//   2. move the runtime's settings and saved values over, under EFMR's names (an existing one stays);
//   3. move every Mod that runtime loaded, i.e. every enabled Mods/<folder>/<Mod>, with what QAQR keeps by its path;
//   4. make EFMR the current loader, switched on;
//   5. put the DX11 runtime back into EFMI. Failing here leaves the rest done and is tried again on the next start.
const fs = require("node:fs");
const path = require("node:path");
const { runtimeBackend } = require("../../install/mi-forks.cjs");
const { relocateMod } = require("../../persist/relocate.cjs");
const shelves = require("../../characters/shelves.cjs");
const SETTINGS = [...["uid", "names", "options", "hdr", "camera", "hunting"].map(name => [`ef-vulkan-${name}.ini`, `efmr-${name}.ini`]),
  ["ef-vulkan-user.ini", "efmr-user.ini"]];

function hasLegacyNative(efmiRoot) {
  try {
    return !!efmiRoot && runtimeBackend(fs.readFileSync(path.join(efmiRoot, "d3d11.dll"))) === "vulkan-native";
  } catch {
    return false;
  }
}
function move(source, target) {
  try {
    fs.renameSync(source, target);
  } catch (error) {
    if (error.code !== "EXDEV") throw error;
    fs.cpSync(source, target, { recursive: true, errorOnExist: true, force: false, verbatimSymlinks: true });
    fs.rmSync(source, { recursive: true, force: true });
  }
}
// The values EFMI saves (user_config, d3dx_user.ini unless d3dx.ini names another file).
function savedValuesFile(efmiRoot) {
  let name;
  try {
    name = fs.readFileSync(path.join(efmiRoot, "d3dx.ini"), "utf8").match(/^[ \t]*user_config[ \t]*=[ \t]*([^;\r\n]+)/im)?.[1].trim();
  } catch { /* No root configuration: the default name applies. */ }
  return path.join(efmiRoot, name && path.basename(name) === name ? name : "d3dx_user.ini");
}
function moveSettings(efmiRoot, efmrRoot, log) {
  fs.mkdirSync(efmrRoot, { recursive: true });
  for (const [from, to] of SETTINGS) {
    const source = path.join(efmiRoot, from), target = path.join(efmrRoot, to);
    if (!fs.existsSync(source)) continue;
    if (fs.existsSync(target)) log.info(`[EFMR] Keeping ${to}; ${from} stays in EFMI`);
    else move(source, target);
  }
  // The runtime's own file only holds what differs from the values EFMI saved, and reads those as its base. EFMI
  // goes on writing its file, so EFMR gets a copy to keep reading.
  const saved = savedValuesFile(efmiRoot), base = path.join(efmrRoot, "d3dx_user.ini");
  if (fs.existsSync(saved) && !fs.existsSync(base)) fs.copyFileSync(saved, base, fs.constants.COPYFILE_EXCL);
}
const directories = dir => {
  try {
    return fs.readdirSync(dir, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name);
  } catch {
    return [];
  }
};
// The Mods the native runtime loaded: enabled folders, Mod libraries without a manifest included.
function moveMods({ gameId, efmiMods, efmrMods, relocate, log }) {
  const moved = [];
  for (const item of shelves.items(efmiMods).filter(({ name }) => !/^DISABLED/i.test(name))) {
    const group = item.name;
    for (const name of directories(item.root).filter(item => !item.startsWith(".") && !/^DISABLED_/i.test(item))) {
      const source = path.join(item.root, name), target = path.join(shelves.newRoot(efmrMods, group, item.tab && item), name);
      if (fs.existsSync(target)) {
        log.warn(`[EFMR] Not moving ${group}/${name}: EFMR already has a folder of that name`);
        continue;
      }
      fs.mkdirSync(path.dirname(target), { recursive: true });
      move(source, target);
      try {
        relocate({ gameId, fromMods: efmiMods, toMods: efmrMods, fromDir: source, toDir: target });
      } catch (error) {
        // Without its saved states the Mod would start over, so it goes back to EFMI for the next attempt.
        log.warn(`[EFMR] Moving the saved states of ${group}/${name} failed, the Mod stays in EFMI:`, error.message);
        move(target, source);
        continue;
      }
      moved.push(`${group}/${name}`);
    }
  }
  return moved;
}
async function migrateLegacyNative({
  gameId = "endfield",
  efmiRoot,
  efmiMods,
  efmrRoot,
  assertStopped,
  install,
  restoreDx11,
  isDone,
  finish,
  relocate = relocateMod,
  log = console
}) {
  if (!hasLegacyNative(efmiRoot)) return { migrated: false };
  await assertStopped();
  let mods = [];
  if (!isDone()) {
    await install();
    moveSettings(efmiRoot, efmrRoot, log);
    mods = efmiMods ? moveMods({ gameId, efmiMods, efmrMods: path.join(efmrRoot, "Mods"), relocate, log }) : [];
    finish();
  }
  let restored = true;
  try {
    await restoreDx11();
  } catch (error) {
    restored = false;
    log.warn("[EFMR] EFMI keeps the native runtime until the next start:", error.message);
  }
  return { migrated: true, mods, restored };
}

// EFMR only runs on NVIDIA. As a default nobody picked it gives way to EFMI on another GPU; an unknown vendor changes
// nothing.
const fallsBackToEfmi = ({ current, picked, vendor }) => current === "efmr" && picked !== true && vendor !== "nvidia" && vendor !== "unknown";

module.exports = { migrateLegacyNative, hasLegacyNative, fallsBackToEfmi };
