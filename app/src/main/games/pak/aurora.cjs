"use strict";

// Aurora (https://github.com/Daturaxoxo/Aurora), the loader Silver Palace's Pak Mods run on. Its licence allows
// neither repackaging nor taking the engine out of it, so QAQR starts the copy the player installed and ships none.
const fs = require("node:fs");
const path = require("node:path");
const programs = require("../installed-programs.cjs");
const PAGE = "https://github.com/Daturaxoxo/Aurora/releases/latest";
const EXECUTABLE = "Aurora.exe";
const isFile = file => {
  try {
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
// The installer records its folder; a portable copy has to be picked.
function find(installFolder = programs.installFolder) {
  const folder = installFolder("Aurora");
  const file = folder && path.join(folder, EXECUTABLE);
  return file && isFile(file) ? file : "";
}
// A quick start opens no window of Aurora's. It runs the game Aurora has selected, from the folder it has on record,
// so both are set beforehand; nothing else in its settings changes, and it need never have been opened. Not to be
// called while Aurora runs: it keeps its settings in memory.
function selectGame(id, gameRoot, appData = process.env.APPDATA || "") {
  const file = path.join(appData, "Aurora", "UserData", "config.json");
  let config = {};
  try {
    config = JSON.parse(fs.readFileSync(file, "utf8"));
  } catch (error) {
    // A file that is there but cannot be read holds the player's settings.
    if (error.code !== "ENOENT") throw error;
  }
  const games = { ...config.games }, profile = { ...games[id] };
  if (config.selected_game === id && profile.game_path === gameRoot) return;
  games[id] = { ...profile, game_path: gameRoot };
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file + ".qaqr", JSON.stringify({ ...config, selected_game: id, games }, null, 2));
  fs.renameSync(file + ".qaqr", file);
}
module.exports = { PAGE, EXECUTABLE, find, selectGame };
