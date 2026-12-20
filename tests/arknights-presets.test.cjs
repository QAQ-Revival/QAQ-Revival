const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const Module = require('node:module');
const store = require('../app/src/main/mods/store.cjs');
const selection = require('../app/src/main/games/arknights/bundle-selection.cjs');
const deployment = require('../app/src/main/games/arknights/deployment.cjs');
const { modId } = require('../app/src/main/games/arknights/reload.cjs');

const story = 'avg/characters/avg_npc_083_1.ab';
const cg = 'avg/imgs/scene.ab';
const presetPath = require.resolve('../app/src/main/presets/service.cjs');
const loaderPath = require.resolve('../app/src/main/games/arknights/service.cjs');
const mod = (characterName, bundleKeys) => ({ characterName, modName: 'Pack', enabled: true, bundleKeys });

// Use the real preset IPC, SQLite selection store, loader batch and resource projection.
// Only the surrounding desktop and catalog are substitutes.
function fixture(t) {
  const temp = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(temp, 'qaqr-ark-presets-'));
  const old = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = root;
  process.env.QAQR_DATA_DIR = path.join(root, 'data');
  const library = path.join(process.env.QAQR_DATA_DIR, 'Arknights', 'Mods');
  const file = path.join(root, 'presets.json');
  const handlers = new Map(), notifications = [];
  function restart() {
    store.close();
    delete require.cache[presetPath];
    delete require.cache[loaderPath];
    handlers.clear();
  }
  t.after(() => {
    restart();
    for (const [key, value] of Object.entries(old)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true, force: true });
  });
  const dir = (name, disabled = false) => path.join(library, name, disabled ? 'DISABLED_Pack' : 'Pack');
  function add(name, keys) {
    const folder = dir(name);
    fs.mkdirSync(folder, { recursive: true });
    const resources = [story, cg].map((bundle, i) => {
      const file = i ? 'cg.png' : 'story.png';
      fs.writeFileSync(path.join(folder, file), name);
      return { bundle, file, target: file };
    });
    fs.writeFileSync(path.join(folder, '.qaqr-resources.json'), JSON.stringify({ schemaVersion: 1, resources }));
    selection.setSelection(folder, keys);
  }
  const deployed = name => fs.readdirSync(path.join(library, '..', 'Resources', modId(dir(name)))).filter(f => f.endsWith('.png')).sort();
  const directories = {
    CHARACTER_DIRECTORY_STATS_CACHE: new Map(), getCanonicalCharacterConfigKey: name => name,
    ensureDefaultCharacterFolders() {},
    listCharacterDirectories(base, game, listings) {
      return fs.readdirSync(base).map(displayName => {
        const characterRootPath = path.join(base, displayName);
        listings?.set(characterRootPath, fs.readdirSync(characterRootPath, { withFileTypes: true }));
        return { displayName, characterRootPath };
      });
    },
    resolveExistingStandardModDirectory(name, modName) {
      assert.equal(modName, 'Pack');
      const modPath = dir(name, !fs.existsSync(dir(name)));
      return fs.existsSync(modPath) ? { modPath } : null;
    },
  };
  const hidden = { isCharacterHidden: name => name === 'Hidden', assertCharacterVisible: name => assert.notEqual(name, 'Hidden') };
  const settings = { getActiveGameScopeId: () => 'arknights', getModsPath: () => library, getGameById: () => ({ modFolderPath: library }) };
  const config = { currentConfig: { games: [] } };
  const conflicts = { clearConflictCache() {} };
  const electron = { app: { getPath: () => root, getAppPath: () => root },
    ipcMain: { handle: (name, fn) => handlers.set(name, fn) }, BrowserWindow: { getAllWindows: () => [] } };
  const mocks = {
    '../characters/directories.cjs': directories, '../../characters/directories.cjs': directories,
    '../characters/hidden.cjs': hidden, '../../characters/hidden.cjs': hidden,
    '../games/settings.cjs': settings, '../settings.cjs': settings,
    '../config/store.cjs': config, '../../config/store.cjs': config,
    '../mods/conflicts.cjs': conflicts, '../../mods/conflicts.cjs': conflicts,
    '../mods/loaders.cjs': { snapshotPresetLoaders: () => ({}) },
    '../core/logger.cjs': { logger: { info() {}, error() {} } },
    '../desktop/notifications.cjs': { notifyAllModWindowsChanged: (_, data) => notifications.push(data) },
    '../games/neverness/loader.cjs': {}, '../games/neverness/paks.cjs': {}, '../overlay/window.cjs': {},
    '../persist/service.cjs': {}, '../persist/tracking.cjs': {}, '../system/files.cjs': {},
    '../../characters/catalog.cjs': { getCharacterAliasCandidates: () => [] },
    '../../characters/skins.cjs': { assertSafeAppearancePathSegment: name => name },
    '../../core/jobs.cjs': {}, '../../mods/preview-gallery.cjs': {},
    './component.cjs': {}, './thumbnails.cjs': { createThumbnails: () => ({}) },
    './preview-worker.cjs': { createPreviewWorker: () => ({}) }, './preview.cjs': { createModPreview: () => ({}) },
  };
  const load = Module._load;
  t.mock.method(Module, '_load', function (name, parent, main) {
    if (name === 'electron') return electron;
    if ([presetPath, loaderPath].includes(parent?.filename) && Object.hasOwn(mocks, name)) return mocks[name];
    return load.call(this, name, parent, main);
  });
  const call = (name, arg) => {
    if (!handlers.size) require(presetPath).registerIpc();
    return handlers.get('preset:' + name)(null, arg);
  };
  return { add, dir, file, deployed, restart, call, notifications };
}

