"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const Module = require("node:module");
const main = path.resolve(__dirname, "../app/src/main");
const effIni = "[Mod]\nformat=3\nid=Demo\n";
function fixture(t, active = "efmr") {
  const temp = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(temp, "qaqr-import-route-"));
  const data = path.join(root, "data"), profile = path.join(root, "profile");
  const original = Module._load;
  const old = [process.env.QAQR_USER_DATA, process.env.QAQR_DATA_DIR];
  process.env.QAQR_USER_DATA = profile;
  process.env.QAQR_DATA_DIR = data;
  const handlers = new Map(), persisted = [], links = [], events = [];
  const electron = { app: { getPath: () => profile, getAppPath: () => root, isPackaged: false },
    ipcMain: { handle: (id, fn) => handlers.set(id, fn) }, BrowserWindow: { getAllWindows: () => [] } };
  const roots = { efmr: path.join(data, "EFMR/Mods"), efmi: path.join(data, "CustomEFMI/Mods"), eff: path.join(data, "EFF/Mods") };
  const game = { id: "endfield", primaryLoader: active, modFolderPath: roots.efmi };
  const settings = {
    getActiveGameScopeId: () => game.id, getGameById: () => game, getModsPath: () => roots[game.primaryLoader],
    getResolvedGamePaths: () => ({ folderModsPath: roots.efmi, modsPath: settings.getModsPath() }),
    getModsPathStatus: () => ({ ok: true, modsPath: settings.getModsPath() })
  };
  const directories = {
    getCanonicalCharacterConfigKey: name => name,
    resolveCanonicalCharacterInstallTarget(name, id, { ensure = true } = {}) {
      const dir = path.join(settings.getModsPath(), name);
      if (ensure) fs.mkdirSync(dir, { recursive: true });
      return { characterName: name, characterPath: dir };
    }
  };
  const mocks = {
    "../games/settings.cjs": settings, "../characters/directories.cjs": directories,
    "../characters/catalog.cjs": { normalizeCharacterFolderKey: value => value.toLowerCase() },
    "../characters/hidden.cjs": { isCharacterHidden: name => name === "Hidden", assertCharacterVisible() {} },
    "../characters/organization.cjs": { organizeLegacyCharacterFoldersIfNeeded() {}, getKnownCharacterDisplayName: () => null },
    "../games/neverness/loader.cjs": { isNevernessGame: () => false },
    "../games/neverness/paks.cjs": { getNevernessPakExt: () => null },
    "../games/environment.cjs": { resolveActiveGameEnvRoot: () => ({ root: path.dirname(settings.getModsPath()) }) },
    "../mods/appearance.cjs": { extractRequestedAppearanceTarget: () => ({}), assignInstalledModAppearance: () => ({ sectionId: "base" }) },
    "../mods/conflicts.cjs": { clearConflictCache() {} },
    "../mods/source-links.cjs": { recordSourceUrl: (_, dirs) => links.push(...[dirs].flat()) },
    "../overlay/keypress.cjs": { ensureKeypressBridgeForActiveGame() {} },
    "../persist/service.cjs": { prepare(_, { dirs }) { persisted.push(...dirs); } },
    "../persist/tracking.cjs": { isPersistBridgeEnabled: () => true },
    "../desktop/notifications.cjs": { notifyCharacterListChanged() {}, notifyAllModWindowsChanged() {} },
    "../desktop/windows.cjs": {}, "../install/managed.cjs": {}, "../install/paths.cjs": {},
    "../core/logger.cjs": { logger: { info() {}, warn() {}, error() {}, event(...data) { events.push(data); } } }
  };
  Module._load = function(name, ...args) {
    if (name === "electron") return electron;
    if (Object.hasOwn(mocks, name)) return mocks[name];
    return original.call(this, name, ...args);
  };
  t.after(() => {
    Module._load = original;
    for (const file of Object.keys(require.cache)) if (file.startsWith(main + path.sep)) delete require.cache[file];
    for (const [i,name] of ["QAQR_USER_DATA","QAQR_DATA_DIR"].entries()) {
      if (old[i] === undefined) delete process.env[name];
      else process.env[name] = old[i];
    }
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true, force: true });
  });
  function write(name, text = "test") {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
    return file;
  }
  write("data/EFF/eff.dll");
  const eff = require(path.join(main, "games/endfield/eff.cjs")).createEffService({ storageRoot: path.dirname(roots.eff) });
  require(path.join(main, "mods/loaders.cjs")).register(game.id, "eff", eff);
  require(path.join(main, "imports/batch.cjs")).registerIpc();
  const local = require(path.join(main, "imports/local.cjs"));
  const batch = async items => (await handlers.get("batch:add-mods")({ sender: { send() {} } }, {
    items: items.map(item => ({ characterName: "Operator", modName: path.basename(item.filePath), ...item }))
  })).results;
  const source = name => path.join(root, name);
  return { write, roots, game, batch, local, persisted, links, source, events };
}

