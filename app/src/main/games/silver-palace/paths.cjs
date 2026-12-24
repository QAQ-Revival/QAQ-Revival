"use strict";

// Silver Palace on disk. The launcher keeps the game in a folder of its own beside itself:
// <launcher>\Silver Palace\SilverPalaceClient.exe, with the client proper under SilverPalace\.
const fs = require("node:fs");
const path = require("node:path");
const programs = require("../installed-programs.cjs");
const EXECUTABLE = "SilverPalaceClient.exe";
const PROCESS = "SilverPalaceClient-Win64-Shipping.exe";
const GAME_FOLDERS = ["Silver Palace", "Silver Palace BiliBili", "Silver Palace Epic"];
const LAUNCHERS = ["SilverPalaceLauncherCN", "SilverPalaceLauncherGlobal", "SilverPalaceLauncherBilibili"];
const isDirectory = file => {
  try {
    return fs.statSync(file).isDirectory();
  } catch {
    return false;
  }
};
const readText = file => {
  try {
    return fs.readFileSync(file, "utf8");
  } catch {
    return "";
  }
};
const holdsGame = folder => isDirectory(path.join(folder, "SilverPalace", "Content", "Paks"));
// The game's folder for any file or folder in it, or for the launcher beside it.
function findRoot(file) {
  if (!file) return "";
  let folder = path.normalize(file);
  for (let depth = 0; depth < 6; depth++) {
    if (holdsGame(folder)) return folder;
    for (const name of GAME_FOLDERS) for (const base of [folder, path.join(folder, "Game")]) if (holdsGame(path.join(base, name))) return path.join(base, name);
    const parent = path.dirname(folder);
    if (parent === folder) break;
    folder = parent;
  }
  return "";
}
function region(root) {
  if (/bilibili/i.test(path.basename(root))) return "bilibili";
  const recorded = /LaunchRegion\s*=\s*(\S+)/i.exec(readText(path.join(root, "SilverPalace", "Saved", "Env", "LaunchEnv.ini")))?.[1] || "";
  return !recorded ? "" : /^cn/i.test(recorded) ? "cn" : "global";
}
function describe(gamePath) {
  const root = findRoot(gamePath);
  if (!root) return { found: false, root: "", region: "", version: "", paks: "", win64: "", process: PROCESS };
  const paks = path.join(root, "SilverPalace", "Content", "Paks");
  return {
    found: true, root, region: region(root), paks,
    version: /version\s*:\s*(\S+)/i.exec(readText(path.join(paks, "version.txt")))?.[1] || "",
    win64: path.join(root, "SilverPalace", "Binaries", "Win64"),
    process: PROCESS
  };
}
// The file QAQR records for the game, whichever file of it the user picked.
function resolveGamePath(file) {
  const root = findRoot(file);
  const executable = root && path.join(root, EXECUTABLE);
  return executable && fs.existsSync(executable) ? executable : "";
}
function buildGamePathCandidates(installFolder = programs.installFolder) {
  const launchers = [...LAUNCHERS.map(name => installFolder(name)), ...programs.DRIVES.flatMap(drive => [drive, path.join(drive, "Program Files")].flatMap(base => LAUNCHERS.map(name => path.join(base, name))))];
  return [...new Set(launchers.filter(Boolean).flatMap(folder => [folder, path.join(folder, "Game")].flatMap(base => GAME_FOLDERS.map(name => path.join(base, name, EXECUTABLE)))))];
}

module.exports = { EXECUTABLE, PROCESS, LAUNCHERS, describe, resolveGamePath, buildGamePathCandidates };
