"use strict";

const { contract } = require("../shared/ipc/contract.cjs");

// Each exposed function closes over exactly one channel. No renderer
// argument can name a channel, receive an Electron event or remove a peer.
function bridge(scope, ipcRenderer) {
  const api = {};
  for (const [name, row] of contract.methods[scope]) {
    const { channel, receive } = row;
    if (receive) {
      api[name] = (callback, ...options) => {
        const listener = (_event, value) => {
          const args = receive(value, ...options);
          if (args) callback(...args);
        };
        ipcRenderer.on(channel, listener);
        return () => ipcRenderer.removeListener(channel, listener);
      };
    } else {
      const binding = row[scope];
      api[name] = (...input) => {
        const args = binding.args(...input);
        if (!Array.isArray(args) || args.length !== binding.count) throw Error("Invalid IPC arguments: " + name);
        return ipcRenderer.invoke(channel, ...args);
      };
    }
  }
  return api;
}

module.exports = { bridge };
