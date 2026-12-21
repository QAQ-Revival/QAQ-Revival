const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const { EventEmitter } = require('node:events');
const { Worker } = require('node:worker_threads');
const store = require('../app/src/main/mods/store.cjs');
const files = require('../app/src/main/games/arknights/files.cjs');
const selection = require('../app/src/main/games/arknights/bundle-selection.cjs');
const { modId } = require('../app/src/main/games/arknights/reload.cjs');
const { MARKER, fingerprint, findConflicts } = require('../app/src/main/games/arknights/deployment.cjs');

const skin = 'skinpack/char_377_gdglow.ab', story = 'avg/characters/demo.ab', cg = 'avg/imgs/cg.ab';
const serviceFile = require.resolve('../app/src/main/games/arknights/service.cjs');
const name = '澄闪';

// Exercise actual IPC, SQLite, deployment and reload index merging. No game, real worker or GPU.
function fixture(t) {
  const base = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(base, { recursive: true });
  const temp = fs.mkdtempSync(path.join(base, 'ark-selection-'));
  const previous = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = path.join(temp, 'profile');
  process.env.QAQR_DATA_DIR = path.join(temp, 'data');
  const root = path.join(process.env.QAQR_DATA_DIR, 'Arknights'), library = path.join(root, 'Mods');
  const destination = path.join(root, 'Resources'), bundleRoot = path.join(root, 'PC-Bundles');
  const characterRootPath = path.join(library, name);
  const dir = (mod, off = false) => path.join(characterRootPath, (off ? 'DISABLED_' : '') + mod);
  const deployed = mod => path.join(destination, modId(dir(mod)));
  const handlers = new Map(), notices = [], patches = [];
  const runtime = { running: false, protocol: 2, pid: 123, manifest: path.join(bundleRoot, 'manifest.tsv'), lastPatch: '' };
  const config = { currentConfig: {}, saveConfig: () => true };
  const controls = {};
  const directories = {
    ensureDefaultCharacterFolders() {},
    listCharacterDirectories(_base, _game, listings) {
      listings.set(characterRootPath, fs.readdirSync(characterRootPath, { withFileTypes: true }));
      return [{ displayName: name, characterRootPath }];
    },
    resolveExistingStandardModDirectory(_, mod) { return { modPath: fs.existsSync(dir(mod)) ? dir(mod) : dir(mod, true) }; }
  };
  const component = {
    resolveFile: () => 'fake.exe', packageInfo: () => ({ manifest: { capabilities: ['multi-mod-reload-v1'] } }),
    async runNative(args) {
      if (args[0] === '--status' || args[0] === '--runtime-status') return { ...runtime };
      assert.equal(args[0], '--reload');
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
      const keys = new Set(request.affectedBundles);
      for (const scope of request.scopeSources || [request.scopeSource]) for (const group of routes(scope)) keys.add(group.logical);
      const bundles = routes(request.source).filter(group => keys.has(group.logical));
      const removedBundles = [...keys].filter(key => !bundles.some(group => group.logical === key)).map(logical => ({ logical }));
      patches.push({ bundles, removedBundles, keys: [...keys] });
      fs.mkdirSync(request.output, { recursive: true });
      fs.writeFileSync(path.join(request.output, 'manifest.tsv'), 'fixture');
      child.stdout.emit('data', Buffer.from(JSON.stringify({ success: true, bundles, removedBundles })));
      child.emit('close', 0);
    };
    return child;
  }
  const mocks = {
    electron: { app: { getAppPath: () => temp, whenReady: () => new Promise(() => {}), on() {} },
      ipcMain: { handle: (key, callback) => handlers.set(key, callback) } },
    'node:child_process': { spawn },
    '../settings.cjs': { getGameById: () => ({ modFolderPath: library }) },
    '../../characters/catalog.cjs': { getCharacterAliasCandidates: () => [] },
    '../../characters/directories.cjs': directories,
    '../../characters/hidden.cjs': { assertCharacterVisible() {}, isCharacterHidden: () => false },
    '../../characters/skins.cjs': { assertSafeAppearancePathSegment: value => value },
    '../../config/store.cjs': config, './component.cjs': component,
    '../../core/logger.cjs': { logger: { event() {} } },
    '../../desktop/notifications.cjs': { notifyCharacterListChanged: (...args) => notices.push(args) },
    '../../mods/conflicts.cjs': { clearConflictCache() {} },
    './preview.cjs': { createModPreview: ({ enabledBundles }) => { controls.enabledBundles = enabledBundles; return {}; } }
  };
  const load = Module._load;
  t.mock.method(Module, '_load', function (id, parent, ...rest) {
    if (id === 'electron' || (parent?.filename === serviceFile && mocks[id])) return mocks[id];
    return load.call(this, id, parent, ...rest);
  });
  delete require.cache[serviceFile];
  const service = require(serviceFile);
  service.registerIpc();
  t.after(() => {
    store.close();
    delete require.cache[serviceFile];
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key]; else process.env[key] = value;
    }
    assert.equal(path.dirname(fs.realpathSync(temp)), base);
    fs.rmSync(temp, { recursive: true, force: true });
  });
  function add(mod, groups, { disabled = false, managed = false } = {}) {
    const target = dir(mod, disabled);
    for (const [folder, list] of Object.entries(groups)) {
      const parent = path.join(target, folder);
      fs.mkdirSync(parent, { recursive: true });
      const resources = list.map(([file, bundle, target = file, appearanceAliases = ['fixture']]) => {
        fs.writeFileSync(path.join(parent, file), mod + '/' + file);
        return { file, bundle, target, appearanceAliases };
      });
      const bundleAssets = Object.fromEntries(resources.map(({ bundle }) => [bundle, ['assets/' + bundle]]));
      fs.writeFileSync(path.join(parent, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources, bundleAssets }));
    }
    if (managed) for (const document of files.storeBindings(target)) fs.unlinkSync(path.join(target, document.relative));
    return target;
  }
  function start() {
    fs.mkdirSync(bundleRoot, { recursive: true });
    fs.writeFileSync(runtime.manifest, 'fixture');
    fs.writeFileSync(path.join(bundleRoot, '.qaqr-generated'), 'fixture');
    fs.writeFileSync(path.join(bundleRoot, 'bundle-index.json'), JSON.stringify({ schemaVersion: 1, bundles: routes(destination) }));
    runtime.running = true;
  }
  const change = (modName, keys, enable, extra) => handlers.get('arknights:set-bundles')({}, { characterName: name, modName, keys, enable, ...extra });
  const use = args => handlers.get('arknights:use-part')({}, args);
  return { dir, add, change, use, start, service, root, library, destination, bundleRoot, deployed, patches, runtime, controls, config, notices, routes };
}

