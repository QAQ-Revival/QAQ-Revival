"use strict";

const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { contract } = require("../../shared/ipc/contract.cjs");

const renderer = path.resolve(__dirname, "../../renderer");
const overlayPages = new Set(["index.html", "side-panel.html"].map(page =>
  pathToFileURL(path.join(renderer, "overlay", page)).href));

function windowScope(event) {
  const { sender, senderFrame } = event;
  if (!senderFrame || senderFrame !== sender?.mainFrame) return null;
  const main = require("../desktop/windows.cjs").mainWindowRef;
  if (main && !main.isDestroyed() && sender === main.webContents) return "main";
  const { overlayWindow, overlaySideWindow, overlayShowsLibrary } = require("../overlay/window.cjs");
  // The overlay of Arknights runs the manager's own pages beside the overlay's controls.
  if (overlayWindow && !overlayWindow.isDestroyed() && sender === overlayWindow.webContents && overlayShowsLibrary?.()) return "library";
  if ([overlayWindow, overlaySideWindow].some(win => win && !win.isDestroyed() && sender === win.webContents)) return "overlay";
  // An independent offscreen overlay also loads the bundled overlay page.
  if (overlayPages.has(senderFrame.url) && require("electron").BrowserWindow.fromWebContents(sender)) return "overlay";
  return null;
}

// Existing modules register synchronously on Electron's singleton. Interpose
// only during that block, restoring the exact methods (including inherited
// ones) before any window is created. Keep the original event and all service
// validation, return values and exceptions intact.
function registerContract(ipcMain, register, registry = contract, scopeOf = windowScope) {
  const restore = [], seen = new Set();
  function bind(method, table) {
    const original = ipcMain[method];
    const own = Object.hasOwn(ipcMain, method);
    restore.push(() => { if (own) ipcMain[method] = original; else delete ipcMain[method]; });
    ipcMain[method] = function (channel, action) {
      const row = table.get(channel);
      if (!row || row.perWindow) throw Error("Undeclared IPC " + method + ": " + channel);
      if (typeof action !== "function") throw Error("Invalid IPC receiver: " + channel);
      if (seen.has(channel)) throw Error("Duplicate IPC receiver: " + channel);
      seen.add(channel);
      return original.call(this, channel, function (event, ...args) {
        // Electron supplies senderFrame even if the sending frame has since
        // disappeared (null). Direct in-process calls have no such property.
        if (event && "senderFrame" in event) {
          const scope = scopeOf(event);
          // A window with both sets of methods asks by either; the request matches one of them.
          const binding = scope === "library" ? [row.overlay, row.main].find(item => item && item.count === args.length) || row.overlay || row.main : scope && row[scope];
          const allowed = row.internal ? scope === "main" || scope === "library" : !!binding;
          if (!allowed || args.length !== (binding?.count ?? row.count)) {
            if (row.message) return;
            throw Error("Invalid IPC request: " + channel);
          }
        }
        if (method !== "handle" || channel.startsWith("logs:") || registry !== contract) return action.call(this, event, ...args);
        const run = () => require("../core/operation-log.cjs").observe(channel, args, () => action.call(this, event, ...args));
        // Folders are moving while an older library is sorted into tabs.
        const moving = row.library && require("../characters/libraries.cjs").pending();
        return moving ? moving.then(run) : run();
      });
    };
  }
  try {
    bind("handle", registry.requests);
    bind("on", registry.messages);
    register();
    for (const table of [registry.requests, registry.messages]) {
      for (const row of table.values()) {
        if (!row.perWindow && !seen.has(row.channel)) throw Error("Missing IPC receiver: " + row.channel);
      }
    }
  } finally {
    for (const reset of restore) reset();
  }
}

module.exports = { registerContract, windowScope };