test("multi-Mod imports and shared controllers follow the chosen parked primary", async t => {
  const f = fixture(t);
  f.write("multi/A/a.ini");
  f.write("multi/B/b.ini");
  f.write("set/C/c.ini", "[Present]\n$\\Shared\\enabled = 1");
  f.write("set/panel.ini", "namespace = Shared\n[Constants]\nglobal $enabled = 0");
  const result = await f.batch([
    { filePath: f.source("multi"), installAsMultipleMods: true, loader: "efmi" },
    { filePath: f.source("set/C"), importPlanRoot: f.source("set"), loader: "efmi" }
  ]);
  assert(result.every(r => r.success), JSON.stringify(result));
  for (const name of ["A/a.ini", "B/b.ini", "C/c.ini", "set/panel.ini"]) {
    assert(fs.existsSync(path.join(f.roots.efmi, "Operator", name)), name);
  }
  assert(!fs.existsSync(f.roots.efmr));
  assert.deepEqual(f.persisted, []);
});

test("integrated targeting preserves hidden and disabled entries, including loose author files", async t => {
  const f = fixture(t, "efmi");
  f.write("Pack/Mods/Hidden/A/a.ini");
  f.write("Pack/Mods/Operator/DISABLED_B/b.ini");
  f.write("Pack/Mods/Operator/info.txt");
  const [result] = await f.batch([{ filePath: f.source("Pack"), expectedIntegratedPackage: true, loader: "efmr" }]);
  assert(result.success, result.error);
  for (const name of ["Hidden/DISABLED_A/a.ini", "Operator/DISABLED_B/b.ini", "Operator/info.txt"]) {
    assert(fs.existsSync(path.join(f.roots.efmr, name)), name);
  }
  assert(!fs.existsSync(f.roots.efmi));
  assert.deepEqual(f.persisted, []);
  assert.deepEqual(f.links.sort(), result.installedModDirs.slice().sort());
});

test("explicit EFF rejects incompatible multi and integrated contents before installing the first package", async t => {
  const f = fixture(t);
  for (const dir of ["multi", "Pack/Mods/Operator"]) {
    f.write(dir + "/A/mod.ini", effIni);
    f.write(dir + "/B/script.ini");
  }
  const results = await f.batch([
    { filePath: f.source("multi"), installAsMultipleMods: true, loader: "eff" },
    { filePath: f.source("Pack"), expectedIntegratedPackage: true, loader: "eff" }
  ]);
  assert(results.every(r => !r.success && r.error.includes("EFF")), JSON.stringify(results));
  for (const root of Object.values(f.roots)) assert(!fs.existsSync(root));
});

test("an explicit target ignores collisions in the active library and retains automatic EFF detection with no selection", async t => {
  const f = fixture(t);
  f.write("data/EFMR/Mods/Operator/One/old.ini");
  f.write("One/test.ini");
  f.write("Two/mod.ini", effIni);
  const results = await f.batch([{ filePath: f.source("One"), loader: "efmi" }, { filePath: f.source("Two") }]);
  assert(results.every(r => r.success), JSON.stringify(results));
  assert(fs.existsSync(path.join(f.roots.efmi, "Operator/One/test.ini")));
  assert(fs.existsSync(path.join(f.roots.eff, "Operator/Two/mod.ini")));
  assert.deepEqual(f.persisted, []);
});

test("compatible EFF groups adopt each package, and source records point at actual destinations", async t => {
  const f = fixture(t);
  f.write("multi/First/mod.ini", effIni);
  f.write("multi/Second/mod.ini", effIni);
  f.write("Pack/Mods/Hidden/Third/mod.ini", effIni);
  const results = await f.batch([
    { filePath: f.source("multi"), installAsMultipleMods: true, loader: "eff" },
    { filePath: f.source("Pack"), installAsIntegratedPackage: true, loader: "eff" }
  ]);
  assert(results.every(r => r.success), JSON.stringify(results));
  assert.deepEqual(f.links.map(dir => path.relative(f.roots.eff, dir).split(path.sep).join("/")), ["Operator/First", "Operator/Second", "Hidden/Third"]);
  assert(fs.existsSync(path.join(f.roots.eff, "Hidden/Third/DISABLED_mod.ini")));
  assert.deepEqual(f.persisted, []);
  assert(!fs.existsSync(f.roots.efmr));
  assert(!fs.existsSync(f.roots.efmi));
});

test("an explicit current primary wins over automatic recognition, missing and unknown targets write nothing", async t => {
  const f = fixture(t);
  f.write("One/mod.ini", effIni);
  f.write("Two/mod.ini", effIni);
  f.write("Three/mod.ini", effIni);
  fs.unlinkSync(f.source("data/EFF/eff.dll"));
  const results = await f.batch([
    { filePath: f.source("One"), loader: "efmr" },
    { filePath: f.source("Two"), loader: "missing" },
    { filePath: f.source("Three"), loader: "eff" }
  ]);
  assert.deepEqual(results.map(r => r.success), [true, false, false]);
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmr, "Operator")), ["One"]);
  assert.deepEqual(f.persisted, [path.join(f.roots.efmr, "Operator/One")]);
  assert(!fs.existsSync(f.roots.eff));
});