test('a bound import starts disabled and lists logical keys, while raw ABs still require conversion', async t => {
  const f = fixture(t);
  const bound = f.add('PC', { sub: [['portrait.png', 'Avg/Characters/Demo.123ABC.ab'], ['other.png', cg]] });
  const parts = [];
  const disabled = await f.service.prepareImportedMod(bound, parts);
  assert.equal(parts[0], disabled);
  assert.equal(parts.length, 2);
  assert.deepEqual(parts.map(dir => selection.available(dir).bundles.map(item => [item.bundle, item.enabled])), [[[story, false]], [[cg, false]]]);
  const raw = f.dir('Raw', true);
  const loose = f.dir('Loose', true);
  for (const dir of [raw, loose]) fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(raw, 'original.ab'), 'UnityFS');
  fs.writeFileSync(path.join(loose, 'illust_char_377_gdglow.png'), 'unbound');
  assert.equal((await f.change('Raw', null, true)).success, false);
  assert.ok(fs.existsSync(f.dir('Raw', true)));
  assert.equal((await f.change('Loose', [cg], true)).success, false);
  assert.equal((await f.change('Loose', null, true)).success, true);
  assert.equal((await f.change('Loose', null, false)).success, true);
  assert.equal((await f.service.toggleMod({ characterName: name, modName: 'Loose', enable: true })).success, true);
  assert.equal(fs.existsSync(path.join(f.deployed('Loose'), 'illust_char_377_gdglow.png')), true);
  await new Promise(setImmediate);
});

