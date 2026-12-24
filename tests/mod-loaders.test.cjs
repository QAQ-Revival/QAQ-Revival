const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const vm = require('node:vm');
const Module = require('node:module');
const main = path.resolve(__dirname, '../app/src/main');
const { getGameLoaders, currentPrimaryLoader, BUILTIN_GAMES } = require(path.join(main, 'games/definitions.cjs'));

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
  const settings = { getGameById: id => games[id] || null, updateActiveGameConfig: (updates, id) => Object.assign(games[id], updates),
    getResolvedGamePaths: id => ({ folderModsPath: games[id]?.modFolderPath || '' }) };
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

test('every game declares its loaders, and one primary loader at most keeps its Mods in the game\'s Mod folder', () => {
  for (const game of BUILTIN_GAMES) {
    const loaders = getGameLoaders(game.id);
    assert.ok(loaders.some(loader => loader.primary), game.id);
    assert.ok(loaders.filter(loader => !loader.dataRoot).length <= 1, game.id);
    assert.equal(new Set(loaders.map(loader => loader.id)).size, loaders.length, game.id);
    for (const loader of loaders) {
      assert.ok(loader.label && ['folder-prefix', 'marker-file'].includes(loader.modState.kind), `${game.id}/${loader.id}`);
      assert.ok(loader.primary || loader.dataRoot, `${game.id}/${loader.id} keeps its Mods in one declared place`);
      if (loader.primary) assert.equal(loader.modState.kind, 'folder-prefix', `${game.id}/${loader.id}`);
    }
  }
  assert.deepEqual(getGameLoaders('endfield').map(loader => loader.label), ['EFMR', 'EFMI', 'EFF']);
  assert.deepEqual(getGameLoaders('unknown'), []);
  // A configuration from before EFMR keeps EFMI; one that names its loader runs it.
  assert.equal(currentPrimaryLoader({ id: 'endfield' }).id, 'efmi');
  assert.equal(currentPrimaryLoader({ id: 'endfield', primaryLoader: 'efmr' }).id, 'efmr');
  assert.equal(currentPrimaryLoader({ id: 'endfield', primaryLoader: 'eff' }).id, 'efmi');
  assert.equal(currentPrimaryLoader({ id: 'wuthering-waves' }).id, 'wwmi');
});

test('a game with one installed loader has nothing to filter or count apart', t => {
  const { loaders } = fixture(t);
  const counts = { modCount: 4, enabledCount: 1 };
  const eff = service({ installed: () => false });
  assert.throws(() => loaders.register('genshin-impact', 'eff', eff), /Undeclared/);
  loaders.register('endfield', 'eff', eff);
  for (const id of ['wuthering-waves', 'arknights']) {
    assert.equal(loaders.describe(id).length, 1);
    assert.deepEqual(loaders.characterCounts(id, '小刻', counts), counts);
    assert.deepEqual(loaders.primaryFields(id), {});
  }
  // Both primary loaders of Endfield are always listed; EFF only once it is installed.
  assert.deepEqual(loaders.describe('endfield').map(loader => loader.id), ['efmr', 'efmi']);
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
    { id: 'efmr', label: 'EFMR', primary: false, switchable: true, enabled: false },
    { id: 'efmi', label: 'EFMI', primary: true, switchable: true, enabled: true },
    { id: 'eff', label: 'EFF', primary: false, switchable: true, enabled: true }
  ]);
  const own = { modCount: 4, enabledCount: 1 };
  assert.deepEqual(loaders.characterCounts('endfield', '小刻', own), {
    modCount: 7, enabledCount: 2, loaders: { efmr: { modCount: 0, enabledCount: 0 }, eff: { modCount: 3, enabledCount: 1 }, efmi: own }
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
  assert.deepEqual(states(), { efmr: false, eff: true, efmi: true });
  await loaders.setEnabled('endfield', 'efmi', false);
  assert.deepEqual([states(), games.endfield.disabledLoaders, loaders.primaryEnabled('endfield')], [{ efmr: false, eff: true, efmi: false }, ['efmi'], false]);
  await loaders.setEnabled('endfield', 'efmi', false);
  assert.deepEqual(games.endfield.disabledLoaders, ['efmi']);
  await loaders.setEnabled('endfield', 'eff', false);
  assert.deepEqual(states(), { efmr: false, eff: false, efmi: false });
  await loaders.setEnabled('endfield', 'efmi', true);
  assert.deepEqual([states(), games.endfield.disabledLoaders], [{ efmr: false, eff: false, efmi: true }, []]);
  eff.installed = () => false;
  await assert.rejects(loaders.setEnabled('endfield', 'eff', true));
  await assert.rejects(loaders.setEnabled('endfield', 'other', true));
  await assert.rejects(loaders.setEnabled('endfield', 'efmi', 'no'));
  await assert.rejects(loaders.setEnabled('wuthering-waves', 'wwmi', false));
  assert.equal(loaders.primaryEnabled('wuthering-waves'), true);
  assert.equal(loaders.describe('wuthering-waves')[0].switchable, false);
});

