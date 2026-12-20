"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const fs = require("node:fs");
const vm = require("node:vm");
const { createRequire } = require("node:module");
const { EventEmitter } = require("node:events");
const { parse } = require("@babel/parser");
const { contract, compile, nativeDrop } = require("../app/src/shared/ipc/contract.cjs");
const { main, overlay, push } = require("../app/src/shared/ipc/schema.cjs");
const { registerContract, windowScope } = require("../app/src/main/ipc/contract.cjs");
const root = path.resolve(__dirname, "../app/src");

function preload(scope, isolated = true) {
  const file = path.join(root, "preload", scope === "main" ? "index.js" : "overlay.js");
  const local = createRequire(file);
  const ipc = new EventEmitter(), events = {}, window = {}, sent = [];
  ipc.invoke = (channel, ...args) => ({ channel, args });
  ipc.send = (...args) => sent.push(["send", ...args]);
  ipc.sendSync = (...args) => sent.push(["sendSync", ...args]);
  window.addEventListener = (event, action) => { events[event] = action; };
  const electron = { ipcRenderer: ipc, contextBridge: { exposeInMainWorld(name, api) { window[name] = api; } } };
  const toolkit = { electronAPI: { ipcRenderer: ipc, webFrame: {}, webUtils: {}, process: {} } };
  vm.runInNewContext(fs.readFileSync(file, "utf8"), {
    window, process: { platform: "win32", contextIsolated: isolated },
    require: id => id === "electron" ? electron : id === "@electron-toolkit/preload" ? toolkit : local(id)
  });
  return { api: window.api || window.overlayApi, window, events, ipc, sent };
}

test("both preload surfaces expose only their own named methods, and callbacks never receive the event", () => {
  for (const scope of ["main", "overlay"]) {
    const { api, ipc, window } = preload(scope);
    const expected = new Set(contract.methods[scope].keys());
    if (scope === "main") expected.add("getPathForFile");
    assert.deepEqual(new Set(Object.keys(api)), expected);
    assert.equal(window.electron?.ipcRenderer, undefined);
    assert.equal(api.invoke, undefined);
    assert.equal(api.send, undefined);
    for (const [name, row] of contract.methods[scope]) {
      assert.equal(typeof api[name], "function", name);
      if (!row.receive) {
        const { channel, args } = api[name]();
        assert.equal(channel, row.channel, name);
        assert.equal(args.length, row[scope].count, name);
        continue;
      }
      const received = [], value = { sample: 1 };
      const remove = api[name]((...args) => received.push(args));
      const removePeer = api[name](() => {});
      ipc.emit(row.channel, { sender: ipc }, value);
      assert.deepEqual(received, [row.count ? [value] : []], name);
      remove();
      assert.equal(ipc.listenerCount(row.channel), 1, name);
      removePeer();
      assert.equal(ipc.listenerCount(row.channel), 0, name);
    }
  }
  assert.equal(preload("main", false).window.electron.ipcRenderer, undefined);
  const overlayApi = preload("overlay").api;
  for (const method of ["gameSetLoaderEnabled", "softwareUpdateAction", "devUnlock", "texturesOptimize", "getConfig"])
    assert.equal(overlayApi[method], undefined);
  assert.equal(preload("main").api.showSide, undefined);
  // These are receiver-only compatibility wires, never renderer capabilities.
  for (const name of ["selectEfmiPath", "notifyOverlayModsChanged"]) {
    assert.equal(preload("main").api[name], undefined);
    assert.equal(overlayApi[name], undefined);
  }
});

test("wire shapes preserve defaults, overlays, spread fields, arrays, task filters and synchronous drag", () => {
  const { api, ipc, events, sent } = preload("main");
  const side = preload("overlay").api;
  assert.deepEqual(api.getModDetails("c", "m"), { channel: "get-mod-details", args: [{ characterName: "c", modName: "m", refresh: false, gameId: undefined }] });
  assert.deepEqual(side.getModDetails("c", "m", false, "no"), { channel: "get-mod-details", args: [{ characterName: "c", modName: "m", refresh: false }] });
  assert.deepEqual(side.confirmModConflicts("c").args, [{ characterName: "c", overlay: true }]);
  assert.deepEqual(side.toggleMod("c", "m", true, { displace: 1 }).args, [{ characterName: "c", modName: "m", enabled: true, displace: false }]);
  assert.deepEqual(api.fixRunMod("c", "m").args, [{ characterName: "c", modName: "m", mode: "external", gameId: undefined }]);
  assert.deepEqual(side.fixRunMod("c", "m").args, [{ characterName: "c", modName: "m" }]);
  assert.deepEqual(api.syncModMarket("url", false, "g", { token: "test", serverUrl: "server" }).args,
    [{ serverUrl: "url", forceFullSync: false, gameId: "g", authToken: "test", authServerUrl: "server" }]);
  assert.deepEqual(api.updateCharacterSection("c", 7, { name: "new" }).args, [{ characterName: "c", sectionId: 7, name: "new" }]);
  assert.deepEqual(api.gameSelectFolder("title").args, ["title", {}]);
  assert.deepEqual(api.autoinstallSelectFolder("title").args, ["title", {}]);
  assert.deepEqual(api.persistBridgeList("g", { offset: 10 }).args, ["g", { offset: 10 }]);
  assert.deepEqual(api.setServerUrl("url").args, ["url", undefined]);
  assert.deepEqual(side.translateHotkeyNames(["x", "y"]).args, [["x", "y"]]);
  const progress = [], done = [];
  api.onPublishProgress(data => progress.push(data), "a");
  api.onPublishDone(data => done.push(data), "a");
  for (const value of ["legacy", { taskId: "b", data: "other" }, { taskId: "a", data: "ok" }]) {
    ipc.emit("dev:publish-progress", {}, value);
    ipc.emit("dev:publish-done", {}, value);
  }
  assert.deepEqual(progress, ["ok"]);
  assert.deepEqual(done, [{ taskId: "a", data: "ok" }]);
  events.dragstart();
  assert.equal(sent.length, 0);
  ipc.emit(nativeDrop.ready, {}, true);
  events.dragstart();
  events.dragend();
  assert.deepEqual(sent, [["sendSync", nativeDrop.drag, true], ["send", nativeDrop.drag, false]]);
});