test('legacy loose artwork and Spine files switch independently without writing a manifest', async t => {
  const f = fixture(t);
  const dir = f.dir('Legacy');
  fs.mkdirSync(dir, { recursive: true });
  const id = 'char_4152_morphs';
  const art = ['illust_' + id + '_1.png', 'illust_' + id + '_2.png'];
  const battle = ['front_', 'back_'].flatMap(side => ['.skel', '.atlas', '.png'].map(ext => side + id + ext));
  for (const file of [...art, ...battle]) fs.writeFileSync(path.join(dir, file), file);
  const groups = selection.available(dir).bundles;
  assert.deepEqual(groups.map(g => [g.kind, g.stage, g.targets.length]), [
    ['battle', undefined, 6], ['illustration', '1', 1], ['illustration', '2', 1]
  ]);
  assert.equal((await f.change('Legacy', [groups[0].key], false)).success, true);
  const deployed = () => files.walk(f.deployed('Legacy')).map(file => file.name).sort();
  assert.deepEqual(deployed(), art);
  assert.equal((await f.change('Legacy', [groups[1].key], false)).success, true);
  assert.deepEqual(deployed(), [art[1]]);
  assert.equal((await f.change('Legacy', [groups[0].key], true)).success, true);
  assert.deepEqual(deployed(), [...battle, art[1]].sort());
  assert.equal(files.readBindings(dir).bindings.size, 0);
  await new Promise(setImmediate);
});

test('nested physical and managed selections filter resources, hints, conflicts and launch deployment across restart', async t => {
  const f = fixture(t);
  const tagged = 'Avg/Characters/Demo.1a2B3c.AB';
  f.add('mixed', { sub: [['a.png', tagged], ['b.png', cg]], other: [['voice.wav', 'audio/v.ab']] }, { disabled: true, managed: true });
  fs.writeFileSync(path.join(f.dir('mixed', true), 'loose.png'), 'unbound');
  f.add('physical', { sub: [['a.png', story], ['b.png', cg]] }, { disabled: true });
  assert.equal((await f.change('mixed', ['../x.ab'], true)).success, false);
  assert.equal((await f.change('mixed', ['audio/v.ab'], true)).success, false);
  assert.equal((await f.change('mixed', [story], true)).enabled, true);
  assert.equal((await f.change('physical', [cg], true)).success, true);
  const file = path.join(f.deployed('mixed'), 'sub', files.RESOURCE_MANIFEST);
  const manifest = JSON.parse(fs.readFileSync(file));
  assert.deepEqual(Object.keys(manifest.bundleAssets), [story]);
  assert.equal(manifest.resources[0].bundle, story);
  assert.deepEqual(manifest.resources[0].appearanceAliases, ['fixture']);
  assert.equal(manifest.resources.length, 1);
  assert.equal(fs.existsSync(path.join(f.deployed('mixed'), 'loose.png')), false);
  assert.equal(fs.existsSync(path.join(f.deployed('mixed'), 'other')), false);
  assert.equal(fs.existsSync(path.join(f.dir('mixed'), 'sub', files.RESOURCE_MANIFEST)), false);
  assert.equal(files.readBindings(f.dir('physical')).bindings.size, 2);
  assert.equal(files.readBindings(f.deployed('physical')).bindings.size, 1);
  assert.deepEqual(f.controls.enabledBundles().map(mod => mod.bundles), [[story], [cg]]);
  assert.deepEqual(findConflicts(f.service.enabledEntries()), []);
  const before = fingerprint(f.destination);
  store.close();
  assert.deepEqual(selection.getSelection(f.dir('mixed')), [story]);
  const worker = new Worker(require.resolve('../app/src/main/games/arknights/deployment-worker.cjs'), { workerData: {
    ...f.service.paths(), dataRoot: process.env.QAQR_DATA_DIR, entries: f.service.enabledEntries(), current: {}, cached: null
  } });
  const result = await new Promise((resolve, reject) => { worker.once('message', resolve); worker.once('error', reject); });
  assert.equal(result.fingerprint, before);
  assert.equal(result.summary.fileCount, 2);
  const blocked = await f.change('physical', [tagged], true);
  assert.equal(blocked.success, false);
  assert.equal(blocked.conflicts.length, 1);
  assert.equal(blocked.conflicts[0].bundle, story);
  assert.deepEqual(selection.getSelection(f.dir('physical')), [cg]);
  assert.equal(fingerprint(f.destination), before);
  const approved = await f.change('physical', [story], true, { confirmedConflictIds: [blocked.conflicts[0].id] });
  assert.equal(approved.success, true, approved.error);
  assert.equal(JSON.parse(fs.readFileSync(path.join(f.destination, MARKER))).approvedResourcePairs.length, 1);
  assert.equal((await f.change('physical', [story], false)).success, true);
  fs.writeFileSync(path.join(f.dir('physical'), 'sub/a.png'), 'new bytes');
  assert.equal((await f.change('physical', [story], true)).success, false, 'changed file needs new approval');
});

