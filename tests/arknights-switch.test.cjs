const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const { EventEmitter } = require('node:events');
const store = require('../app/src/main/mods/store.cjs');
const files = require('../app/src/main/games/arknights/files.cjs');
const layout = require('../app/src/main/games/arknights/layout.cjs');
const { modId } = require('../app/src/main/games/arknights/reload.cjs');

const skin = 'skinpack/char_377_gdglow.ab', base = 'chararts/char_377_gdglow.ab', name = '澄闪', outfit = 'char_377_gdglow_summer#12';
const serviceFile = require.resolve('../app/src/main/games/arknights/service.cjs');
const presetFile = require.resolve('../app/src/main/presets/service.cjs');
const context = { operators: { char_377_gdglow: name }, sections: { [name]: [{ nameZh: '夏卉 FA394', aliases: [outfit] }] }, index: null };

// Real IPC, SQLite, filing, deployment and reload index merging. No game, worker process or GPU.
function fixture(t) {
  const results = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(results, { recursive: true });
  const temp = fs.mkdtempSync(path.join(results, 'ark-switch-'));
  const previous = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = path.join(temp, 'profile');
  process.env.QAQR_DATA_DIR = path.join(temp, 'data');
  fs.mkdirSync(process.env.QAQR_USER_DATA);
  const root = path.join(process.env.QAQR_DATA_DIR, 'Arknights'), library = path.join(root, 'Mods');
  const destination = path.join(root, 'Resources'), bundleRoot = path.join(root, 'PC-Bundles');
  const handlers = new Map(), notices = [], patches = [], controls = {};
  const runtime = { running: false, protocol: 2, pid: 123, manifest: path.join(bundleRoot, 'manifest.tsv'), lastPatch: '' };
  const config = { currentConfig: { games: [] }, saveConfig: () => true };
  const directories = {
    ensureDefaultCharacterFolders() {}, CHARACTER_DIRECTORY_STATS_CACHE: new Map(),
    listCharacterDirectories(base, _game, listings) {
      return layout.characterFolders(base).map(entry => {
        listings?.set(entry.root, layout.versions(entry.root));
        return { displayName: entry.name, characterRootPath: entry.root };
      });
    },
    modFolders: folder => layout.versions(folder),
    getCanonicalCharacterConfigKey: value => value,
    resolveCharacterEntry: value => ({ displayName: value, characterRootPath: layout.characterRoot(library, value) }),
    resolveExistingStandardModDirectory: (character, mod) => layout.resolveMod(layout.characterRoot(library, character), mod),
  };
  const component = {
    resolveFile: () => 'fake.exe', state: () => ({}), packageInfo: () => ({ manifest: { capabilities: ['multi-mod-reload-v1'] } }),
    async runNative(args) {
      if (args[0] === '--status' || args[0] === '--runtime-status') return { ...runtime };
      if (controls.rejectPatch) throw Error('rejected patch');
      runtime.lastPatch = args[2];
      return { ...runtime };
    }
  };
  function routes(scope) {
    const groups = new Map();
    for (const [file, binding] of files.readBindings(scope).bindings) {
      if (!groups.has(binding.bundle)) groups.set(binding.bundle, []);
      groups.get(binding.bundle).push(path.relative(scope, file).replaceAll('\\', '/'));
    }
    return [...groups].map(([logical, inputs]) => ({ logical, inputs }));
  }
  function spawn() {
    const child = Object.assign(new EventEmitter(), { stdin: new EventEmitter(), stdout: new EventEmitter(), stderr: new EventEmitter() });
    child.stdin.end = raw => {
      const request = JSON.parse(raw);
      let reply;
      if (request.action === 'build-bundles') {
        const keys = new Set(request.affectedBundles);
        for (const scope of request.scopeSources || [request.scopeSource]) for (const group of routes(scope)) keys.add(group.logical);
        const bundles = routes(request.source).filter(group => keys.has(group.logical));
        const removedBundles = [...keys].filter(key => !bundles.some(group => group.logical === key)).map(logical => ({ logical }));
        patches.push([...keys]);
        fs.mkdirSync(request.output, { recursive: true });
        fs.writeFileSync(path.join(request.output, 'manifest.tsv'), 'fixture');
        reply = { success: true, bundles, removedBundles };
      } else {
        // The analyzer and exporter of a raw bundle: two parts of one outfit.
        const plans = ['illust_', 'front_'].map((prefix, id) => ({ id: String(id), matched: true, comparison: 'different', bundle: skin, target: prefix + outfit + '.png' }));
        if (request.output) {
          fs.mkdirSync(path.join(request.output, 'resources'), { recursive: true });
          const resources = plans.map(({ target }) => ({ file: 'resources/' + target, target, bundle: skin }));
          for (const { file } of resources) fs.writeFileSync(path.join(request.output, file), 'converted');
          fs.writeFileSync(path.join(request.output, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources }));
        }
        reply = { success: true, kind: 'bundle', baselineFingerprint: 'baseline', plans, written: request.output ? plans.length : 0 };
      }
      child.stdout.emit('data', Buffer.from(JSON.stringify(reply)));
      child.emit('close', 0);
    };
    return child;
  }
  const notifications = { notifyCharacterListChanged: (...args) => notices.push(args), notifyAllModWindowsChanged() {} };
  const settings = { getActiveGameScopeId: () => 'arknights', getModsPath: () => library, getGameById: () => ({ modFolderPath: library, gamePath: __filename }) };
  const job = { progress() {}, log() {}, onCancel() {} };
  const mocks = {
    electron: { app: { getAppPath: () => temp, getPath: () => process.env.QAQR_USER_DATA, whenReady: () => new Promise(() => {}), on() {} }, BrowserWindow: { getAllWindows: () => [] },
      ipcMain: { handle: (key, callback) => handlers.set(key, callback) } },
    'node:child_process': { spawn },
    '../settings.cjs': settings, '../games/settings.cjs': settings,
    '../../characters/catalog.cjs': { getCharacterAliasCandidates: () => [], getCharacterMappingEntry: () => null }, '../characters/catalog.cjs': {},
    '../../characters/directories.cjs': directories, '../characters/directories.cjs': directories,
    '../../characters/hidden.cjs': { assertCharacterVisible() {}, isCharacterHidden: () => false }, '../characters/hidden.cjs': { isCharacterHidden: () => false },
    '../../characters/skins.cjs': { assertSafeAppearancePathSegment: value => value },
    '../../config/store.cjs': config, '../config/store.cjs': config, './component.cjs': component,
    '../../core/logger.cjs': { logger: { event() {}, warn() {} } }, '../core/logger.cjs': { logger: { info() {}, warn() {}, error() {} } },
    '../../core/jobs.cjs': { jobs: { track: (_info, work) => work(job) } },
    '../../desktop/notifications.cjs': notifications, '../desktop/notifications.cjs': notifications,
    '../../mods/conflicts.cjs': { clearConflictCache() {} }, '../mods/conflicts.cjs': { clearConflictCache() {} },
    '../mods/loaders.cjs': { snapshotPresetLoaders: () => ({}) }, '../games/neverness/loader.cjs': {}, '../games/neverness/paks.cjs': {},
    '../overlay/window.cjs': {}, '../persist/service.cjs': {}, '../persist/tracking.cjs': {}, '../system/files.cjs': {},
    '../../ipc/characters.cjs': { storyCatalogue: async () => null },
    './names.cjs': { context: () => context },
    './thumbnails.cjs': { createThumbnails: () => ({ add() {}, visible() {}, sweep() {} }) },
    './preview.cjs': { createModPreview: ({ enabledBundles }) => { controls.enabledBundles = enabledBundles; return {}; } }
  };
  const settingsMigration = require.resolve('../app/src/main/games/arknights/settings-migration.cjs');
  const load = Module._load;
  t.mock.method(Module, '_load', function (id, parent, ...rest) {
    if (id === 'electron' || ([serviceFile, presetFile, settingsMigration].includes(parent?.filename) && Object.hasOwn(mocks, id))) return mocks[id];
    return load.call(this, id, parent, ...rest);
  });
  function start() {
    for (const file of [serviceFile, presetFile, settingsMigration]) delete require.cache[file];
    handlers.clear();
    const service = require(serviceFile);
    service.registerIpc();
    require(presetFile).registerIpc();
    service.initialize();
    return service;
  }
  t.after(() => {
    store.close();
    for (const file of [serviceFile, presetFile, settingsMigration]) delete require.cache[file];
    for (const [key, value] of Object.entries(previous)) if (value === undefined) delete process.env[key]; else process.env[key] = value;
    fs.rmSync(temp, { recursive: true, force: true });
  });
  // A package as an import unpacks it, before it is filed.
  function unpack(title, targets, { character = name, folder = layout.INCOMING } = {}) {
    const dir = path.join(library, folder, character, title), place = path.join(dir, 'resources', store.digest(title).slice(0, 16));
    fs.mkdirSync(place, { recursive: true });
    const resources = targets.map(([target, bundle = skin]) => {
      fs.writeFileSync(path.join(place, target), title + target);
      return { file: target, target, bundle };
    });
    fs.writeFileSync(path.join(place, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources }));
    return dir;
  }
  function run() {
    fs.mkdirSync(bundleRoot, { recursive: true });
    for (const [file, content] of [['manifest.tsv', 'fixture'], ['.qaqr-generated', 'fixture'], ['bundle-index.json', JSON.stringify({ schemaVersion: 1, bundles: routes(destination) })]]) fs.writeFileSync(path.join(bundleRoot, file), content);
    runtime.running = true;
  }
  const on = () => layout.characterFolders(library).flatMap(entry => layout.versions(entry.root)).filter(version => version.enabled).map(version => version.modName).sort();
  const mod = (part, version) => ({ characterName: name, modName: part + layout.SEPARATOR + version });
  const deployed = (part, version) => fs.existsSync(path.join(destination, modId(path.join(library, '干员', name, part, version))));
  const call = (channel, args) => handlers.get(channel)({}, args);
  return { root, library, unpack, start, run, on, mod, deployed, call, patches, controls, config, notices };
}
const art = '夏卉 FA394 · 立绘', battle = '夏卉 FA394 · 战斗小人', stage = '原皮 · 立绘 · 精二';
const pack = [['illust_' + outfit + '.png'], ['front_' + outfit + '.png'], ['front_' + outfit + '.skel']];