test("receiver registration rejects missing, duplicate, wrong-direction and undeclared channels", () => {
  assert.throws(() => compile([main("a", "one"), main("b", "one")]), /Duplicate/);
  assert.throws(() => compile([main("a", "one"), push("a", "two")]), /Duplicate/);
  assert.throws(() => push("b", "two", "other"), /scope/);
  const registry = compile([main("a", "one", value => value), overlay("b", "two")]);
  const handlers = new Map();
  const ipcMain = Object.assign(new EventEmitter(), { handle: (wire, fn) => handlers.set(wire, fn) });
  const { handle, on } = ipcMain;
  for (const [action, reason] of [
    [() => {}, /Missing/],
    [() => ipcMain.handle("undeclared", () => {}), /Undeclared/],
    [() => ipcMain.handle("one", undefined), /Invalid IPC receiver/],
    [() => ipcMain.on("two", () => {}), /Undeclared/],
    [() => { ipcMain.handle("one", () => {}); ipcMain.handle("one", () => {}); }, /Duplicate/]
  ]) {
    assert.throws(() => registerContract(ipcMain, action, registry), reason);
    assert.equal(ipcMain.handle, handle);
    assert.equal(ipcMain.on, on);
  }
  const original = Error("specific service error");
  registerContract(ipcMain, () => {
    ipcMain.handle("one", (event, value) => [event, value]);
    ipcMain.handle("two", () => { throw original; });
  }, registry, event => event.senderFrame);
  const event = { senderFrame: "main" };
  assert.deepEqual(handlers.get("one")(event, 42), [event, 42]);
  assert.throws(() => handlers.get("one")(event), /Invalid IPC/);
  assert.throws(() => handlers.get("one")({ senderFrame: "overlay" }, 42), /Invalid IPC/);
  assert.throws(() => handlers.get("one")({ senderFrame: null }, 42), /Invalid IPC/);
  assert.throws(() => handlers.get("two")(event), /Invalid IPC/);
  assert.throws(() => handlers.get("two")({ senderFrame: "overlay" }), error => error === original);
  // The overlay of Arknights runs the manager's pages beside the overlay's controls: it may ask by either set.
  assert.deepEqual(handlers.get("one")({ senderFrame: "library" }, 7), [{ senderFrame: "library" }, 7]);
  assert.throws(() => handlers.get("one")({ senderFrame: "library" }), /Invalid IPC/, "still with the declared arguments");
  assert.throws(() => handlers.get("two")({ senderFrame: "library" }), error => error === original);
  assert.equal(windowScope({ sender: { mainFrame: {} }, senderFrame: {} }), null);
  assert.equal(windowScope({ senderFrame: null }), null);
});

test("the actual sender gate distinguishes main, overlay and side-panel frames and leaves service checks in place", () => {
  const make = () => ({ isDestroyed: () => false, webContents: { mainFrame: {} } });
  const mainWindowRef = make(), overlayWindow = make(), overlaySideWindow = make(), foreign = make();
  const frameEvent = win => ({ sender: win.webContents, senderFrame: win.webContents.mainFrame });
  const file = path.join(root, "main/ipc/contract.cjs");
  const module = { exports: {} };
  vm.runInNewContext(fs.readFileSync(file, "utf8"), {
    module, __dirname: path.dirname(file),
    require: id => id === "../desktop/windows.cjs" ? { mainWindowRef }
      : id === "../overlay/window.cjs" ? { overlayWindow, overlaySideWindow, overlayShowsLibrary: () => library } : createRequire(file)(id)
  });
  let library = false;
  const { windowScope: classify } = module.exports;
  assert.equal(classify(frameEvent(mainWindowRef)), "main");
  assert.equal(classify(frameEvent(overlayWindow)), "overlay");
  library = true;
  assert.equal(classify(frameEvent(overlayWindow)), "library", "the overlay that shows the manager's pages");
  assert.equal(classify(frameEvent(overlaySideWindow)), "overlay");
  library = false;
  assert.equal(classify(frameEvent(overlaySideWindow)), "overlay");
  assert.equal(classify(frameEvent(foreign)), null);
  assert.equal(classify({ ...frameEvent(mainWindowRef), senderFrame: {} }), null);
  const service = parse("(_, { wrongKey }) => true").program.body[0].expression;
  assert.throws(() => checkParams("game:update", service), /missing wrongKey/);
});