test('three Mods share 15, 13 and 11 different objects in one AB; switching one updates only that route', async t => {
  const f = fixture(t);
  for (const count of [15, 13, 11]) {
    const rows = Array.from({ length: count }, (_, i) => ['object' + count + '_' + i + '.png', skin]);
    if (count === 15) rows.push(['story.png', story], ['scene.png', cg]);
    f.add('set' + count, { nested: rows }, { managed: count !== 13 });
  }
  f.service.sync();
  assert.equal(f.routes(f.destination).find(group => group.logical === skin).inputs.length, 39);
  f.start();
  const stable = ['set11/nested/object11_0.png', 'set13/nested/object13_0.png', 'set15/nested/story.png'].map(relative => {
    const [mod, ...rest] = relative.split('/');
    return path.join(f.deployed(mod), ...rest);
  });
  const identity = () => stable.map(file => { const s = fs.statSync(file, { bigint: true }); return [s.ino, s.nlink, s.ctimeNs, s.mtimeNs]; });
  const before = identity();
  const result = await f.change('set15', [skin], false);
  assert.equal(result.success, true, result.error);
  assert.equal(result.autoReloaded, true);
  assert.equal(result.enabled, true);
  assert.deepEqual(f.patches[0].keys, [skin]);
  assert.equal(f.patches[0].bundles[0].inputs.length, 24);
  assert.deepEqual(f.patches[0].removedBundles, []);
  assert.deepEqual(identity(), before);
  assert.equal((await f.change('set15', [skin], true)).success, true);
  assert.deepEqual(f.patches[1].keys, [skin]);
  assert.equal(f.patches[1].bundles[0].inputs.length, 39);
  assert.deepEqual(identity(), before);
  assert.equal((await f.change('set15', [cg, skin], false)).success, true);
  assert.equal((await f.change('set15', [story], false)).enabled, false);
  assert.equal(fs.existsSync(f.dir('set15', true)), true);
  assert.deepEqual(f.patches.at(-1).removedBundles, [{ logical: story }]);
  assert.deepEqual(selection.getSelection(f.dir('set15', true)), [story]);
  assert.equal((await f.service.toggleMod({ characterName: name, modName: 'set15', enable: true })).success, true);
  assert.deepEqual(f.routes(f.deployed('set15')).map(group => group.logical), [story]);
  assert.equal((await f.change('set15', null, true)).success, true);
  assert.equal(selection.getSelection(f.dir('set15')), null);
  assert.equal(f.routes(f.deployed('set15')).length, 3);
});