test('independent summon skins survive reload, confirm only real overlaps and release separately', async t => {
  const f = fixture(t), service = f.start();
  const bundle = 'skinpack/token_10003_cgbird_bird.ab';
  async function add(title, skin) {
    const targets = ['png', 'skel', 'atlas'].map(ext => ['token_10003_cgbird_bird_' + skin + '#1.' + ext, bundle]);
    const dir = await service.prepareImportedMod(f.unpack(title, targets, { character: '其他' }));
    const { characterName, modName } = layout.identify(f.library, dir);
    return { characterName, modName };
  }
  const witch = await add('挽歌', 'witch'), summer = await add('流辉', 'sightseer'), other = await add('另一份挽歌', 'witch');
  const others = [witch, summer, other];
  const pick = (choice, approval) => f.call('arknights:use-part', { choice, others, approval });
  const active = (...rows) => assert.deepEqual(f.on(), rows.map(row => row.modName).sort());
  assert.equal((await pick(witch)).success, true);
  assert.equal((await pick(summer)).success, true);
  active(witch, summer);
  await f.start().ready();
  active(witch, summer);
  f.run();
  const confirm = await pick(other);
  assert.ok(confirm.approval, confirm.error);
  assert.deepEqual(confirm.conflicts.map(item => item.modName), [witch.modName]);
  active(witch, summer);
  assert.equal(f.patches.length, 0, 'no patch before confirmation');
  assert.equal((await pick(other, confirm.approval)).success, true);
  active(other, summer);
  assert.deepEqual(f.patches, [[bundle]]);
  const stale = await pick(witch);
  assert.ok(stale.approval);
  assert.equal((await f.call('arknights:use-part', { choice: null, others: [other] })).success, true);
  assert.equal((await pick(witch, stale.approval)).success, false);
  active(summer);
  assert.equal((await f.call('arknights:use-versions', { use: [summer, witch] })).success, true);
  active(witch, summer);
  assert.equal((await pick(null)).success, true);
  active();
  const batch = await f.call('arknights:use-versions', { use: others });
  assert.deepEqual(batch.conflicts.map(item => item.modName), [witch.modName]);
  active();
  assert.equal((await f.call('arknights:use-versions', { use: others, approval: batch.approval })).success, true);
  active(summer, other);
});

