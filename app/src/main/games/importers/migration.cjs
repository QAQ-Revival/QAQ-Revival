"use strict";

// Earlier versions started the importers through the XXMI Launcher, whose own configuration held some of the choices.
// A game that still names that launcher takes them over once: where its importer is, which client it starts and with
// what. The launcher itself, its configuration and everything in its folder stay as they are.
const fs = require("node:fs");
const path = require("node:path");
const { IMPORTERS } = require("../../runtime/data-paths.cjs");
const { resolveXxmiRootFromLauncherPath } = require("../../install/paths.cjs");
const { writeAtomic } = require("../../install/mi-forks.cjs");
const { decode, editIni, iniValue, FOV } = require("../wuwa/tuning.cjs");
const { PROFILES, WUWA_TIERS, wuwaRoot } = require("./profiles.cjs");
const LEGACY = ["xxmiPath", "efmiPath", "loaderPath"];
const exists = file => !!file && fs.existsSync(file);
function readImporter(launcherRoot, name) {
  try {
    return JSON.parse(fs.readFileSync(path.join(launcherRoot, "XXMI Launcher Config.json"), "utf8").replace(/^\uFEFF/, "")).Importers?.[name]?.Importer || null;
  } catch {
    return null;
  }
}
// The tuning page kept the distance at which characters lose their Mods in the launcher as well as in the game.
function keepMeshDistance(gamePath, value) {
  const root = wuwaRoot(gamePath), file = root && path.join(root, "Client/Config/UserEngine.ini");
  if (!file || !Number.isFinite(value)) return;
  const user = decode(exists(file) ? fs.readFileSync(file) : null);
  if (iniValue(user.text, FOV) === null) writeAtomic(file, user.encode(editIni(user.text, { ConsoleVariables: { [FOV]: value } })));
}
function adopt(game, launcherRoot, importer, isUnusedDefault) {
  const folder = typeof importer.importer_folder === "string" && importer.importer_folder.trim() ? path.resolve(launcherRoot, importer.importer_folder) : "";
  if (exists(folder && path.join(folder, "Mods")) && (!game.modFolderPath || isUnusedDefault(game.modFolderPath, game.id))) game.modFolderPath = path.join(folder, "Mods");
  if (!game.gamePath && importer.game_folder) {
    game.gamePath = PROFILES[game.id].programs.map(name => path.resolve(launcherRoot, importer.game_folder, name)).find(exists) || "";
  }
  const words = importer.use_launch_options === true ? String(importer.launch_options || "").trim() : "";
  if (words && !String(game.launchArgs || "").trim()) game.launchArgs = words;
  if (importer.configure_game === false) game.adjustGameSettings = false;
  if (game.id === "wuthering-waves") {
    const tier = String(importer.resource_tier || "").toLowerCase();
    if (importer.resource_tier_warned === true && WUWA_TIERS.includes(tier)) game.wuwaResourceTier = tier;
    keepMeshDistance(game.gamePath, importer.mesh_lod_distance_lod_base_fov);
  }
}
// Words for the launcher's own command line, which now would go to the game.
const withoutLauncherWords = text => text.replace(/(?:^|\s)(?:--nogui|-n|--xxmi(?:=|\s+)\S+|-x\s+(?:EFMI|WWMI|GIMI|SRMI|ZZMI|XXMI))(?=\s|$)/gi, " ").trim();
// Changes the configuration in place and tells whether it did.
function migrateLauncherSettings(config, { isUnusedDefault, log = () => {} }) {
  let changed = false;
  for (const game of config.games || []) {
    const name = IMPORTERS[game.id];
    if (!Object.hasOwn(game, "modLoaderPath") && !(game.id === "endfield" && LEGACY.some(key => config[key]))) continue;
    const launcher = game.modLoaderPath || (game.id === "endfield" && LEGACY.map(key => config[key]).find(Boolean)) || "";
    const root = name && launcher ? resolveXxmiRootFromLauncherPath(launcher) : "", importer = root && readImporter(root, name);
    if (importer) {
      try {
        adopt(game, root, importer, isUnusedDefault);
      } catch (error) {
        log(`Settings of the XXMI Launcher for ${name} were only taken over in part:`, error.message);
      }
    }
    if (name && game.launchArgs) game.launchArgs = withoutLauncherWords(game.launchArgs);
    delete game.modLoaderPath;
    changed = true;
  }
  for (const key of [...LEGACY, "managedXxmiRoot"]) if (Object.hasOwn(config, key)) { delete config[key]; changed = true; }
  if (Object.hasOwn(config.randomLaunch || {}, "xxmi")) { delete config.randomLaunch.xxmi; changed = true; }
  return changed;
}
// Where people keep the XXMI Launcher.
function launcherRoots() {
  const roots = [process.env.APPDATA, process.env.LOCALAPPDATA].filter(Boolean).map(folder => path.join(folder, "XXMI Launcher"));
  for (const drive of ["C", "D", "E", "F", "G"]) for (const folder of ["XXMI", "XXMI Launcher", "mod\\xxmi"]) roots.push(path.join(`${drive}:\\`, folder));
  return roots;
}
// Takes the settings of a launcher found on this PC over into `game`, if it has a Mods folder for it.
function findLauncherSettings(game, { isUnusedDefault, roots = launcherRoots() }) {
  const before = game.modFolderPath;
  return roots.some(root => {
    const importer = readImporter(root, IMPORTERS[game.id]);
    if (importer) adopt(game, root, importer, isUnusedDefault);
    return game.modFolderPath !== before;
  });
}
module.exports = { migrateLauncherSettings, findLauncherSettings };