test('rejected live patches roll back preferences, deployment, last-key rename and notifications', async t => {
  const f = fixture(t);
  f.add('pack', { sub: [['a.png', story], ['b.png', cg]] }, { disabled: true });
  assert.equal((await f.change('pack', [story], true)).success, true);
  const before = fingerprint(f.destination);
  f.start();
  f.controls.rejectPatch = true;
  for (const [keys, enable] of [[[cg], true], [[story], false]]) {
    const result = await f.change('pack', keys, enable);
    assert.equal(result.success, false);
    assert.match(result.error, /rejected patch/);
    assert.equal(fs.existsSync(f.dir('pack')), true);
    assert.deepEqual(selection.getSelection(f.dir('pack')), [story]);
    assert.equal(fingerprint(f.destination), before);
    assert.deepEqual(f.routes(f.deployed('pack')).map(group => group.logical), [story]);
    assert.equal(f.notices.length, 1);
  }
});

test('preset swaps validate only the final selection; invalid keys roll back the entire batch', async t => {
  const f = fixture(t);
  for (const mod of ['old', 'new']) f.add(mod, { sub: [['a.png', story], ['b.png', cg]] }, { disabled: mod === 'new' });
  f.service.sync();
  const request = (modName, enable, bundleKeys) => ({ characterName: name, modName, enable, bundleKeys });
  const swap = await f.service.applyPresetToggles([request('new', true, [story]), request('old', false)]);
  assert.equal(swap.success, true, swap.error);
  const before = fingerprint(f.destination);
  const failed = await f.service.applyPresetToggles([request('new', true, [cg]), request('old', true, ['missing.ab'])]);
  assert.equal(failed.success, false);
  assert.equal(fs.existsSync(f.dir('old', true)), true);
  assert.deepEqual(selection.getSelection(f.dir('new')), [story]);
  assert.equal(fingerprint(f.destination), before);
  assert.deepEqual(f.notices, []);
  const batch = {};
  await f.service.toggleMod({ ...request('new', false), autoReload: false, batch });
  await f.service.toggleMod({ ...request('old', true, [cg]), autoReload: false, batch });
  await f.service.commitToggleBatch(batch);
  assert.equal(batch.changed.length, 2);
  assert.deepEqual(f.routes(f.destination).map(group => group.logical), [cg]);
});