test('an import is cut by part and switched off; a raw bundle is converted and filed by what it holds', async t => {
  const f = fixture(t), service = f.start(), installed = [];
  const first = await service.prepareImportedMod(f.unpack('澄闪 · 夏卉 FA394 · 立绘＋小人（A版）', pack), installed);
  assert.deepEqual(installed.map(item => layout.identify(f.library, item).modName), [battle + '›A版', art + '›A版']);
  assert.equal(first, installed[0]);
  const raw = path.join(f.library, layout.INCOMING, '其他', '下载的包');
  fs.mkdirSync(raw, { recursive: true });
  fs.writeFileSync(path.join(raw, 'char_377_gdglow.ab'), 'UnityFS');
  const converted = [];
  await service.prepareImportedMod(raw, converted);
  assert.deepEqual(converted.map(item => layout.identify(f.library, item).modName), [battle + '›下载的包', art + '›下载的包']);
  assert.equal(fs.readFileSync(path.join(f.root, JSON.parse(store.get(store.owner(converted[0]), 'conversion')).original), 'utf8'), 'UnityFS');
  assert.deepEqual(f.on(), []);
  assert.deepEqual(fs.readdirSync(f.library).filter(entry => entry !== layout.MARKER).sort(), ['其他', '干员']);
  assert.deepEqual(await service.toggleMod({ ...f.mod(art, '没有'), enable: true }).then(result => result.success), false);
});

