"use strict";

const { main, both, pass, pair } = require("./schema.cjs");

module.exports = [
  main("presetList", "preset:list"),
  main("presetCreate", "preset:create", (name, description, mods) => ({ name, description, mods })),
  main("presetDelete", "preset:delete", pass),
  main("presetUpdate", "preset:update", (presetId, name, description, mods) => ({ presetId, name, description, mods })),
  main("presetActivate", "preset:activate", pass),
  main("presetDeactivate", "preset:deactivate"),
  main("presetSnapshot", "preset:snapshot", pass),
  main("fixGetExePath", "fix:get-exe-path", (gameId) => ({ gameId })),
  main("fixRunAll", "fix:run-all", (mode = "external", gameId) => ({ mode, gameId })),
  main("fixRunCharacter", "fix:run-character", (characterName, mode = "external", gameId) => ({ characterName, mode, gameId })),
  both("fixRunMod", "fix:run-mod", (characterName, modName, mode = "external", gameId) => ({ characterName, modName, mode, gameId }), "fixRunMod", (characterName, modName) => ({ characterName, modName })),
  main("fixSelectCustomExe", "fix:select-custom-exe", (gameId) => ({ gameId })),
  both("resetCharacterIni", "persist-bridge-reset-character", pass),
  both("resetModIni", "persist-bridge-reset-mod", (characterName, modName) => ({ characterName, modName })),
  main("listModIniBackups", "ini-backup:list-mod", (characterName, modName) => ({ characterName, modName })),
  main("restoreModIniBackup", "ini-backup:restore-mod", (characterName, modName, stamp) => ({ characterName, modName, stamp })),
  main("clearPersistCache", "persist-bridge-clear-cache", pass),
  main("persistBridgeGames", "persist-bridge-games"),
  main("persistBridgeList", "persist-bridge-list", pair((gameId, options) => [gameId, options])),
  main("persistBridgeMod", "persist-bridge-mod", (gameId, characterName, modName, refresh = false) => ({ gameId, characterName, modName, refresh })),
  main("persistBridgeSetEnabled", "persist-bridge-set-enabled", (gameId, enabled) => ({ gameId, enabled })),
  main("persistBridgeExportLegacy", "persist-bridge-export-legacy", pass),
  main("persistBridgeRestore", "persist-bridge-restore", (gameId, id) => ({ gameId, id })),
  main("persistBridgeDelete", "persist-bridge-delete", (gameId, ids) => ({ gameId, ids })),
];
