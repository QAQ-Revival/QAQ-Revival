"use strict";

const path = require("path");
const fs = require("fs");
function readRegistryValue(keyPath, valueName) {
  try {
    const {
      execSync
    } = require("child_process");
    const output = execSync(`reg query "${keyPath}" /v "${valueName}"`, {
      encoding: "utf8",
      stdio: ["pipe", "pipe", "pipe"]
    });
    const match = output.match(/REG_SZ\s+(.+)/);
    return match ? match[1].trim() : null;
  } catch {
    return null;
  }
}
function buildHonkaiStarRailGamePathCandidates() {
  const candidates = [];
  const addCandidate = candidate => {
    const normalized = String(candidate || "").trim();
    if (normalized && !candidates.includes(normalized)) candidates.push(normalized);
  };
  const registryKeys = ["HKCU\\SOFTWARE\\miHoYo\\HYP\\1_1\\hkrpg_cn", "HKCU\\SOFTWARE\\miHoYo\\HYP\\1_1\\hkrpg_global", "HKCU\\SOFTWARE\\Cognosphere\\HYP\\1_1\\hkrpg_global", "HKCU\\SOFTWARE\\Cognosphere\\HYP\\1_1\\hkrpg_os"];
  registryKeys.forEach(registryKey => {
    const regInstall = readRegistryValue(registryKey, "GameInstallPath");
    if (regInstall) addCandidate(path.join(regInstall, "StarRail.exe"));
  });
  for (const drive of ["G", "C", "D", "E", "F"]) {
    addCandidate(`${drive}:\\miHoYo Launcher\\games\\Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\miHoYo Launcher\\games\\Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\miHoYo Launcher\\games\\Honkai Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\miHoYo Launcher\\games\\Honkai Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\HoYoPlay\\games\\Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\HoYoPlay\\games\\Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\HoYoPlay\\games\\Honkai Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\HoYoPlay\\games\\Honkai Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\Honkai Star Rail\\Games\\StarRail.exe`);
    addCandidate(`${drive}:\\Star Rail\\Games\\StarRail.exe`);
    addCandidate(`${drive}:\\Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\Honkai Star Rail Game\\StarRail.exe`);
    addCandidate(`${drive}:\\Honkai Star Rail Games\\StarRail.exe`);
    addCandidate(`${drive}:\\崩坏星穹铁道\\StarRail.exe`);
    addCandidate(`${drive}:\\崩坏：星穹铁道\\StarRail.exe`);
  }
  addCandidate("C:\\Program Files\\HoYoPlay\\games\\Star Rail Game\\StarRail.exe");
  addCandidate("C:\\Program Files\\HoYoPlay\\games\\Star Rail Games\\StarRail.exe");
  addCandidate("C:\\Program Files\\HoYoPlay\\games\\Honkai Star Rail Game\\StarRail.exe");
  addCandidate("C:\\Program Files\\HoYoPlay\\games\\Honkai Star Rail Games\\StarRail.exe");
  addCandidate("C:\\Program Files (x86)\\HoYoPlay\\games\\Star Rail Game\\StarRail.exe");
  addCandidate("C:\\Program Files (x86)\\HoYoPlay\\games\\Star Rail Games\\StarRail.exe");
  addCandidate("C:\\Program Files (x86)\\HoYoPlay\\games\\Honkai Star Rail Game\\StarRail.exe");
  addCandidate("C:\\Program Files (x86)\\HoYoPlay\\games\\Honkai Star Rail Games\\StarRail.exe");
  return candidates;
}
const buildGenshinGamePathCandidates = () => require("./genshin/catalog.cjs").buildGamePathCandidates(readRegistryValue, []);
// The games QAQR starts by itself know their own folders and accept any file of theirs.
const CLIENTS = {
  "neverness-to-everness": () => require("./neverness/paths.cjs"),
  "silver-palace": () => require("./silver-palace/paths.cjs"),
  "azur-promilia": () => require("./promilia/paths.cjs")
};
const buildClientPathCandidates = () => Object.fromEntries(Object.entries(CLIENTS).map(([id, paths]) => [id, paths().buildGamePathCandidates()]));
// The path to record for the file a user picked or a search found: "" when it is not one the game can start from.
const resolveGamePath = (gameId, file) => CLIENTS[gameId] ? CLIENTS[gameId]().resolveGamePath(file) : file;
module.exports = {
  buildClientPathCandidates,
  resolveGamePath,
  readRegistryValue,
  buildHonkaiStarRailGamePathCandidates,
  buildEndfieldGamePathCandidates: require("./official-launcher.cjs").buildEndfieldGamePathCandidates,
  buildGenshinGamePathCandidates
};
