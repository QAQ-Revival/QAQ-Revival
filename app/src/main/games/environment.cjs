"use strict";

const path = require("path");
const fs = require("fs");
const coreLogger = require("../core/logger.cjs");
const gamesSettings = require("./settings.cjs");
function resolveActiveGameEnvRoot(gameId2 = gamesSettings.getActiveGameScopeId()) {
  try {
    const modsPath = gamesSettings.getModsPath(gameId2);
    if (!modsPath || !fs.existsSync(modsPath)) return null;
    const root = path.dirname(modsPath);
    const d3dxPath = path.join(root, "d3dx.ini");
    if (!fs.existsSync(d3dxPath)) return null;
    return {
      root,
      d3dxPath
    };
  } catch (e) {
    coreLogger.logger.warn("Failed to resolve active game env root for keypress bridge:", e?.message || e);
    return null;
  }
}
// The XXMI importer's folder of a game, also while another primary loader (EFMR) owns the game's Mods.
function resolveXxmiEnvRoot(gameId2 = gamesSettings.getActiveGameScopeId()) {
  const game = gamesSettings.getGameById(gameId2);
  if (!require("./definitions.cjs").currentPrimaryLoader(game || { id: gameId2 })?.dataRoot) return resolveActiveGameEnvRoot(gameId2);
  const modsPath = gamesSettings.getResolvedGamePaths(gameId2).folderModsPath;
  const root = modsPath && path.dirname(modsPath);
  return root && fs.existsSync(path.join(root, "d3dx.ini")) ? { root, d3dxPath: path.join(root, "d3dx.ini") } : null;
}
module.exports = {
  resolveActiveGameEnvRoot,
  resolveXxmiEnvRoot
};