test('Arknights presets distinguish a subset, explicit full and legacy master-only after restart and resnapshot', async t => {
  const f = fixture(t);
  f.add('A', [story.replace('.ab', '.abcdef.ab')]);
  const partial = (await f.call('create', { name: 'Partial' })).preset;
  assert.deepEqual(partial.mods, [mod('A', [story])]);
  const legacy = (await f.call('create', { name: 'Legacy', mods: [{ character: 'A', mod: 'Pack' }] })).preset;
  const off = await f.call('activate', '__builtin_no_mod__');
  assert.equal(off.success, true, off.error);
  assert.equal(off.results.disabled, 1);
  assert.deepEqual(selection.getSelection(f.dir('A', true)), [story]);
  f.restart();
  assert.equal((await f.call('activate', legacy.id)).results.enabled, 1);
  assert.deepEqual(f.deployed('A'), ['story.png']);
  selection.setSelection(f.dir('A'), null);
  const full = (await f.call('create', { name: 'Full' })).preset;
  assert.deepEqual(full.mods, [mod('A', null)]);
  f.restart();
  assert.equal((await f.call('activate', partial.id)).success, true);
  assert.deepEqual(f.deployed('A'), ['story.png']);
  assert.equal((await f.call('activate', full.id)).success, true);
  assert.deepEqual(f.deployed('A'), ['cg.png', 'story.png']);
  selection.setSelection(f.dir('A'), [cg]);
  assert.deepEqual((await f.call('snapshot', partial.id)).preset.mods, [mod('A', [cg])]);
  await f.call('update', { presetId: partial.id, name: 'CG' });
  selection.setSelection(f.dir('A'), [story]);
  f.restart();
  const service = require(presetPath);
  const replay = await service.applyPresetModsForGame(service.findPresetByName(service.loadPresets(), 'CG'), 'arknights');
  assert.equal(replay.success, true, replay.error);
  assert.deepEqual(f.deployed('A'), ['cg.png']);
  assert.ok(f.notifications.every(data => data.resourcesChanged === false));
});

test('preset swaps validate the final ABs together and never activate a rejected preset', async t => {
  const f = fixture(t);
  f.add('A', [story]);
  f.add('B', [cg]);
  const swap = (await f.call('create', { name: 'Swap', mods: [mod('A', [cg]), mod('B', [story])] })).preset;
  const result = await f.call('activate', swap.id);
  assert.equal(result.success, true, result.error);
  assert.deepEqual(f.deployed('A'), ['cg.png']);
  assert.deepEqual(f.deployed('B'), ['story.png']);
  for (const [name, keys] of [['Conflict', [story]], ['Missing AB', ['avg/imgs/missing.ab']], ['Invalid', []]]) {
    const { preset } = await f.call('create', { name, mods: [mod('A', keys), mod('B', [story])] });
    const before = fs.readFileSync(f.file, 'utf8');
    assert.ok((await f.call('activate', preset.id)).error, name);
    assert.equal(fs.readFileSync(f.file, 'utf8'), before);
    assert.deepEqual(selection.getSelection(f.dir('A')), [cg]);
    assert.deepEqual(f.deployed('A'), ['cg.png']);
  }
  assert.equal((await f.call('list')).activePresetId, swap.id);
  assert.equal(f.notifications.length, 1);
});

test('unchanged selections are checked again, hidden Mods stay off and missing Mods are counted', async t => {
  const f = fixture(t);
  f.add('A', [story]);
  f.add('Hidden', [cg]);
  fs.renameSync(f.dir('Hidden'), f.dir('Hidden', true));
  const current = (await f.call('create', { name: 'Current' })).preset;
  const { preset } = await f.call('create', {
    name: 'Imported', mods: [mod('A', [story]), mod('Hidden', null), mod('Gone', null)],
  });
  const applied = await f.call('activate', preset.id);
  assert.deepEqual(applied.results, { enabled: 0, disabled: 0, missing: 1, errors: [] });
  assert.ok(fs.existsSync(f.dir('Hidden', true)));
  assert.deepEqual(selection.getSelection(f.dir('Hidden', true)), [cg]);
  const manifest = path.join(f.dir('A'), '.qaqr-resources.json');
  fs.writeFileSync(manifest, fs.readFileSync(manifest, 'utf8').replace(story, 'avg/characters/changed.ab'));
  assert.ok((await f.call('activate', current.id)).error);
  assert.equal((await f.call('list')).activePresetId, preset.id);
  assert.deepEqual(f.deployed('A'), ['story.png']);
});

test('a failed deployment restores the prior selection, parent switches and active preset', async t => {
  const f = fixture(t);
  f.add('A', [story]);
  f.add('B', [cg]);
  const { preset } = await f.call('create', { name: 'Both' });
  const active = await f.call('activate', preset.id);
  assert.equal(active.success, true, active.error);
  const other = (await f.call('create', { name: 'Only A', mods: [mod('A', [cg])] })).preset;
  t.mock.method(deployment, 'deploy', () => { throw Error('simulated deployment failure'); }, { times: 1 });
  const failed = await f.call('activate', other.id);
  assert.match(failed.error, /simulated deployment failure/);
  assert.equal((await f.call('list')).activePresetId, preset.id);
  assert.ok(fs.existsSync(f.dir('B')));
  assert.deepEqual(selection.getSelection(f.dir('A')), [story]);
  assert.deepEqual(f.deployed('A'), ['story.png']);
  assert.deepEqual(f.deployed('B'), ['cg.png']);
  assert.equal(f.notifications.length, 1);
});