test('switching a version on takes the part from the one that had it, and the running game gets that bundle alone', async t => {
  const f = fixture(t), service = f.start();
  for (const version of ['A版', 'B版']) await service.prepareImportedMod(f.unpack(`澄闪 · 夏卉 FA394 · 立绘＋小人（${version}）`, [...pack, ['illust_char_377_gdglow_2.png', base]]));
  const all = await f.call('arknights:use-versions', { use: [f.mod(art, 'A版'), f.mod(battle, 'A版'), f.mod(stage, 'A版')] });
  assert.equal(all.success, true, all.error);
  assert.deepEqual(f.on(), [stage + '›A版', battle + '›A版', art + '›A版']);
  f.run();
  const result = await service.toggleMod({ ...f.mod(stage, 'B版'), enable: true });
  assert.equal(result.success, true, result.error);
  assert.deepEqual(result.displaced, [stage + '›A版']);
  assert.equal(result.autoReloaded, true);
  assert.deepEqual(f.patches, [[base]]);
  assert.deepEqual(f.on(), [stage + '›B版', battle + '›A版', art + '›A版']);
  assert.ok(f.deployed(stage, 'B版') && !f.deployed(stage, 'A版'));
  assert.deepEqual(f.controls.enabledBundles(new Set([base])).map(item => item.modName), [stage + '›B版']);
  // The page that still shows the older state is refused; a failed live patch puts every folder back.
  const others = ['A版', 'B版'].map(version => f.mod(stage, version));
  const stale = await f.call('arknights:use-part', { choice: others[0], others, expected: { [name + '/' + others[0].modName]: true } });
  assert.equal(stale.success, false);
  f.controls.rejectPatch = true;
  const question = await f.call('arknights:use-part', { choice: others[0], others });
  assert.ok(question.approval);
  const failed = await f.call('arknights:use-part', { choice: others[0], others, approval: question.approval });
  assert.equal(failed.success, false);
  assert.deepEqual(f.on(), [stage + '›B版', battle + '›A版', art + '›A版']);
  assert.ok(f.deployed(stage, 'B版'));
  f.controls.rejectPatch = false;
  assert.equal((await f.call('arknights:use-part', { choice: null, others })).success, true);
  assert.deepEqual(f.on(), [battle + '›A版', art + '›A版']);
});

test('the toggle queue swaps versions in one commit, and a preset is a whole set', async t => {
  const f = fixture(t), service = f.start();
  for (const version of ['A版', 'B版']) await service.prepareImportedMod(f.unpack(`澄闪 · 夏卉 FA394 · 立绘＋小人（${version}）`, pack));
  const batch = {};
  const first = await service.toggleMod({ ...f.mod(art, 'A版'), enable: true, autoReload: false, batch });
  const second = await service.toggleMod({ ...f.mod(art, 'B版'), enable: true, autoReload: false, batch });
  await service.commitToggleBatch(batch);
  assert.equal(first.success && second.success, true);
  assert.deepEqual(f.on(), [art + '›B版']);
  const saved = await f.call('preset:create', { name: '一套' });
  assert.equal(saved.success, true, saved.error);
  await service.toggleMod({ ...f.mod(art, 'A版'), enable: true });
  await service.toggleMod({ ...f.mod(battle, 'A版'), enable: true });
  const { presets } = await f.call('preset:list');
  const applied = await f.call('preset:activate', presets.find(preset => preset.name === '一套').id);
  assert.equal(applied.success, true, applied.error);
  assert.deepEqual(f.on(), [art + '›B版']);
});