test('an old parent choice expands across nested documents; battle front and back switch together without touching the base or another outfit', async t => {
  const f = fixture(t);
  const first = 'char_377_gdglow_summer#1', second = 'char_377_gdglow_winter#2';
  const battle = skin + '::battle::' + first, base = skin + '::base::' + first;
  const art = skin + '::illustration::' + first, other = skin + '::illustration::' + second;
  const original = f.add('outfits', {
    a: [
      ['body.png', skin, 'illust_' + first + '.png', [first]],
      ['mask.png', skin, 'illust_' + first + '[alpha].png', [first]],
      ['front.skel', skin, 'front_' + first + '.skel', [first]],
      ['base.skel', skin, 'build_' + first + '.skel', [first]]
    ],
    unrelated: [['story.png', story]]
  }, { managed: true });
  f.add('outfits', { b: [
    ['back.skel', skin, 'back_' + first + '.skel', [first]],
    ['other.png', skin, 'illust_' + second + '.png', [second]]
  ] });
  f.add('another', { nested: [['base2.skel', skin, 'build_' + second + '.skel', [second]]] });
  selection.setSelection(original, [skin]);
  const list = () => selection.available(original).bundles;
  const chosen = () => list().filter(group => group.enabled).map(group => group.key).sort();
  const inputs = () => [...files.readBindings(f.deployed('outfits')).bindings.keys()].map(file => path.basename(file)).sort();
  assert.deepEqual(chosen(), [art, battle, base, other].sort());
  assert.equal(list().find(group => group.key === battle).targets.length, 2);
  f.service.sync();
  f.start();
  const removed = await f.change('outfits', [battle], false);
  assert.equal(removed.success, true, removed.error);
  assert.deepEqual(chosen(), [art, base, other].sort());
  assert.deepEqual(inputs(), ['base.skel', 'body.png', 'mask.png', 'other.png']);
  assert.deepEqual(f.patches.at(-1).keys, [skin]);
  assert.equal(f.patches.at(-1).bundles[0].inputs.length, 5, 'other Mod remains in this AB');
  assert.equal(f.controls.enabledBundles().filter(mod => mod.modName === 'outfits')[0].bundles[0], skin);
  store.close();
  assert.deepEqual(selection.getSelection(original), [art, base, other].sort());
  assert.equal((await f.change('outfits', [art], false)).success, true);
  assert.deepEqual(inputs(), ['base.skel', 'other.png']);
  assert.equal((await f.change('outfits', [battle], true)).success, true);
  assert.deepEqual(inputs(), ['back.skel', 'base.skel', 'front.skel', 'other.png']);
  assert.deepEqual(f.patches.at(-1).keys, [skin]);
  assert.equal((await f.change('outfits', [skin], true)).success, true);
  assert.deepEqual(selection.getSelection(original), [skin]);
  assert.equal(inputs().length, 6);
  assert.equal((await f.service.applyPresetToggles([{ characterName: name, modName: 'outfits', enable: true, bundleKeys: [battle] }])).success, true);
  assert.deepEqual(inputs(), ['back.skel', 'front.skel']);
  assert.deepEqual(chosen(), [battle]);
  const index = { bundles: [skin], items: [
    { id: 'art', source: skin, kind: 'image', name: first + '.png' },
    { id: 'front', source: skin, kind: 'spine', role: 'front', name: 'front_' + first },
    { id: 'back', source: skin, kind: 'spine', role: 'back', name: 'back_' + first },
    { id: 'battle', source: skin, kind: 'spine', role: 'battle', name: first },
    { id: 'base', source: skin, kind: 'spine', role: 'build', name: 'build_' + first },
    { id: 'otherBase', source: skin, kind: 'spine', role: 'build', name: 'build_' + second }
  ] };
  const markers = selection.replacements(index, f.controls.enabledBundles);
  assert.deepEqual(markers.art, [], 'same skin, unselected illustration');
  assert.deepEqual(markers.base, [], 'same skin, unselected base chibi');
  assert.equal(markers.front[0].key, battle);
  assert.deepEqual(markers.back, markers.front);
  assert.deepEqual(markers.battle, markers.front);
  assert.equal(markers.otherBase[0].modName, 'another');
  assert.equal(markers[skin].length, 2);
  assert.ok(markers[skin].every(item => !item.conflict));
  assert.equal(files.readBindings(original).bindings.size, 7, 'neither source document was rewritten');
});

test('a disabled skin object causes no conflict, a competing one needs consent and a failed patch restores the child set', async t => {
  const f = fixture(t);
  const outfit = 'char_377_gdglow_summer#1';
  const art = skin + '::illustration::' + outfit, base = skin + '::base::' + outfit;
  const common = 'illust_' + outfit + '.png';
  const folder = f.add('partial', { sub: [['art.png', skin, common, [outfit]], ['base.png', skin, 'build_' + outfit + '.png', [outfit]]] });
  f.add('other', { sub: [['replace.png', skin, common, [outfit]]] });
  selection.setSelection(folder, [base]);
  f.service.sync();
  f.start();
  assert.deepEqual(findConflicts(f.service.enabledEntries()), []);
  const response = await f.change('partial', [art], true);
  assert.equal(response.success, false);
  assert.equal(response.conflicts.length, 1);
  assert.equal(response.conflicts[0].bundle, skin);
  assert.equal(f.patches.length, 0);
  f.controls.rejectPatch = true;
  const retry = await f.change('partial', [art], true, { confirmedConflictIds: [response.conflicts[0].id] });
  assert.equal(retry.success, false);
  assert.match(retry.error, /rejected patch/);
  assert.deepEqual(selection.getSelection(folder), [base]);
  assert.equal(f.config.currentConfig.arknightsConflictApprovals, undefined);
  assert.equal(fs.existsSync(path.join(f.deployed('partial'), 'sub/art.png')), false);
  assert.equal((await f.change('partial', [art], true)).conflicts.length, 1);
  const stale = skin + '::battle::' + outfit;
  assert.equal((await f.change('partial', [stale], true)).success, false);
  assert.deepEqual(selection.getSelection(folder), [base]);
});

