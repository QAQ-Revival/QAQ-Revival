const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const Module = require('node:module');

function fixture(t) {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-presets-'));
  const file = path.join(root, 'presets.json');
  const servicePath = require.resolve('../app/src/main/presets/service.cjs');
  t.after(() => { delete require.cache[servicePath]; fs.rmSync(root, { recursive: true, force: true }); });
  const game = { id: 'endfield', primaryLoader: 'efmr' };
  const events = [], handlers = new Map();
  const dir = loader => path.join(root, loader, 'A');
  for (const loader of ['efmr', 'efmi', 'gimi']) {
    fs.mkdirSync(path.join(dir(loader), loader === 'efmi' ? 'DISABLED_skin' : 'skin'), { recursive: true });
  }
  const loaders = { eff: { label: 'EFF', mods: [{ characterName: 'A', modName: 'coat', state: { 'state.ini': 'a=1' } }] } };
  const mocks = {
    electron: { app: { getPath: () => root }, BrowserWindow: { getAllWindows: () => [] },
      ipcMain: { handle: (name, fn) => handlers.set(name, fn) } },
    '../characters/directories.cjs': {
      CHARACTER_DIRECTORY_STATS_CACHE: new Map(), getCanonicalCharacterConfigKey: name => name,
      listCharacterDirectories: base => [{ displayName: 'A', characterRootPath: path.join(base, 'A') }],
      resolveCharacterPath: () => dir(game.primaryLoader)
    },
    '../characters/hidden.cjs': { isCharacterHidden: () => false },
    '../config/store.cjs': { currentConfig: { games: [] } },
    '../core/logger.cjs': { logger: { info() {}, error() {} } },
    '../games/neverness/loader.cjs': { isNevernessDx12Mode: () => false },
    '../games/settings.cjs': { getActiveGameScopeId: () => game.id, getGameById: () => game, getModsPath: () => path.join(root, game.primaryLoader) },
    '../mods/conflicts.cjs': { clearConflictCache() {} },
    '../mods/loaders.cjs': {
      snapshotPresetLoaders: () => { events.push('snapshot'); return loaders; },
      applyPresetLoaders: async (_, data, options) => {
        events.push({ data, disableAll: options.disableAll });
        return { disabled: 0, enabled: 0, missing: 0, errors: [], byLoader: [] };
      }
    },
    '../games/neverness/paks.cjs': {}, '../overlay/window.cjs': {},
    '../desktop/notifications.cjs': { notifyAllModWindowsChanged() {} },
    '../persist/service.cjs': { prepare: async () => { events.push('persist'); } },
    '../persist/tracking.cjs': { isPersistBridgeEnabled: () => true },
    '../system/files.cjs': { renameModDirectoryWithRetry: async (from, to) => {
      events.push('rename'); fs.renameSync(from, to); return { success: true };
    } }
  };
  const load = Module._load;
  t.mock.method(Module, '_load', function (name, parent, main) {
    if (parent?.filename === servicePath && Object.hasOwn(mocks, name)) return mocks[name];
    return load.call(this, name, parent, main);
  });
  const service = require(servicePath);
  service.registerIpc();
  const call = (name, arg) => handlers.get('preset:' + name)(null, arg);
  return { call, service, game, file, events, dir, loaders, mocks };
}

test('same-name EFMI and EFMR Mods are never changed by a foreign preset, including snapshot, update and overlay', async t => {
  const { call, game, service, events, dir, file, loaders } = fixture(t);
  const { preset } = await call('create', { name: 'A' });
  assert.equal(preset.primaryLoader, 'efmr');
  assert.deepEqual(preset.loaders, loaders);
  assert.equal((await call('activate', preset.id)).success, true);
  const before = fs.readFileSync(file, 'utf8');
  game.primaryLoader = 'efmi';
  events.length = 0;
  assert.equal((await call('list')).activePresetId, null);
  for (const result of [
    await call('activate', preset.id), await call('snapshot', preset.id),
    await call('update', { presetId: preset.id, mods: [] }),
    await service.applyPresetModsForGame(service.findPresetByName(service.loadPresets(), 'A'), 'endfield')
  ]) assert.match(result.error, /EFMR.*EFMI.*EFMR/);
  assert.deepEqual(events, []);
  assert.deepEqual(fs.readdirSync(dir('efmi')), ['DISABLED_skin']);
  assert.deepEqual(fs.readdirSync(dir('efmr')), ['skin']);
  assert.equal(fs.readFileSync(file, 'utf8'), before);
  assert.equal((await call('update', { presetId: preset.id, name: 'renamed' })).preset.primaryLoader, 'efmr');
  game.primaryLoader = 'efmr';
  assert.equal((await call('snapshot', preset.id)).preset.primaryLoader, 'efmr');
  assert.equal((await call('activate', preset.id)).success, true);
  assert.deepEqual(events.at(-1), { data: loaders, disableAll: false });
  assert.equal((await call('activate', '__builtin_no_mod__')).success, true);
  assert.equal(events.at(-1).disableAll, true);
  assert.deepEqual(fs.readdirSync(dir('efmr')), ['DISABLED_skin']);
});

test('old snapshots stay unassigned until explicit confirmation on the same game and primary', async t => {
  const { call, game, file, events, dir } = fixture(t);
  const legacy = [{ id: 'old', name: 'old', mods: [{ characterName: 'A', modName: 'skin' }] }];
  const before = JSON.stringify(legacy);
  fs.writeFileSync(file, before);
  const list = await call('list');
  assert.equal(list.presets[1].primaryLoader, undefined);
  assert.match((await call('activate', 'old')).error, /主加载器/);
  assert.match((await call('snapshot', 'old')).error, /主加载器/);
  const request = { presetId: 'old', gameId: game.id, bindPrimaryLoader: list.primary.id };
  game.primaryLoader = 'efmi';
  assert.match((await call('activate', request)).error, /变化/);
  assert.equal(fs.readFileSync(file, 'utf8'), before);
  assert.deepEqual(events, []);
  request.bindPrimaryLoader = 'efmi';
  assert.equal((await call('activate', request)).success, true);
  assert.deepEqual(fs.readdirSync(dir('efmi')), ['skin']);
  assert.equal((await call('list')).presets[1].primaryLoader, 'efmi');
  assert.deepEqual(events.at(-1), { data: undefined, disableAll: false });
  assert.ok((await call('snapshot', { ...request, bindPrimaryLoader: 'efmr' })).error);
});

test('a switch while preparing a preset stops before renames and companion writes, single-primary games need no binding', async t => {
  const { call, game, events, mocks, service } = fixture(t);
  const { preset } = await call('create', { name: 'custom', mods: [] });
  assert.equal(preset.primaryLoader, 'efmr');
  const persist = mocks['../persist/service.cjs'];
  persist.prepare = async () => { game.primaryLoader = 'efmi'; };
  assert.match((await call('activate', preset.id)).error, /变化/);
  assert.deepEqual(events, []);
  game.id = 'genshin-impact';
  game.primaryLoader = 'gimi';
  persist.prepare = async () => {};
  assert.equal((await call('create', { name: 'G', mods: [] })).preset.primaryLoader, undefined);
  assert.equal((await service.applyPresetModsForGame({ id: 'legacy', mods: [] }, game.id)).success, true);
});
