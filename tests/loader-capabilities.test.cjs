"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { calls, registerLoaderHandlers } = require("../app/src/shared/ipc/loaders.cjs");
const { BUILTIN_GAMES } = require("../app/src/main/games/definitions.cjs");
const { createCapabilityQuery } = require("../app/src/main/system/capability-query.cjs");
const { EFMR_MARK } = require("../app/src/main/install/mi-forks.cjs");
const { createHash } = require("node:crypto");

test("preload and game handlers use the same wire names and payloads, without giving the renderer paths", async () => {
  const handlers = new Map(), sent = [], saved = [];
  const ipcMain = { handle(channel, action) {
    assert.ok(!handlers.has(channel));
    handlers.set(channel, action);
  } };
  const ipcRenderer = { invoke(channel, request) {
    sent.push([channel, request]);
    return handlers.get(channel)({}, request);
  } };
  // Run the real registration code without starting Electron or any game services.
  const window = {};
  const stubs = {
    electron: { ipcMain, ipcRenderer },
    "@electron-toolkit/preload": { electronAPI: {} },
    "./bridge.cjs": require("../app/src/preload/bridge.cjs"),
    "../shared/ipc/contract.cjs": require("../app/src/shared/ipc/contract.cjs"),
    "../system/capability-query.cjs": { createCapabilityQuery: () => ({
      read: refresh => ({ refresh }), invalidate: () => saved.push("invalidated")
    }) },
    "../games/settings.cjs": { getSettingsGame: id => ({ id }) },
    "../games/loader-hotkeys.cjs": { status: (gameId, loader) => ({ gameId, loader }), set: (...args) => saved.push(args) },
    "../install/xxmi.cjs": { isBusy: () => false },
    "../mods/loaders.cjs": { setEnabled: (...args) => saved.push(args) }
  };
  function load(file) {
    const module = { exports: {} };
    vm.runInNewContext(fs.readFileSync(path.join(__dirname, "../app/src", file), "utf8"), {
      module, process: {}, window, require: id => id.endsWith("/shared/ipc/loaders.cjs")
        ? { registerLoaderHandlers } : stubs[id] || {}
    });
    return module.exports;
  }
  load("main/ipc/games.cjs").registerIpc();
  load("preload/index.js");
  const api = window.api;
  for (const [name, { channel }] of Object.entries(calls)) {
    assert.equal(typeof api[name], "function", name);
    assert.ok(handlers.has(channel), channel);
  }
  assert.equal((await api.gameLoaderCapabilities({ installRoot: "ignored" })).refresh, false);
  assert.equal((await api.gameLoaderCapabilities(true)).refresh, true);
  await api.gameSetLoaderEnabled({ gameId: "endfield", loaderId: "efmr", enabled: false });
  assert.equal((await api.gameHotkeys("endfield", "eff")).loader, "eff");
  await api.gameSetHotkey({ gameId: "endfield", loader: "eff", id: "reload", key: null });
  assert.deepEqual(sent, [
    ["game:loader-capabilities", { refresh: false }], ["game:loader-capabilities", { refresh: true }],
    ["game:set-loader-enabled", { gameId: "endfield", loaderId: "efmr", enabled: false }],
    ["game:hotkeys", { gameId: "endfield", loader: "eff" }],
    ["game:set-hotkey", { gameId: "endfield", loader: "eff", id: "reload", key: null }]
  ]);
  assert.deepEqual(saved, [["endfield", "efmr", false], "invalidated", ["endfield", "eff", "reload", null]]);
});

