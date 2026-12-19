"use strict";

// One declaration per window.api method. Each group owns its wire names and
// the conversion from public arguments to the single payload the handler gets.
// No channel string or generic invoker crosses the context bridge.
const calls = {
  gameLoaderCapabilities: { channel: "game:loader-capabilities", request: refresh => ({ refresh: refresh === true }) },
  gameSetLoaderEnabled: { channel: "game:set-loader-enabled", request: ({ gameId, loaderId, enabled } = {}) => ({ gameId, loaderId, enabled }) },
  gameHotkeys: { channel: "game:hotkeys", request: (gameId, loader) => ({ gameId, loader }) },
  gameSetHotkey: { channel: "game:set-hotkey", request: ({ gameId, loader, id, key } = {}) => ({ gameId, loader, id, key }) }
};

function loaderBridge(ipcRenderer) {
  return Object.fromEntries(Object.entries(calls).map(([method, { channel, request }]) =>
    [method, (...args) => ipcRenderer.invoke(channel, request(...args))]));
}

function registerLoaderHandlers(ipcMain, actions) {
  for (const [method, { channel }] of Object.entries(calls)) {
    const action = actions[method];
    if (typeof action !== "function") throw Error("Missing loader IPC handler: " + method);
    ipcMain.handle(channel, (_event, payload) => action(payload));
  }
}

module.exports = { calls, loaderBridge, registerLoaderHandlers };