test('a library of the older layout is brought over when the manager starts, presets and dates with it', async t => {
  const f = fixture(t);
  const old = (title, targets) => f.unpack(title, targets, { folder: '' });
  old('澄闪 · 夏卉 FA394 · 立绘＋小人（A版）', pack);
  old('DISABLED_澄闪 · 夏卉 FA394 · 立绘＋小人（B版）', pack);
  const presets = path.join(process.env.QAQR_USER_DATA, 'presets.json');
  fs.writeFileSync(presets, JSON.stringify({ presetsByGame: { arknights: { presets: [{ id: 'one', name: '混搭', mods: [
    { characterName: name, modName: '澄闪 · 夏卉 FA394 · 立绘＋小人（A版）', enabled: true, bundleKeys: null },
    { characterName: name, modName: '澄闪 · 夏卉 FA394 · 立绘＋小人（B版）', enabled: true, bundleKeys: [skin + '::battle::' + outfit] }
  ] }], activePresetId: null } } }));
  f.config.currentConfig.modAddedAt = { 'game:arknights': { [name + '/澄闪 · 夏卉 FA394 · 立绘＋小人（A版）']: 42 } };
  const service = f.start();
  assert.equal((await service.toggleMod({ ...f.mod(art, 'A版'), enable: false })).success, false, 'nothing changes while it runs');
  await service.ready();
  assert.deepEqual(f.on(), [battle + '›A版', art + '›A版']);
  assert.equal(f.config.currentConfig.modAddedAt['game:arknights'][name + '/' + art + '›A版'], 42);
  assert.equal((await f.call('preset:activate', 'one')).success, true);
  assert.deepEqual(f.on(), [battle + '›B版', art + '›A版']);
  const status = await f.call('arknights:status');
  assert.ok(status.layout.backup.bytes > 0);
  assert.equal((await f.call('arknights:layout-backup', { action: 'remove' })).backup, null);
  // The next start finds nothing to do.
  await f.start().ready();
  assert.deepEqual(f.on(), [battle + '›B版', art + '›A版']);
});

test('a renamed version keeps its place in presets, whether it was renamed in the manager or in Explorer', async t => {
  const f = fixture(t), service = f.start();
  await service.prepareImportedMod(f.unpack('澄闪 · 夏卉 FA394 · 立绘＋小人（A版）', pack));
  await f.call('arknights:use-versions', { use: [f.mod(art, 'A版'), f.mod(battle, 'A版')] });
  await f.call('preset:create', { name: '一套' });
  f.config.currentConfig.pinnedMods = { [name]: [art + '›A版'] };
  const renamed = await service.renameVersion({ ...f.mod(art, 'A版'), name: '红/色' });
  assert.equal(renamed.modName, art + '›红_色');
  assert.equal(JSON.parse(store.get(store.owner(renamed.newPath), 'metadata')).displayName, '红/色');
  const folder = path.join(f.library, '干员', name, battle);
  fs.renameSync(path.join(folder, 'A版'), path.join(folder, '我的 Chibi'));
  await service.tend();
  assert.deepEqual(f.on(), [battle + '›我的 Chibi', art + '›红_色']);
  assert.ok(f.deployed(art, '红_色') && f.deployed(battle, '我的 Chibi') && !f.deployed(battle, 'A版'));
  assert.deepEqual(f.config.currentConfig.pinnedMods, { [name]: [art + '›红_色'] });
  await f.call('arknights:use-versions', { release: [f.mod(art, '红_色'), f.mod(battle, '我的 Chibi')] });
  const { presets } = await f.call('preset:list');
  assert.equal((await f.call('preset:activate', presets.find(preset => preset.name === '一套').id)).success, true);
  assert.deepEqual(f.on(), [battle + '›我的 Chibi', art + '›红_色']);
});