// Compare named payload keys to the destructuring the service actually
// performs. Opaque payloads and spread fields are supplied by the caller.
function checkParams(channel, handler) {
  const row = contract.requests.get(channel);
  assert.ok(row, "Missing request: " + channel);
  if (!handler.params || row.internal) return;
  const [, param] = handler.params;
  const payload = param?.type === "AssignmentPattern" ? param.left : param;
  for (const role of ["main", "overlay"]) {
    const binding = row[role];
    if (!binding) continue;
    if (handler.params.length > 2 && handler.params[2].type !== "RestElement")
      assert.equal(binding.count, handler.params.length - 1, channel);
    if (payload?.type !== "ObjectPattern") continue;
    const keys = payload.properties.filter(property => property.type === "ObjectProperty" &&
      property.value.type !== "AssignmentPattern").map(property => property.key.name);
    const sample = Object.fromEntries(keys.map(key => [key, key]));
    const [mapped] = binding.args(...Array(8).fill(sample));
    for (const key of keys) {
      // The overlay always addresses the current game.
      if (role === "overlay" && channel === "get-mod-details" && key === "gameId") assert.ok(!Object.hasOwn(mapped, key));
      else assert.ok(Object.hasOwn(mapped || {}, key), channel + " missing " + key);
    }
  }
}

// The production registration check sees dynamic handle() calls too. Pushes
// are conditional on user actions, so inspect their actual producer sites
// without firing up every downloader, installer, updater and native window.
test("outbound calls cover the push contract, direct handlers consume the mapped keys, and drag has a matching listener", () => {
  const pushes = new Set(), messages = new Set(), relays = new Set();
  function inspect(node, file) {
    const { callee, arguments: args } = node;
    const method = callee.property?.name;
    const [channel, value] = args;
    const ipcMain = (callee.object?.property || callee.object)?.name === "ipcMain";
    if (ipcMain && method === "handle" && channel.type === "StringLiteral") checkParams(channel.value, value);
    if (ipcMain && ["on", "removeListener"].includes(method) && channel.type === "StringLiteral") {
      assert.ok(contract.messages.has(channel.value), file + " " + channel.value);
      if (method === "on") messages.add(channel.value);
    }
    const relay = file.endsWith("/core/jobs.cjs") || file.endsWith("/market/pawchive.cjs");
    if (method !== "send" && !(relay && callee.name === "broadcast")) return;
    if (relay && method === "send" && channel.name === "channel") {
      assert.equal(args.length, 2);
      relays.add(file);
      return;
    }
    const names = channel.type === "StringLiteral" ? [channel.value]
      : channel.type === "BinaryExpression" && channel.operator === "+" && channel.left.name === "source"
        ? ["kemono", "pawchive"].map(source => source + channel.right.value) : [];
    assert.ok(names.length, "Unresolved push in " + file);
    for (const name of names) {
      const entry = contract.pushes.get(name);
      assert.ok(entry, file + " undeclared " + name);
      assert.equal(entry.count, args.length - 1, file + " " + name);
      const target = callee.object?.object?.name;
      if (["overlayWindow", "overlaySideWindow"].includes(target)) assert.ok(entry.overlay, name);
      if (["mainWin", "mainWindow"].includes(target)) assert.ok(entry.main || entry.internal, name);
      pushes.add(name);
    }
  }
  function walk(node, file) {
    if (!node || typeof node !== "object") return;
    if (node.type === "CallExpression" || node.type === "OptionalCallExpression") inspect(node, file);
    for (const child of Object.values(node)) if (child && typeof child === "object") walk(child, file);
  }
  for (const folder of ["main", "shared"]) {
    const dir = path.join(root, folder);
    for (const name of fs.readdirSync(dir, { recursive: true })) {
      if (!/\.[cm]?js$/.test(name)) continue;
      const text = fs.readFileSync(path.join(dir, name), "utf8");
      if (!/\b(?:send|ipcMain)\b/.test(text)) continue;
      const file = folder + "/" + name.replaceAll("\\", "/");
      walk(parse(text, { sourceType: "unambiguous", allowReturnOutsideFunction: true }).program, file);
    }
  }
  assert.equal(relays.size, 2);
  assert.deepEqual(pushes, new Set(contract.pushes.keys()));
  assert.deepEqual(messages, new Set(contract.messages.keys()));
});
