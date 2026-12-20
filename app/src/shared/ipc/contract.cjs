"use strict";

const { main } = require("./schema.cjs");
const { calls } = require("./loaders.cjs");

// These internal wires have no window.api method. Native drag is installed
// per window after registration, with its own sender and frame checks.
const nativeDrop = { ready: "files:native-drop-ready", drag: "files:internal-drag" };
const declarations = [
  ...require("./desktop.cjs"),
  ...require("./games.cjs"),
  ...Object.entries(calls).map(([name, call]) => main(name, call.channel, call.request)),
  ...require("./mods.cjs"),
  ...require("./presets.cjs"),
  ...require("./overlay.cjs"),
  ...require("./market.cjs"),
  ...require("./downloads.cjs"),
  ...require("./install.cjs"),
  ...require("./developer.cjs"),
  { channel: nativeDrop.ready, receive: true, count: 1, internal: true },
  { channel: nativeDrop.drag, message: true, count: 1, perWindow: true, internal: true },
  // Old main-process receivers retained for compatibility, never published.
  { channel: "select-efmi-path", internal: true, count: 0 },
  { channel: "notify-overlay-mods-changed", message: true, internal: true, count: 1 }
];

function compile(rows) {
  const requests = new Map(), messages = new Map(), pushes = new Map();
  const methods = { main: new Map(), overlay: new Map() };
  for (const row of rows) {
    const { channel } = row;
    // A push and a request can share a wire name (jobs:log).
    const table = row.receive ? pushes : row.message ? messages : requests;
    if (!channel || table.has(channel) || (!row.receive && (requests.has(channel) || messages.has(channel))))
      throw Error("Duplicate or missing IPC channel: " + channel);
    if (!row.internal && !row.main && !row.overlay) throw Error("Missing IPC scope: " + channel);
    table.set(channel, row);
    for (const scope of ["main", "overlay"]) {
      const binding = row[scope];
      if (!binding) continue;
      if (!binding.name || methods[scope].has(binding.name))
        throw Error("Duplicate or missing preload API: " + scope + "." + binding.name);
      methods[scope].set(binding.name, row);
    }
  }
  return { requests, messages, pushes, methods };
}

const contract = compile(declarations);
module.exports = { contract, compile, nativeDrop };
