"use strict";

// Neverness to Everness on disk. Each region has its own launcher in the installation folder, and the client sits
// under Client, or under fhd\Client or hd\Client when the player chose another texture pack.
const path = require("node:path");
const fs = require("node:fs");
const programs = require("../installed-programs.cjs");
const PROCESS = "HTGame.exe";
const STEAM_APP = "4508340";
const REGIONS = [
  { region: "cn", launcher: "NTELauncher.exe", data: "NTE" },
  { region: "global", launcher: "NTEGlobalLauncher.exe", data: "NTEGlobal" },
  { region: "tw", launcher: "NTETWLauncher.exe", data: "NTETW" }
];
const LAUNCHERS = REGIONS.map(item => item.launcher);
// The launcher hands over to a program of its own that shows the window.
const LAUNCHER_PROCESSES = [...LAUNCHERS, "NTEGame.exe", "NTEGlobal.exe", "NTEGlobalGame.exe", "NTETWGame.exe"];
// Programs of the official launcher that start the client. Run directly, they refuse or drop the login.
const INNER = ["htgame.exe", "ntegame.exe", "nteglobalgame.exe", "ntetwgame.exe"];
const CLIENTS = ["Client", path.join("fhd", "Client"), path.join("hd", "Client")];
const HT = path.join("WindowsNoEditor", "HT");
const exists = file => !!file && fs.existsSync(file);
const modified = file => {
  try {
    return fs.statSync(file).mtimeMs;
  } catch {
    return 0;
  }
};
// The client folder in use: the one updated last when an earlier texture pack was left behind.
function clientFolder(root) {
  const folders = CLIENTS.map(name => path.join(root, name)).filter(folder => exists(path.join(folder, HT)));
  const updated = folder => modified(path.join(folder, HT, "Binaries", "Win64", PROCESS));
  return folders.sort((a, b) => updated(b) - updated(a))[0] || "";
}
function launcherIn(root) {
  if (!root) return "";
  return LAUNCHERS.flatMap(name => [path.join(root, name), path.join(root, path.parse(name).name, name)]).find(exists) || "";
}
// The installation folder for any file or folder in it.
function findRoot(file) {
  if (!file) return "";
  const folders = [];
  for (let folder = path.normalize(file); ; folder = path.dirname(folder)) {
    folders.push(folder);
    if (path.dirname(folder) === folder || folders.length > 9) break;
  }
  const client = folders.find(clientFolder);
  if (client) return /^f?hd$/i.test(path.basename(client)) ? path.dirname(client) : client;
  const launcher = folders.find(launcherIn);
  if (!launcher) return "";
  return LAUNCHERS.some(name => path.parse(name).name.toLowerCase() === path.basename(launcher).toLowerCase()) ? path.dirname(launcher) : launcher;
}
const findOfficialLauncher = file => launcherIn(findRoot(file));
function describe(gamePath) {
  const root = findRoot(gamePath), client = root && clientFolder(root);
  if (!client) return { found: false, root, region: "", version: "", paks: "", win64: "", launcher: launcherIn(root), process: PROCESS };
  const launcher = launcherIn(root);
  const known = REGIONS.find(item => item.launcher.toLowerCase() === path.basename(launcher).toLowerCase());
  let version = "";
  for (const { data } of known ? [known] : REGIONS) {
    try {
      version ||= /<ResVersion>\s*([^<\s]+)/i.exec(fs.readFileSync(path.join(root, data, "UserData", "Patcher", "PatcherSDK", "config.xml"), "utf8"))?.[1] || "";
    } catch { /* Not written before the first update. */ }
  }
  return {
    found: true, root, region: known?.region || "", version, launcher,
    paks: path.join(client, HT, "Content", "Paks"), win64: path.join(client, HT, "Binaries", "Win64"), process: PROCESS
  };
}
const isInnerExecutable = file => INNER.includes(path.win32.basename(String(file || "")).toLowerCase());
// The file QAQR starts and records: the region's launcher, whichever file of the game was picked.
const resolveGamePath = file => findOfficialLauncher(file) || (exists(file) && !isInnerExecutable(file) ? file : "");
function buildGamePathCandidates(steamFolder = programs.steamFolder) {
  const names = ["Neverness To Everness", "Hotta\\Neverness To Everness", "Perfect World Games\\Neverness To Everness", "PWGame\\Neverness To Everness", "NTE", "異環"];
  const roots = [...programs.DRIVES.flatMap(drive => [drive, path.join(drive, "Program Files")].flatMap(base => names.map(name => path.join(base, name)))), steamFolder(STEAM_APP)];
  return [...new Set(roots.filter(Boolean))].flatMap(root => LAUNCHERS.flatMap(name => [path.join(root, name), path.join(root, path.parse(name).name, name)]));
}

module.exports = { PROCESS, LAUNCHERS, LAUNCHER_PROCESSES, describe, findOfficialLauncher, isInnerExecutable, resolveGamePath, buildGamePathCandidates };
