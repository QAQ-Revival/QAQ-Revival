"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { createPersistManager } = require("../app/src/main/persist/manager.cjs");
const store = require("../app/src/main/mods/store.cjs");
const runtime = require("../app/src/main/persist/runtime.cjs");
const stage = require("../app/src/main/imports/stage.cjs");

function fixture(t) {
  const base = path.resolve(__dirname, "../test-results");
  fs.mkdirSync(base, { recursive: true });
  const work = fs.mkdtempSync(path.join(base, "state-"));
  // EFMR's folder: it keeps the runtime's own saves beside the shared ones.
  const data = path.join(work, "data"), root = path.join(data, "EFMR"), mods = path.join(root, "Mods");
  const profile = path.join(work, "profile"), mod = path.join(mods, "洛茜", "DISABLED_Pack");
  process.env.QAQR_USER_DATA = profile;
  process.env.QAQR_DATA_DIR = data;
  const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); return file; };
  const cfg = { games: [{ id: "endfield", name: "Test" }], persistBridgeByGame: { endfield: { enabled: true } }, presets: [{ name: "Keep" }] };
  const api = {
    getGame: () => cfg.games[0], getModsPath: () => mods, getConfig: () => cfg, saveConfig: () => true,
    userData: profile, resolveMod: () => ({ modPath: mod }), characterName: (_, name) => name,
    describeSource: () => ({ characterName: "洛茜", modName: "Pack", iniPath: "body.ini" })
  };
  const manager = createPersistManager(api);
  const shared = write(path.join(root, "d3dx_user.ini"), "\ufeff; keep\r\n[Constants]\r\n$\\QAQM\\Persist\\Bridge_a1\\size = 1\r\n$\\other\\keep = 9\r\n$\\qaqm\\persist\\bridge_a1\\size = 3\r\n[Other]\r\nunchanged");
  write(path.join(root, "efmr.dll"), "runtime");
  const native = write(path.join(root, "efmr-user.ini"), "[Constants]\n$\\qaqm\\persist\\bridge_a1\\size = 4\n$\\other\\keep = 8\n");
  const cache = write(path.join(root, "qaqm/cache/qaqm_state_a1.ini"), "namespace=QAQM\\Persist\\Bridge_a1\n[Constants]\nglobal persist $size = 2\n");
  const ini = write(path.join(mod, "body.ini"), "; Persisted state is hosted by qaqm_state_a1.ini\n[Present]\n$\\QAQM\\Persist\\Bridge_a1\\size = 0\n");
  write(ini + ".qaqm-persistbak", "stale backup");
  write(path.join(mod, "body.efvk"), "shape = keep\n$\\QAQM\\Persist\\Bridge_a1\\size = 3\n");
  write(path.join(mod, "body.vkini"), "bridge script");
  write(path.join(mod, "ef-vulkan.mod"), "body.ini");
  write(path.join(mod, "parts.efpart"), "do not replace");
  write(path.join(mod, "presets/user.ini"), "[Constants]\nglobal persist $hair = 7\n");
  write(path.join(profile, "mod-persist-state.json"), JSON.stringify({ scopes: {
    "game:endfield": { "洛茜/Pack": { files: [{ relativeIniPath: "presets/user.ini", variables: { hair: 5 } }] } }
  } }));
  write(path.join(profile, "persist-state-backups/old/entries.json"), "old snapshot");
  const view = () => fs.readdirSync(mods, { recursive: true, withFileTypes: true }).filter(entry => entry.isFile()).map(e => {
    const file = path.join(e.parentPath, e.name);
    return [path.relative(mods, file), store.digest(fs.readFileSync(file)), fs.statSync(file).mtimeMs];
  });
  t.after(() => { store.close(); assert.equal(path.dirname(work), base); fs.rmSync(work, { recursive: true, force: true }); });
  return { work, data, api, manager, mods, profile, mod, ini, native, shared, cache, cfg, root, write, view };
}
const id = "bridge:qaqm_state_a1.ini";
test("one-time import preserves native edits, both legacy scopes and original bytes. Restoration round-trips both runtime layers", async t => {
  const f = fixture(t);
  const before = f.view(), original = [f.shared, f.native, f.cache].map(file => fs.readFileSync(file));
  await f.manager.prepare("endfield");
  const detail = await f.manager.mod("endfield", "洛茜", "Pack");
  assert.deepEqual(detail.entries.find(e => e.id === id).variables, [{ name: "size", value: "4", shared: "3" }]);
  assert.equal(detail.entries.find(e => e.kind === "legacy").variables[0].value, "5");
  const include = path.join(f.root, "qaqm/qaqm_persist_active.ini");
  assert.match(fs.readFileSync(include, "utf8"), /qaqm_state_a1.ini/);
  const writes = store.sql("SELECT total_changes() n").get().n;
  await f.manager.prepare("endfield");
  assert.equal(store.sql("SELECT total_changes() n").get().n, writes);
  assert.equal(store.sql("SELECT count(*) n FROM archive WHERE owner='profile'").get().n, 1);
  const { backupId } = await f.manager.remove("endfield", [id]);
  assert.match(fs.readFileSync(f.shared, "utf8"), /other\\keep = 9/);
  assert.doesNotMatch(fs.readFileSync(f.native, "utf8"), /bridge_a1/i);
  store.close();
  const restarted = createPersistManager(f.api);
  assert.ok(!(await restarted.list("endfield")).entries.some(e => e.id === id));
  await restarted.restore("endfield", backupId);
  [f.shared, f.native, f.cache].forEach((file, i) => assert.deepEqual(fs.readFileSync(file), original[i]));
  await restarted.setEnabled("endfield", false);
  assert.match(fs.readFileSync(include, "utf8"), /qaqm_state_a1.ini/);
  assert.deepEqual(f.view(), before);
  assert.equal(f.cfg.presets[0].name, "Keep");
});
test("an interrupted two-layer delete rolls back. A later concurrent save prevents restoration", async t => {
  const f = fixture(t);
  const original = fs.readFileSync(f.shared);
  const replace = runtime.replace;
  runtime.replace = (file, ...args) => {
    if (file === f.native) throw Error("simulated lock");
    replace(file, ...args);
  };
  try { await assert.rejects(f.manager.remove("endfield", [id]), /simulated lock/); }
  finally { runtime.replace = replace; }
  assert.deepEqual(fs.readFileSync(f.shared), original);
  const { backupId } = await f.manager.remove("endfield", [id]);
  const removed = fs.readFileSync(f.shared);
  fs.appendFileSync(f.native, "$\\qaqm\\persist\\bridge_a1\\size = 6\n");
  await assert.rejects(f.manager.restore("endfield", backupId));
  assert.deepEqual(fs.readFileSync(f.shared), removed);
  assert.match(fs.readFileSync(f.native, "utf8"), /size = 6/);
});
test("conflicting legacy saves are both recoverable and cannot be silently reset", async t => {
  const f = fixture(t);
  const second = f.write(path.join(f.root, "qaqm_cache/qaqm_state_a1.ini"), "namespace=QAQM\\Persist\\Bridge_a1\n[Constants]\nglobal persist $size = 7\n");
  const result = await f.manager.list("endfield");
  assert.equal(result.conflicts, 1);
  await assert.rejects(f.manager.remove("endfield", [id]));
  const hashes = store.sql("SELECT hash FROM archive WHERE name LIKE '%qaqm_state_a1.ini'").all();
  assert.equal(hashes.length, 2);
  for (const file of [second, f.cache]) assert(hashes.some(row => store.loadBytes(row.hash).equals(fs.readFileSync(file))));
});
test("new imports keep author declarations, recover legacy metadata outside Mods and never overwrite a conflicting package", async t => {
  const f = fixture(t);
  const source = path.join(f.work, "source");
  const code = "namespace = NewPack\n[Constants]\nglobal persist $part = 1\n";
  f.write(path.join(source, "main.ini"), code);
  f.write(path.join(source, "main.efvk"), "namespace = NewPack\n[Constants]\nglobal persist $nativeOnly = 2\nshape = 1");
  f.write(path.join(source, "main.ini.qaqm-persistbak"), "stale template");
  f.write(path.join(source, ".qaqr-preview.json"), '{"version":1,"image":"a.png"}');
  const destination = path.join(f.mods, "洛茜", "New");
  await f.manager.prepare("endfield");
  await stage.copyPackage(source, destination, f.mods);
  await f.manager.prepare("endfield", { dirs: [destination] });
  const entry = (await f.manager.list("endfield")).entries.find(e => e.namespace === "newpack");
  assert.deepEqual(entry.variables.map(v => v.name).sort(), ["nativeonly", "part"]);
  await assert.rejects(stage.copyPackage(source, destination, f.mods));
  assert.deepEqual(fs.readdirSync(destination).sort(), ["main.efvk", "main.ini"]);
  assert.equal(fs.readFileSync(path.join(destination, "main.ini"), "utf8"), code);
  assert.equal(store.get(store.owner(destination), "selection"), "a.png");
  assert.equal(fs.readdirSync(source).length, 4);
  assert.equal(fs.readdirSync(path.dirname(f.cache)).length, 1);
  const active = path.join(path.dirname(f.mod), "Pack");
  fs.renameSync(f.mod, active);
  await f.manager.prepare("endfield");
  assert.match(fs.readFileSync(path.join(f.root, "qaqm/qaqr_saved.ini"), "utf8"), /hair = 5/);
});

