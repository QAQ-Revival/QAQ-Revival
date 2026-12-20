"use strict";

// The Arknights category browser uses library operations and floating window controls.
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
