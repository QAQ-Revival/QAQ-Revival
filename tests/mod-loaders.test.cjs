const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const vm = require('node:vm');
const Module = require('node:module');
const main = path.resolve(__dirname, '../app/src/main');
const { getGameLoaders, BUILTIN_GAMES } = require(path.join(main, 'games/definitions.cjs'));

function fixture(t) {
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-loaders-'));
  t.after(() => {
    require(path.join(main, 'mods/store.cjs')).close();
    assert.equal(path.dirname(fs.realpathSync(root)), temporary);
    fs.rmSync(root, { recursive: true, force: true });
  });
  const load = Module._load, override = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = path.join(root, 'data');
  const electron = { app: { isPackaged: false, getAppPath: () => root, getPath: () => path.join(root, 'profile') }, nativeImage: {} };
  // The part of the settings the loaders use: one game's entry, read and updated.
  const games = { endfield: { id: 'endfield' } };
  const settings = { getGameById: id => games[id] || null, updateActiveGameConfig: (updates, id) => Object.assign(games[id], updates) };
  Module._load = function (name, ...rest) { return name === 'electron' ? electron : name === '../games/settings.cjs' ? settings : load.call(this, name, ...rest); };
  const file = require.resolve(path.join(main, 'mods/loaders.cjs'));
  delete require.cache[file];
  const loaders = require(file);
  t.after(() => {
    Module._load = load;
    delete require.cache[file];
    if (override === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = override;
  });
  const write = (relative, value = '') => { const target = path.join(root, relative); fs.mkdirSync(path.dirname(target), { recursive: true }); fs.writeFileSync(target, value); return target; };
  return { root, loaders, write, games };
}
const service = (overrides = {}) => ({
  installed: () => true, on: true, calls: [],
  isEnabled() { return this.on; },
  async setEnabled(enabled) { this.on = enabled; },
  characterMods: () => [], resolveCharacterMod: () => null, adoptImported: () => null,
  async prepareLaunch(startGame) {
    if (!this.on) return undefined;
    this.calls.push(startGame ? 'prepare ' + startGame.launchParent : 'prepare');
    return startGame ? { gameStarted: true } : {};
  },
  cancelLaunch() { this.calls.push('cancel'); },
  ...overrides
});

test('every game declares its loaders and exactly one of them owns its Mod folder', () => {
  for (const game of BUILTIN_GAMES) {
    const loaders = getGameLoaders(game.id);
    assert.equal(loaders.filter(loader => loader.primary).length, 1, game.id);
    assert.equal(new Set(loaders.map(loader => loader.id)).size, loaders.length, game.id);
    for (const loader of loaders) {
      assert.ok(loader.label && ['folder-prefix', 'marker-file'].includes(loader.modState.kind), `${game.id}/${loader.id}`);
      assert.equal(!!loader.dataRoot, !loader.primary, `${game.id}/${loader.id} keeps its Mods in one declared place`);
    }
  }
  assert.deepEqual(getGameLoaders('endfield').map(loader => loader.label), ['EFF', 'EFMI']);
  assert.deepEqual(getGameLoaders('unknown'), []);
});

test('a game with one installed loader has nothing to filter or count apart', t => {
  const { loaders } = fixture(t);
  const counts = { modCount: 4, enabledCount: 1 };
  const eff = service({ installed: () => false });
  assert.throws(() => loaders.register('genshin-impact', 'eff', eff), /Undeclared/);
  loaders.register('endfield', 'eff', eff);
  for (const id of ['endfield', 'wuthering-waves', 'arknights']) {
    assert.equal(loaders.describe(id).length, 1);
    assert.deepEqual(loaders.characterCounts(id, '小刻', counts), counts);
    assert.deepEqual(loaders.primaryFields(id), {});
  }
});

test('counts and Mod types follow the declared conventions and what is on disk', t => {
  const { loaders, write } = fixture(t);
  write('data/EFF/Mods/小刻/泳装/mod.ini');
  write('data/EFF/Mods/小刻/礼服/mod.ini.effmm-disabled');
  write('data/EFF/Mods/小刻/睡衣/mod.ini.disable');
  write('data/EFF/Mods/小刻/说明/readme.txt');
  write('data/EFF/Mods/小刻/.staging/mod.ini');
  loaders.register('endfield', 'eff', service({
    characterMods: () => [{ folder: '同名', path: write('data/EFF/Mods/小刻/同名/x.txt'), enabled: true }],
    describeMod: () => ({ format: '3' })
  }));
  assert.deepEqual(loaders.describe('endfield'), [
    { id: 'eff', label: 'EFF', primary: false, switchable: true, enabled: true },
    { id: 'efmi', label: 'EFMI', primary: true, switchable: true, enabled: true }
  ]);
  const own = { modCount: 4, enabledCount: 1 };
  assert.deepEqual(loaders.characterCounts('endfield', '小刻', own), {
    modCount: 7, enabledCount: 2, loaders: { eff: { modCount: 3, enabledCount: 1 }, efmi: own }
  });
  fs.renameSync(path.join(process.env.QAQR_DATA_DIR, 'EFF/Mods/小刻/泳装/mod.ini'), path.join(process.env.QAQR_DATA_DIR, 'EFF/Mods/小刻/泳装/mod.ini.effmm-disabled'));
  assert.deepEqual(loaders.characterCounts('endfield', '小刻', own).loaders.eff, { modCount: 3, enabledCount: 0 }, 'a switched Mod counts at once');
  assert.deepEqual(loaders.characterCounts('endfield', '没有的角色', own).loaders.eff, { modCount: 0, enabledCount: 0 });
  assert.deepEqual(loaders.characterCounts('endfield', '../小刻', own).loaders.eff, { modCount: 0, enabledCount: 0 });
  assert.deepEqual(loaders.primaryFields('endfield'), { loader: 'efmi', loaderLabel: 'EFMI' });
  assert.deepEqual(loaders.countMods(path.dirname(path.dirname(write('efmi/开/mod.ini'))), { kind: 'folder-prefix', prefix: 'DISABLED_' }), { modCount: 1, enabledCount: 1 });
  const list = taken => loaders.entries({ gameId: 'endfield', characterName: '小刻', primaryCharacterPath: '', taken,
    addedAtAccessor: { get: () => ({}) }, imageUrl: file => file });
  assert.equal(list([])[0].name, '同名');
  const [entry] = list(['同名']);
  assert.deepEqual([entry.name, entry.loader, entry.loaderLabel, entry.framework, entry.eff.format], ['同名 (EFF)', 'eff', 'EFF', 'eff', '3']);
});

test('an action reaches a companion Mod only when the primary loader has none of that name', t => {
  const { root, loaders, write } = fixture(t);
  const eff = service({ resolveCharacterMod: (character, name, suffix) => { assert.equal(suffix, ' (EFF)'); return { path: path.join(root, character, name) }; } });
  loaders.register('endfield', 'eff', eff);
  write('efmi/小刻/DISABLED_占用/mod.ini');
  const primary = path.join(root, 'efmi/小刻');
  assert.equal(loaders.route('endfield', '小刻', '泳装', primary).service, eff);
  assert.equal(loaders.route('endfield', '小刻', '占用', primary), null);
  assert.equal(loaders.route('wuthering-waves', '安可', '泳装', primary), null);
});

test('every loader of a game with several switches on and off the same way, and a single loader is always on', async t => {
  const { loaders, games } = fixture(t);
  const eff = service();
  loaders.register('endfield', 'eff', eff);
  const states = () => Object.fromEntries(loaders.describe('endfield').map(loader => [loader.id, loader.enabled]));
  assert.deepEqual(states(), { eff: true, efmi: true });
  await loaders.setEnabled('endfield', 'efmi', false);
  assert.deepEqual([states(), games.endfield.disabledLoaders, loaders.primaryEnabled('endfield')], [{ eff: true, efmi: false }, ['efmi'], false]);
  await loaders.setEnabled('endfield', 'efmi', false);
  assert.deepEqual(games.endfield.disabledLoaders, ['efmi']);
  await loaders.setEnabled('endfield', 'eff', false);
  assert.deepEqual(states(), { eff: false, efmi: false });
  await loaders.setEnabled('endfield', 'efmi', true);
  assert.deepEqual([states(), games.endfield.disabledLoaders], [{ eff: false, efmi: true }, []]);
  eff.installed = () => false;
  await assert.rejects(loaders.setEnabled('endfield', 'eff', true));
  await assert.rejects(loaders.setEnabled('endfield', 'other', true));
  await assert.rejects(loaders.setEnabled('endfield', 'efmi', 'no'));
  await assert.rejects(loaders.setEnabled('wuthering-waves', 'wwmi', false));
  assert.equal(loaders.primaryEnabled('wuthering-waves'), true);
  assert.equal(loaders.describe('wuthering-waves')[0].switchable, false);
});

// The real launch handler with the machine around it replaced.
function launcher(t, { loaders, gamePath, launch, calls, hdr = {}, official = {} }) {
  const unexpected = name => new Proxy({}, { get: (_, key) => () => assert.fail(`${name}.${String(key)} must stay out of this launch`) });
  let handler;
  const dependencies = {
    electron: { ipcMain: { handle: (_channel, callback) => { handler = callback; } } },
    '../../shared/i18n/core.cjs': { t: key => key },
    '../runtime/random-executable.cjs': { getRandomLaunchSettings: () => ({}) },
    '../system/launch.cjs': { getDirectLaunchMode: () => 'EFMI' },
    '../core/logger.cjs': { logger: { error() {}, warn() {}, info() {} } },
    '../config/store.cjs': {},
    '../install/paths.cjs': { BUNDLED_GAME_IMPORTERS: ['EFMI'] },
    '../mods/loaders.cjs': loaders,
    './official-launcher.cjs': {
      resolveOfficialLauncherPath: () => official.launcher || '',
      resolveEndfieldLaunchParent: () => official.parent || ''
    },
    './settings.cjs': { getActiveGame: () => ({ id: 'endfield', launchArgs: '--xxmi-only' }), getResolvedActiveGamePaths: () => ({ gamePath, modLoaderPath: gamePath }) },
    './endfield/service.cjs': {
      hdrService: { prepareLaunch: async mode => { calls.push('hdr ' + mode); }, nativeActive: () => hdr.native },
      efmiVulkanService: { prepareLaunch: async () => { calls.push('backend'); } }
    },
    '../overlay/keypress.cjs': { ensureKeypressBridgeForActiveGame: async () => { calls.push('bridge'); } },
    '../system/windows.cjs': {
      windowsLauncher: { launch: async (...args) => { calls.push('game'); return launch(...args); } },
      launchElevated: async () => { calls.push('xxmi'); return launch(); },
      parseLaunchArgs: text => [text]
    }
  };
  const module = { exports: {} };
  vm.runInNewContext(fs.readFileSync(path.join(main, 'games/launch.cjs'), 'utf8'), {
    module, require: name => name === 'path' || name === 'fs' ? require(name) : dependencies[name] || unexpected(name)
  });
  module.exports.registerIpc();
  return mode => handler({}, { launchMode: mode, gameId: 'endfield' });
}

test('a launch loads exactly the loaders that are on, in every combination', async t => {
  const { loaders, write } = fixture(t);
  const eff = service(), calls = [], hdr = { native: false }, gamePath = write('game/Endfield.exe');
  loaders.register('endfield', 'eff', eff);
  let result = { success: true }, started;
  const launch = launcher(t, { loaders, gamePath, calls, hdr, launch: (...args) => { started = args; return result; } });
  const usual = ['hdr EFMI', 'bridge', 'backend', 'xxmi'];
  for (const [effOn, efmiOn, steps, effCalls] of [
    [true, true, usual, ['prepare']],
    [false, true, usual, []],
    [true, false, ['game'], ['prepare']],
    [false, false, ['game'], []],
    [true, true, usual, ['prepare']]
  ]) {
    eff.calls.length = calls.length = 0;
    await loaders.setEnabled('endfield', 'eff', effOn);
    await loaders.setEnabled('endfield', 'efmi', efmiOn);
    assert.equal((await launch('DIRECT')).success, true);
    assert.deepEqual([calls, eff.calls], [steps, effCalls], `EFF ${effOn}, EFMI ${efmiOn}`);
  }

  await loaders.setEnabled('endfield', 'efmi', false);
  eff.calls.length = calls.length = 0;
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.equal(started[0], gamePath);
  assert.equal(started[1], path.dirname(gamePath));
  assert.equal(started[2].length, 0, 'XXMI arguments never reach the game');
  assert.equal(started[3].windowsHide, false, 'the game window is not started hidden');
  hdr.native = true;
  assert.equal((await launch('DIRECT')).notice, 'backend.endfieldHdr.skipped');

  eff.calls.length = calls.length = 0;
  result = { success: false, error: 'cancelled' };
  assert.equal((await launch('DIRECT')).error, 'cancelled');
  assert.deepEqual(eff.calls, ['prepare', 'cancel'], 'a game that did not start leaves nothing waiting for it');

  eff.calls.length = calls.length = 0;
  eff.prepareLaunch = async () => { throw Error('game running'); };
  assert.equal((await launch('DIRECT')).error, 'game running');
  assert.deepEqual([calls, eff.calls], [[], []], 'a refused launch leaves one already on its way alone');
});

test('the GRYPHLINK build starts under the launcher: by EFF when it is on, else through the official launcher', async t => {
  const { loaders, write } = fixture(t);
  const eff = service(), calls = [], gamePath = write('game/Endfield.exe');
  const official = { launcher: write('launcher/Launcher.exe'), parent: write('launcher/1.6.0/Games.exe') };
  loaders.register('endfield', 'eff', eff);
  let started;
  const launch = launcher(t, { loaders, gamePath, calls, official, launch: (...args) => { started = args; return { success: true }; } });
  await loaders.setEnabled('endfield', 'efmi', false);

  assert.equal((await launch('DIRECT')).success, true);
  assert.deepEqual([calls, eff.calls], [[], ['prepare ' + official.parent]], 'EFF starts the game itself under Games.exe');

  eff.calls.length = calls.length = 0;
  await loaders.setEnabled('endfield', 'eff', false);
  started = null;
  assert.equal((await launch('DIRECT')).success, true);
  assert.deepEqual(calls, ['game']);
  assert.equal(started[0], official.launcher, 'with no loader to start it, the official launcher opens instead of the game');

  official.parent = '';
  started = null;
  await launch('DIRECT');
  assert.equal(started[0], gamePath, 'the Steam build still starts directly');
});
