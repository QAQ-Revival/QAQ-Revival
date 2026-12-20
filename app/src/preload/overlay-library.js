"use strict";

// The overlay of a game whose Mods the manager lists as its own pages do (Arknights): the
// manager's interface in a compact layout, with the overlay's own controls beside it.
const electron = require("electron");
const { bridge } = require("./bridge.cjs");

const api = {
  getPathForFile: (file) => {
    try { return electron.webUtils ? electron.webUtils.getPathForFile(file) : String(file?.path || ""); }
    catch { return ""; }
  },
  ...bridge("main", electron.ipcRenderer)
};
electron.contextBridge.exposeInMainWorld("api", api);
electron.contextBridge.exposeInMainWorld("overlayApi", bridge("overlay", electron.ipcRenderer));
