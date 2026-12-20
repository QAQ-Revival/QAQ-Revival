"use strict";

const { contextBridge, ipcRenderer } = require("electron");
const { bridge } = require("./bridge.cjs");

contextBridge.exposeInMainWorld("overlayApi", bridge("overlay", ipcRenderer));