test("the same split collection supplies each selected loader once and never crosses libraries", async t => {
  const f = fixture(t);
  const manifest = "version=1\nrequires=base-textures,entry-parts\nentry=menu.ini\npart=skin.efpart";
  f.write("outfits/Panel/ef-vulkan.mod", manifest);
  f.write("outfits/Panel/menu.efvk", "namespace=Menu\n[Present]");
  f.write("outfits/Panel/skin.efpart", "run = CommandList\\Button\\Open");
  f.write("outfits/Panel/menu.ini", "namespace=Menu\n[Present]");
  f.write("outfits/Button.vkini", "namespace=Button\n[CommandListOpen]");
  for (const dir of ["A", "B", "C"]) f.write("outfits/" + dir + "/asset.ini", "[Present]\n$\\Menu\\enabled = 1");
  const results = await f.batch(["A", "B", "C"].map(name => ({
    filePath: f.source("outfits/" + name), importPlanRoot: f.source("outfits"), loader: name === "A" ? "efmi" : "efmr"
  })));
  assert(results.every(r => r.success), JSON.stringify(results));
  assert.equal(results.filter(r => r.sharedNamespace).length, 2);
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmi, "Operator")).sort(), ["A", "outfits"]);
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmr, "Operator")).sort(), ["B", "C", "outfits"]);
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmi, "Operator/outfits/Panel")), ["menu.ini"]);
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmr, "Operator/outfits/Panel")).sort(), ["ef-vulkan.mod", "menu.efvk", "skin.efpart"]);
  assert(fs.existsSync(path.join(f.roots.efmr, "Operator/outfits/Button.vkini")));
  assert(f.persisted.every(dir => dir.startsWith(f.roots.efmr)));
});

test("local imports carry the requested loader from both the direct and market entry points", async t => {
  const f = fixture(t);
  f.write("One/single.ini");
  f.write("Pack/Mods/Operator/Two/second.ini");
  for (const options of [
    { filePath: f.source("One"), loader: "efmi", modInfo: { name: "One" } },
    { filePath: f.source("Pack"), installAsIntegratedPackage: true, modInfo: { name: "Bundle", loader: "efmi" } }
  ]) {
    const result = await f.local.importModFromLocalPath({ characterName: "Operator", ...options });
    assert(result.success, JSON.stringify(result));
  }
  assert.deepEqual(fs.readdirSync(path.join(f.roots.efmi, "Operator")).sort(), ["One", "Two"]);
  assert(!fs.existsSync(f.roots.efmr));
  assert.deepEqual(f.persisted, []);
});

test("the native manifest must not be split away from an entry or part", async t => {
  const f = fixture(t, "efmi");
  f.write("split/ef-vulkan.mod", "version=1\nrequires=base-textures,entry-parts\nentry=A/script.ini\npart=B/part.efpart");
  f.write("split/A/script.efvk", "[Present]");
  f.write("split/B/part.efpart", "$x = 1");
  const results = await f.batch(["A","B"].map(name => ({ filePath: f.source("split/" + name), importPlanRoot: f.source("split"), loader: "efmr" })));
  assert(results.every(r => !r.success && r.error.includes("ef-vulkan.mod")), JSON.stringify(results));
  assert(!fs.existsSync(f.roots.efmr));
  assert(!fs.existsSync(f.roots.efmi));
});

test("a pre-expanded EFF collection is checked before it can leave a partial install", async t => {
  const f = fixture(t);
  f.write("split/Accepted/mod.ini", effIni);
  f.write("split/Rejected/test.ini", "[Present]");
  const results = await f.batch(["Accepted","Rejected"].map(name => ({
    filePath: f.source("split/" + name), importPlanRoot: f.source("split"), loader: "eff"
  })));
  assert(results.every(r => !r.success && r.error.includes("EFF")), JSON.stringify(results));
  assert(!fs.existsSync(f.roots.eff));
  assert(!fs.existsSync(f.roots.efmr));
});

test("ordinary imports on a single-loader game keep its normal library and enabled state", async t => {
  const f = fixture(t);
  f.roots.gimi = f.source("data/CustomGIMI/Mods");
  Object.assign(f.game, { id: "genshin-impact", primaryLoader: "gimi", modFolderPath: f.roots.gimi });
  f.write("A/skin.ini");
  f.write("B/skin.ini");
  const results = await f.batch([{ filePath: f.source("A") }, { filePath: f.source("B"), loader: "gimi" }]);
  assert(results.every(r => r.success), JSON.stringify(results));
  assert.deepEqual(fs.readdirSync(path.join(f.roots.gimi, "Operator")).sort(), ["A", "B"]);
  assert.deepEqual(f.persisted, ["A", "B"].map(name => path.join(f.roots.gimi, "Operator", name)));
  assert.deepEqual(f.events.map(([, , detail]) => detail.original), [f.source("A"), f.source("B")]);
  assert.deepEqual(f.events.flatMap(([, , detail]) => detail.destinations), f.persisted);
});
