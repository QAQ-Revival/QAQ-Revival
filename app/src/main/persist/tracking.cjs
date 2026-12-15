"use strict";

const configStore = require("../config/store.cjs");
const gamesSettings = require("../games/settings.cjs");
function isPersistBridgeEnabled(gameId = gamesSettings.getActiveGameScopeId()) {
  return configStore.currentConfig.persistBridgeByGame?.[gameId]?.enabled === true;
}
module.exports = { isPersistBridgeEnabled };