test('a part goes to one Mod while the others keep the rest of theirs, a stale page is refused and the game can take it back', async t => {
  const f = fixture(t);
  const outfit = 'char_377_gdglow_summer#1';
  const art = skin + '::illustration::' + outfit, base = skin + '::base::' + outfit;
  const both = () => ({ sub: [['art.png', skin, 'illust_' + outfit + '.png', [outfit]], ['base.png', skin, 'build_' + outfit + '.png', [outfit]]] });
  f.add('first', both());
  f.add('second', both(), { disabled: true });
  f.service.sync();
  f.start();
  const mods = ['first', 'second'].map(modName => ({ characterName: name, modName }));
  const deployed = (mod, file) => fs.existsSync(path.join(f.deployed(mod), 'sub', file));
  const taken = await f.use({ key: art, choice: mods[1], others: mods, expected: { [name + '/first']: true, [name + '/second']: false } });
  assert.equal(taken.success, true, JSON.stringify(taken));
  assert.deepEqual(taken.changed.map(item => [item.modName, item.enabled]), [['first', true], ['second', true]]);
  assert.deepEqual(selection.getSelection(f.dir('first')), [base]);
  assert.deepEqual(selection.getSelection(f.dir('second')), [art]);
  assert.deepEqual([deployed('first', 'art.png'), deployed('first', 'base.png'), deployed('second', 'art.png'), deployed('second', 'base.png')], [false, true, true, false]);
  assert.deepEqual(findConflicts(f.service.enabledEntries()), []);
  const stale = await f.use({ key: art, choice: mods[0], others: mods, expected: { [name + '/first']: true } });
  assert.equal(stale.success, false);
  assert.deepEqual(selection.getSelection(f.dir('second')), [art]);
  assert.equal((await f.use({ key: skin + '::battle::' + outfit, choice: mods[0], others: mods })).success, false);
  const original = await f.use({ key: art, choice: null, others: mods });
  assert.equal(original.success, true, JSON.stringify(original));
  assert.equal(fs.existsSync(f.dir('second', true)), true);
  assert.deepEqual(selection.getSelection(f.dir('first')), [base]);
  assert.equal(deployed('first', 'base.png'), true);
  assert.equal((await f.use({ key: art, choice: null, others: mods })).changed.length, 0);
});

test('a choice saved under the older artwork key covers every elite stage, and one stage can then be switched alone', async t => {
  const f = fixture(t);
  const art = 'chararts/char_377_gdglow.ab', id = 'char_377_gdglow';
  const older = art + '::illustration::' + id, first = older + '_1', second = older + '_2', base = art + '::base::' + id;
  const folder = f.add('stages', { sub: [['a.png', art, 'illust_' + id + '_1.png', [id]], ['b.png', art, 'illust_' + id + '_2.png', [id]], ['c.png', art, 'build_' + id + '.png', [id]]] });
  selection.setSelection(folder, [older]);
  assert.deepEqual(selection.available(folder).bundles.map(item => [item.key, item.enabled, item.stage || '']), [[base, false, ''], [first, true, '1'], [second, true, '2']]);
  assert.deepEqual(selection.normalize([first, older, base]), [base, older]);
  assert.deepEqual(selection.covering(selection.available(folder).bundles, older).map(item => item.key), [first, second]);
  f.service.sync();
  f.start();
  const off = await f.change('stages', [second], false);
  assert.equal(off.success, true, JSON.stringify(off));
  assert.deepEqual(selection.getSelection(folder), [first]);
  assert.equal(fs.existsSync(path.join(f.deployed('stages'), 'sub/a.png')), true);
  assert.equal(fs.existsSync(path.join(f.deployed('stages'), 'sub/b.png')), false);
  const taken = await f.use({ key: second, choice: { characterName: name, modName: 'stages' }, others: [] });
  assert.equal(taken.success, true, JSON.stringify(taken));
  assert.deepEqual(selection.getSelection(folder), [first, second]);
});
