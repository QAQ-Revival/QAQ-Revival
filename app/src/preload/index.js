"use strict";
const electron = require("electron");
const { webFrame, webUtils, process: runtime } = require("@electron-toolkit/preload").electronAPI;
const { bridge } = require("./bridge.cjs");
const { nativeDrop } = require("../shared/ipc/contract.cjs");

// Keep the toolkit utilities. Its unrestricted IPC facade must not bypass
// the named methods and window permissions in the application contract.
const utilities = { webFrame, webUtils, process: runtime };

// Restore Chromium's own OLE target before its native internal drag loop starts.
// Explorer file drops otherwise use the native receiver in elevated windows.
if (process.platform === 'win32') {
  let nativeDropReady = false;
  electron.ipcRenderer.on(nativeDrop.ready, (_, ready) => { nativeDropReady = ready === true; });
  window.addEventListener('dragstart', () => { if (nativeDropReady) electron.ipcRenderer.sendSync(nativeDrop.drag, true); }, true);
  window.addEventListener('dragend', () => { if (nativeDropReady) electron.ipcRenderer.send(nativeDrop.drag, false); }, true);
}

const api = {
  getPathForFile: (file) => {
    try { return electron.webUtils ? electron.webUtils.getPathForFile(file) : String(file?.path || ''); }
    catch { return ''; }
  },
  ...bridge("main", electron.ipcRenderer)
};
if (process.contextIsolated) {
  try {
    electron.contextBridge.exposeInMainWorld("electron", utilities);
    electron.contextBridge.exposeInMainWorld("api", api);
  } catch (error) {
    console.error(error);
  }
} else {
  window.electron = utilities;
  window.api = api;
}
