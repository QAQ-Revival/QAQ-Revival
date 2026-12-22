const { ipcRenderer, contextBridge } = require("electron");
contextBridge.exposeInMainWorld("comparison", {
  init: () => ipcRenderer.invoke("ak-compare:init"),
  decide: keep => ipcRenderer.invoke("ak-compare:decision", keep),
  list: version => ipcRenderer.invoke("ak-compare:list", version),
  load: (version, item) => ipcRenderer.invoke("ak-compare:load", version, item),
  details: (left, right) => ipcRenderer.invoke("ak-compare:details", left, right)
});