test("a Mod moved to another Mod root takes its saved states, values, bindings and preferences along", async t => {
  const { relocateMod, scopeOf } = require("../app/src/main/persist/relocate.cjs");
  const base = path.resolve(__dirname, "../test-results");
  fs.mkdirSync(base, { recursive: true });
  const work = fs.mkdtempSync(path.join(base, "relocate-"));
  t.after(() => { store.close(); assert.equal(path.dirname(work), base); fs.rmSync(work, { recursive: true, force: true }); });
  const data = path.join(work, "data"), efmi = path.join(data, "XXMI/EFMI"), efmr = path.join(data, "EFMR");
  const fromMods = path.join(efmi, "Mods"), toMods = path.join(efmr, "Mods");
  process.env.QAQR_USER_DATA = path.join(work, "profile");
  process.env.QAQR_DATA_DIR = data;
  const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); return file; };
  write(path.join(efmi, "d3dx.ini"), "[Include]\n");
  write(path.join(efmi, "d3dx_user.ini"), "[Constants]\n$\\qaqm\\persist\\bridge_a1\\size = 3\n$\\pack\\hair = 5\n$\\stay\\tone = 2\n");
  write(path.join(efmi, "qaqm/cache/qaqm_state_a1.ini"), "namespace=QAQM\\Persist\\Bridge_a1\n[Constants]\nglobal persist $size = 2\n");
  const from = path.join(fromMods, "洛茜", "Pack"), to = path.join(toMods, "洛茜", "Pack");
  write(path.join(from, "body.ini"), "; Persisted state is hosted by qaqm_state_a1.ini\nnamespace = Pack\n[Constants]\nglobal persist $hair = 1\n");
  write(path.join(fromMods, "洛茜", "DISABLED_Stay", "stay.ini"), "namespace = Stay\n[Constants]\nglobal persist $tone = 0\n");
  write(path.join(efmr, "d3dx.ini"), "[Include]\n");
  write(path.join(efmr, "efmr.dll"), "runtime");
  let current = fromMods;
  const cfg = { games: [{ id: "endfield", name: "Test" }], persistBridgeByGame: { endfield: { enabled: true } } };
  const manager = createPersistManager({
    getGame: () => cfg.games[0], getModsPath: () => current, getConfig: () => cfg, saveConfig: () => true,
    userData: path.join(work, "profile"), resolveMod: () => null, characterName: (_, name) => name,
    describeSource: () => ({ characterName: "洛茜", modName: "Pack" })
  });
  const values = async () => Object.fromEntries((await manager.list("endfield")).entries.filter(entry => entry.kind !== "legacy")
    .map(entry => [entry.id, entry.variables.map(variable => variable.name + "=" + variable.value).join(",")]));
  const before = await values();
  assert.deepEqual(before, { "bridge:qaqm_state_a1.ini": "size=3", "local:pack": "hair=5", "local:stay": "tone=2" });
  store.set(store.owner(from), "selection", "cover.png");
  const removed = await manager.remove("endfield", ["local:pack"]);
  await manager.restore("endfield", removed.backupId);

  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.renameSync(from, to);
  relocateMod({ gameId: "endfield", fromMods, toMods, fromDir: from, toDir: to });
  const old = scopeOf("endfield", fromMods), next = scopeOf("endfield", toMods);
  assert.equal(store.get(store.owner(to), "selection"), "cover.png");
  assert.equal(store.get(store.owner(from), "selection"), undefined);
  for (const table of ["bindings", "states"]) {
    assert.deepEqual(store.sql(`SELECT id FROM ${table} WHERE scope=? ORDER BY id`).all(old).map(row => row.id), ["local:stay"], table);
  }
  assert.deepEqual(store.sql("SELECT ns FROM layers WHERE scope=? ORDER BY ns").all(old).map(row => row.ns), ["stay"]);
  assert.equal(store.sql("SELECT count(*) n FROM history WHERE scope=?").get(old).n, 0);
  assert.equal(store.sql("SELECT count(*) n FROM history WHERE scope=?").get(next).n, 1);
  assert.equal(fs.readFileSync(path.join(efmr, "qaqm/cache/qaqm_state_a1.ini"), "utf8"), fs.readFileSync(path.join(efmi, "qaqm/cache/qaqm_state_a1.ini"), "utf8"));

  // EFMR has no d3dx_user.ini of its own: the values carried over still read the same.
  current = toMods;
  const after = await values();
  assert.deepEqual(after, { "bridge:qaqm_state_a1.ini": "size=3", "local:pack": "hair=5" });
  current = fromMods;
  assert.deepEqual(await values(), { "local:stay": "tone=2" });
});