// The real launch handler with the machine around it replaced.
function launcher(t, { loaders, gamePath, launch, calls, hdr = {}, official = {}, direct = 'EFMI', efmr = {}, importer = {} }) {
  const unexpected = name => new Proxy({}, { get: (_, key) => () => assert.fail(`${name}.${String(key)} must stay out of this launch`) });
  let handler;
  const dependencies = {
    electron: { ipcMain: { handle: (_channel, callback) => { handler = callback; } } },
    '../../shared/i18n/core.cjs': { t: key => key },
    '../system/launch.cjs': { getDirectLaunchMode: () => direct },
    '../core/logger.cjs': { logger: { error() {}, warn() {}, info() {} } },
    '../install/paths.cjs': { BUNDLED_GAME_IMPORTERS: ['EFMI'] },
    '../mods/loaders.cjs': loaders,
    './official-launcher.cjs': {
      resolveOfficialLauncherPath: () => official.launcher || '',
      resolveEndfieldLaunchParent: () => official.parent || ''
    },
    './settings.cjs': { getActiveGame: () => ({ id: 'endfield', launchArgs: '--user-words' }), getResolvedActiveGamePaths: () => ({ gamePath }) },
    './endfield/service.cjs': {
      hdrService: { prepareLaunch: async mode => { calls.push('hdr ' + mode); }, libraries: () => hdr.native ? ['dxgi.dll'] : [], skipped: by => hdr.native && by !== 'EFMI' ? 'skippedRenodx' : null },
      efmrService: {
        prepareLaunch: async () => { calls.push('efmr files'); },
        launch: async options => { calls.push('efmr'); efmr.options = options; if (efmr.error) throw Error(efmr.error); return { success: true, ...(efmr.skipped ? { skipped: efmr.skipped } : {}) }; }
      }
    },
    './importers/service.cjs': { service: {
      prepareLaunch: async (game, options) => { calls.push('importer files'); importer.options = options; if (importer.refused) throw Error(importer.refused); return importer.plan = { program: gamePath, notice: importer.notice || '' }; },
      launch: async (plan, options) => {
        calls.push('importer');
        assert.equal(plan, importer.plan);
        importer.launch = options;
        if (importer.error) throw Error(importer.error);
        return { success: true, ...(importer.skipped ? { skipped: importer.skipped } : {}) };
      }
    } },
    // Only a launch through EFMR may ask for it.
    ...(direct === 'EFMR' ? { './enhance/service.cjs': { prepareLaunch: () => { calls.push('enhance'); return { libraries: efmr.libraries || [], notice: efmr.notice || null }; } } } : {}),
    '../overlay/keypress.cjs': { ensureKeypressBridgeForActiveGame: async () => { calls.push('bridge'); } },
    '../system/windows.cjs': {
      windowsLauncher: { launch: async (...args) => { calls.push('game'); return launch(...args); } },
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
  // EFF and the launch write into one list, so it holds the order as well.
  const calls = [], eff = service({ calls }), hdr = { native: false }, gamePath = write('game/Endfield.exe');
  loaders.register('endfield', 'eff', eff);
  let result = { success: true }, started;
  const launch = launcher(t, { loaders, gamePath, calls, hdr, launch: (...args) => { started = args; return result; } });
  const both = ['hdr EFMI', 'importer files', 'bridge', 'prepare', 'importer'];
  for (const [effOn, efmiOn, steps] of [
    [true, true, both],
    [false, true, both.filter(step => step !== 'prepare')],
    [true, false, ['prepare', 'game']],
    [false, false, ['game']],
    [true, true, both]
  ]) {
    calls.length = 0;
    await loaders.setEnabled('endfield', 'eff', effOn);
    await loaders.setEnabled('endfield', 'efmi', efmiOn);
    assert.equal((await launch('DIRECT')).success, true);
    assert.deepEqual(calls, steps, `EFF ${effOn}, EFMI ${efmiOn}`);
  }

  await loaders.setEnabled('endfield', 'efmi', false);
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.equal(started[0], gamePath);
  assert.equal(started[1], path.dirname(gamePath));
  assert.equal(started[2].length, 0, 'words for a launch with the loader never reach the game');
  assert.equal(started[3].windowsHide, false, 'the game window is not started hidden');
  hdr.native = true;
  assert.equal((await launch('DIRECT')).notice, 'backend.endfieldHdr.skippedRenodx');

  calls.length = 0;
  result = { success: false, error: 'cancelled' };
  assert.equal((await launch('DIRECT')).error, 'cancelled');
  assert.deepEqual(calls, ['prepare', 'game', 'cancel'], 'a game that did not start leaves nothing waiting for it');

  calls.length = 0;
  eff.prepareLaunch = async () => { throw Error('game running'); };
  assert.equal((await launch('DIRECT')).error, 'game running');
  assert.deepEqual(calls, [], 'a refused launch leaves one already on its way alone');
});

test('EFMI starts the game with the user\'s words, under the official launcher, and brings RenoDX in ahead of its runtime', async t => {
  const { loaders, write } = fixture(t);
  const calls = [], eff = service({ calls }), hdr = {}, importer = {}, gamePath = write('game/Endfield.exe');
  const official = { parent: write('launcher/1.6.0/Games.exe') };
  loaders.register('endfield', 'eff', eff);
  const launch = launcher(t, { loaders, gamePath, calls, hdr, official, importer, launch: () => assert.fail('the importer starts the game') });
  const plain = value => JSON.parse(JSON.stringify(value));
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.deepEqual(plain([importer.options, importer.launch]), [{ gamePath, args: ['--user-words'], launchParent: official.parent }, { earlier: [] }]);
  hdr.native = true;
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.deepEqual(plain(importer.launch), { earlier: ['dxgi.dll'] });

  Object.assign(importer, { notice: 'settings not set', skipped: 126 });
  assert.equal((await launch('DIRECT')).notice, 'settings not set backend.importers.libraryNotLoaded');

  calls.length = 0;
  importer.error = 'loader failed';
  assert.equal((await launch('DIRECT')).error, 'loader failed');
  assert.deepEqual(calls.slice(-3), ['prepare', 'importer', 'cancel'], 'a game EFMI did not start leaves nothing waiting for it');

  calls.length = 0;
  importer.refused = 'close the game first';
  assert.equal((await launch('DIRECT')).error, 'close the game first');
  assert.deepEqual(calls, ['hdr EFMI', 'importer files'], 'nothing is written or armed for a launch that is refused');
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

test('EFMR starts the game itself after its files, the bridges and the other loaders are ready', async t => {
  const { loaders, write, games } = fixture(t);
  const calls = [], eff = service({ calls }), efmr = {}, gamePath = write('game/Endfield.exe');
  const official = { parent: write('launcher/1.6.0/Games.exe') };
  games.endfield.primaryLoader = 'efmr';
  loaders.register('endfield', 'eff', eff);
  const launch = launcher(t, { loaders, gamePath, calls, official, efmr, direct: 'EFMR', launch: () => ({ success: true }) });
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.deepEqual(calls, ['hdr EFMR', 'efmr files', 'bridge', 'prepare', 'enhance', 'efmr']);
  assert.deepEqual(JSON.parse(JSON.stringify(efmr.options)), { gamePath, launchParent: official.parent, args: ['--user-words'], libraries: [] });

  // OptiScaler goes along where it is ready. Without it the game still starts, and says so.
  efmr.libraries = ['OptiScaler.dll'];
  assert.deepEqual(await launch('DIRECT'), { success: true });
  assert.deepEqual([...efmr.options.libraries], efmr.libraries);
  efmr.skipped = 126;
  assert.equal((await launch('DIRECT')).notice, 'backend.enhance.notLoaded');
  Object.assign(efmr, { libraries: [], skipped: 0, notice: 'not ready' });
  assert.deepEqual(JSON.parse(JSON.stringify(await launch('DIRECT'))), { success: true, notice: 'not ready' });

  calls.length = 0;
  efmr.error = 'loader failed';
  assert.equal((await launch('DIRECT')).error, 'loader failed');
  assert.deepEqual(calls.slice(-4), ['prepare', 'enhance', 'efmr', 'cancel'], 'a game EFMR did not start leaves nothing waiting for it');

  calls.length = 0;
  assert.equal((await launch('EFMI')).success, false, 'EFMI has nothing to start while EFMR is the loader');
  assert.ok(!calls.includes('importer files'));
});

test('a parked primary loader lists its Mods by folder prefix, and switching it on makes it the current one', async t => {
  const { root, loaders, write, games } = fixture(t);
  games.endfield.modFolderPath = path.join(root, 'efmi');
  write('efmi/小刻/泳装/mod.ini');
  write('efmi/小刻/DISABLED_礼服/mod.ini');
  write('data/EFMR/Mods/小刻/原生/mod.ini');
  let activated = 0;
  loaders.register('endfield', 'efmr', { activate: async () => { activated += 1; } });
  // EFMI runs, EFMR is parked: its Mods are listed beside EFMI's and never join a launch.
  const ownFolder = () => path.join(root, games.endfield.primaryLoader === 'efmr' ? 'data/EFMR/Mods/小刻' : 'efmi/小刻');
  const list = () => loaders.entries({ gameId: 'endfield', characterName: '小刻', primaryCharacterPath: ownFolder(), taken: [],
    addedAtAccessor: { get: () => ({}) }, imageUrl: file => file });
  assert.deepEqual(list().map(entry => [entry.name, entry.enabled, entry.framework, entry.loader, entry.loaderLabel]), [['原生', true, 'efmr', 'efmr', 'EFMR']]);
  const parked = loaders.route('endfield', '小刻', '原生', path.join(root, 'efmi/小刻'));
  parked.service.setCharacterModEnabled(parked.mod, false);
  assert.ok(fs.existsSync(path.join(root, 'data/EFMR/Mods/小刻/DISABLED_原生')));
  assert.equal(loaders.characterCounts('endfield', '小刻', { modCount: 2, enabledCount: 1 }).loaders.efmr.enabledCount, 0);
  assert.deepEqual(await loaders.prepareLaunch('endfield'), { gameStarted: false });

  await loaders.setEnabled('endfield', 'efmr', false);
  assert.equal(games.endfield.primaryLoader, undefined, 'switching a parked loader off changes nothing');
  games.endfield.disabledLoaders = ['efmr'];
  await loaders.setEnabled('endfield', 'efmr', true);
  assert.deepEqual([activated, games.endfield.primaryLoader, games.endfield.loaderPicked, games.endfield.disabledLoaders], [1, 'efmr', true, []]);
  assert.deepEqual(loaders.describe('endfield').map(loader => [loader.id, loader.primary, loader.enabled]), [['efmr', true, true], ['efmi', false, false]]);
  // Now EFMI is the parked one, read from the game's Mod folder.
  assert.deepEqual(list().map(entry => [entry.name, entry.enabled, entry.loader]).sort(), [['泳装', true, 'efmi'], ['礼服', false, 'efmi']].sort());
  const disabled = loaders.route('endfield', '小刻', '礼服', path.join(root, 'data/EFMR/Mods/小刻'));
  disabled.service.setCharacterModEnabled(disabled.mod, true);
  assert.ok(fs.existsSync(path.join(root, 'efmi/小刻/礼服')));
  assert.deepEqual(loaders.primaryFields('endfield'), { loader: 'efmr', loaderLabel: 'EFMR' });
});

test('presets record the enabled Mods and state of the loaders beside the primary one, and touch only those recorded', async t => {
  const { loaders, write } = fixture(t);
  const disk = new Map([['小刻/泳装', true], ['小刻/礼服', false], ['佩丽卡/默认', true]]);
  const restored = [];
  const eff = service({
    characterMods: name => [...disk].filter(([key]) => key.startsWith(name + '/')).map(([key, enabled]) => ({ folder: key.split('/')[1], path: key, enabled })),
    setCharacterModEnabled: (mod, enabled) => disk.set(mod.path, enabled),
    readModState: mod => mod.path === '小刻/泳装' ? { 'state.ini': '[Values]\nskirt=1\n' } : {},
    restoreModStates: async entries => { restored.push(...entries.map(entry => [entry.mod.path, entry.state])); return { restored: entries.length, skipped: 0 }; }
  });
  loaders.register('endfield', 'eff', eff);
  for (const name of ['小刻', '佩丽卡']) write(`data/EFF/Mods/${name}/.keep`);
  // A Mod at the top of EFF's folder belongs to no character.
  write('data/EFF/Mods/Loose/mod.ini', '[Mod]\nformat=3\n');
  write('data/EFMR/Mods/小刻/停放/x.txt');
  const recorded = loaders.snapshotPresetLoaders('endfield');
  assert.deepEqual(Object.keys(recorded), ['eff'], 'the parked primary loader does not run, so it is not recorded');
  assert.deepEqual(recorded.eff.mods.sort((a, b) => a.modName.localeCompare(b.modName)), [
    { characterName: '小刻', modName: '泳装', state: { 'state.ini': '[Values]\nskirt=1\n' } },
    { characterName: '佩丽卡', modName: '默认' }
  ].sort((a, b) => a.modName.localeCompare(b.modName)));

  disk.set('小刻/泳装', false).set('小刻/礼服', true);
  assert.deepEqual(await loaders.applyPresetLoaders('endfield', undefined), { enabled: 0, disabled: 0, missing: 0, errors: [], statesRestored: 0, statesSkipped: 0, skippedLoaders: [], byLoader: [] });
  assert.equal(disk.get('小刻/礼服'), true, 'a preset without a record leaves the loader as it is');

  const withGone = { eff: { ...recorded.eff, mods: [...recorded.eff.mods, { characterName: '小刻', modName: '已删除' }] } };
  const result = await loaders.applyPresetLoaders('endfield', withGone, { skip: name => name === '佩丽卡' });
  assert.deepEqual([...disk], [['小刻/泳装', true], ['小刻/礼服', false], ['佩丽卡/默认', false]]);
  assert.deepEqual({ ...result, errors: result.errors.length }, { enabled: 1, disabled: 2, missing: 1, errors: 0, statesRestored: 1, statesSkipped: 0, skippedLoaders: [], byLoader: [{ label: 'EFF', disabled: 2 }] });
  assert.deepEqual(restored, [['小刻/泳装', { 'state.ini': '[Values]\nskirt=1\n' }]]);

  eff.restoreModStates = async entries => ({ restored: 0, skipped: entries.length });
  const running = await loaders.applyPresetLoaders('endfield', recorded);
  assert.deepEqual([running.statesSkipped, running.skippedLoaders], [1, ['EFF']]);

  // The built-in "no Mod" preset switches off every Mod of every loader beside the primary one, recorded or not,
  // and leaves their state alone; the parked primary loader's Mods stay as they are.
  restored.length = 0;
  disk.set('佩丽卡/默认', true);
  const none = await loaders.applyPresetLoaders('endfield', undefined, { disableAll: true });
  assert.deepEqual([...disk].filter(([, enabled]) => enabled), []);
  assert.deepEqual([none.disabled, none.byLoader, restored], [2, [{ label: 'EFF', disabled: 2 }], []]);
  assert.ok(fs.existsSync(path.join(process.env.QAQR_DATA_DIR, 'EFMR/Mods/小刻/停放')));
});