test("a shared background query reports installed evidence independently of package, log and switch", async t => {
  const parent = path.resolve(__dirname, "../test-results");
  fs.mkdirSync(parent, { recursive: true });
  const root = fs.mkdtempSync(path.join(parent, "capabilities-"));
  t.after(() => {
    assert.equal(path.dirname(fs.realpathSync(root)), fs.realpathSync(parent));
    fs.rmSync(root, { recursive: true, force: true });
  });
  function write(name, bytes) {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes);
  }
  function runtime(n) {
    const buffer = Buffer.alloc(24);
    buffer.writeUInt32LE(0xfeef04bd);
    buffer.writeUInt32LE(0x10001, 8);
    buffer.writeUInt32LE(n, 12);
    return Buffer.concat([buffer, EFMR_MARK]);
  }
  const sha = value => createHash("sha256").update(value).digest("hex");
  write("local-components/efmr/component.json", JSON.stringify({
    source: "https://github.com/QAQ-Revival/EFMR", sourceCommit: "c".repeat(40), version: "1.1.0.262",
    backend: "vulkan-native", vendor: "nvidia", files: { "efmr.dll": sha(runtime(262)), "EFMRLoader.exe": sha("loader") }
  }));
  write("local-components/efmr/efmr.dll", runtime(262));
  write("local-components/efmr/EFMRLoader.exe", "loader");
  write("profile/config.json", JSON.stringify({ activeGameId: "endfield", clientId: "privateTestData",
    games: [{ id: "endfield", primaryLoader: "efmr", disabledLoaders: ["efmr"] }] }));
  write("data/EFMR/efmr.log", "EFMR ready 1.1.0.262 cccccccccccc\nprivateTestData\n");
  write("data/EFMR/efmr.dll", runtime(261));
  write("data/EFMR/EFMRLoader.exe", "loader");
  write("data/EFF/eff.dll", "no version");
  const query = createCapabilityQuery(() => ({
    installRoot: root, dataRoot: path.join(root, "data"), userData: path.join(root, "profile")
  }));
  const first = query.read();
  assert.equal(query.read(), first);
  const result = await first;
  assert.equal(await query.read(), result);
  assert.doesNotMatch(JSON.stringify(result), /privateTestData|efmr\.log|[A-Z]:\\/i);
  const find = (matrix, id) => matrix.games.find(game => game.id === "endfield").loaders.find(item => item.id === id);
  const efmr = find(result, "efmr");
  assert.equal(efmr.version, "1.1.0.261");
  assert.equal(efmr.packages[0].version, "1.1.0.262");
  assert.equal(efmr.matchesPackage, false);
  assert.equal(efmr.runtimeMatchesPackage, false);
  assert.equal(efmr.loaderMatchesPackage, true);
  assert.equal(efmr.enabled, false);
  assert.equal(efmr.rows.find(row => row.id === "cameraPad").state, "supported");
  assert.equal(find(result, "eff").rows[0].state, "unknown");
  assert.equal(find(result, "efmi").rows[0].state, "missing");
  for (const game of BUILTIN_GAMES) {
    const entries = result.games.find(row => row.id === game.id).loaders;
    for (const loader of game.loaders) {
      const row = entries.find(item => item.id === loader.id);
      assert.deepEqual(row.rows.map(item => item.id), loader.capabilities.features.map(item => item.id));
    }
  }
  write("data/EFMR/efmr.dll", runtime(262));
  const next = find(await query.read(true), "efmr");
  assert.equal(next.matchesPackage, true);
  for (const feature of ["dollyZoom", "slotOutline"]) {
    assert.equal(efmr.rows.find(row => row.id === feature).state, "outdated");
    assert.equal(next.rows.find(row => row.id === feature).state, "supported");
  }
  assert.equal(next.rows.find(row => row.id === "squadWeather").state, "supported");
  assert.equal(next.rows.find(row => row.id === "squadGlobalWetness").state, "outdated");
  write("data/EFMR/efmr.dll", runtime(263));
  const updated = find(await query.read(true), "efmr");
  assert.equal(updated.rows.find(row => row.id === "squadGlobalWetness").state, "supported");
  assert.equal(updated.packages[0].version, "1.1.0.262", "the installed DLL decides, independently of the older package and log");
});
