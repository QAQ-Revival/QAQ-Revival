const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');
const { createStoryIndex, storyRef, subjectRefs } = require('../app/src/main/games/arknights/story-index.cjs');

const album = 'avg/imgs/avg_img_20_0.ab', portrait = 'avg/characters/avg_1013_spchen_1.ab';
const metadata = {
  stories: {
    act12side: { id: 'act12side', kind: 'activity', order: 12, title: '多索雷斯假日' },
    act32side: { id: 'act32side', kind: 'activity', order: 32, title: '水晶箭行动' },
    story_chen2_set_1: { id: 'story_chen2_set_1', kind: 'record', title: '假日威龙陈 · 归属' }
  },
  refs: {
    [album]: { storyIds: [] },
    [portrait]: { storyIds: ['act12side', 'story_chen2_set_1'], portraitId: 'avg_1013_spchen_1', operatorId: 'char_1013_chen2' }
  },
  albums: { [album]: { '20_i00': ['act12side'], '20_i01': ['act12side', 'act32side'], '20_i03': ['act12side', 'story_chen2_set_1'] } },
  titles: { [album]: { '多索雷斯假日': 23, '水晶箭行动': 1 } },
  names: { namecards: { nc_rhodes_light: '决意' } }
};
const target = name => 'avg_img_20_0__texture_' + name + '.png';
function fixture(t) {
  const base = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(base, { recursive: true });
  const temp = fs.mkdtempSync(path.join(base, 'ark-story-index-'));
  const old = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = path.join(temp, 'profile');
  process.env.QAQR_DATA_DIR = path.join(temp, 'data');
  t.after(() => {
    require('../app/src/main/mods/store.cjs').close();
    for (const [key, value] of Object.entries(old)) {
      if (value === undefined) delete process.env[key]; else process.env[key] = value;
    }
    assert.equal(path.dirname(fs.realpathSync(temp)), base);
    fs.rmSync(temp, { recursive: true, force: true });
  });
  const gamePath = path.join(temp, 'Arknights.exe');
  const list = path.join(temp, 'Arknights_Data/PersistentData/Bundles/hot_update_list.json');
  fs.mkdirSync(path.dirname(list), { recursive: true });
  fs.writeFileSync(gamePath, 'never executed');
  fs.writeFileSync(list, 'first');
  return { temp, gamePath, list };
}

test('shared PC atlas targets select exactly the referenced stories and preserve a portrait variant', () => {
  assert.deepEqual(storyRef(metadata, album, [target('20_i00')]).storyIds, ['act12side']);
  assert.deepEqual(storyRef(metadata, album, [target('20_i03'), target('20_i01__binding_1a2b3c4d5e6f'), target('20_i00')]).storyIds,
    ['act12side', 'act32side', 'story_chen2_set_1']);
  assert.deepEqual(storyRef(metadata, album, [target('unknown')]).storyIds, []);
  assert.deepEqual(storyRef(metadata, album, []).storyIds, []);
  const tagged = 'AVG/IMGS/AVG_IMG_20_0.ABC123.AB';
  const refs = subjectRefs(metadata, { subjects: [{ key: tagged, category: 'cg' }, { key: portrait, category: 'story' }, { key: 'ui', category: 'interface' }],
    bundles: [{ key: tagged, targets: [target('20_i03[alpha]')] }] });
  assert.deepEqual(refs[tagged].storyIds, ['act12side', 'story_chen2_set_1']);
  assert.equal(refs[portrait].operatorId, 'char_1013_chen2');
  assert.equal(refs.ui, undefined);
});

test('the story worker is shared across page visits and refreshed by a hot update; legacy and missing workers stay usable', async t => {
  const f = fixture(t);
  let reads = 0;
  const source = createStoryIndex({ paths: () => f,
    runWorker({ action }) {
      assert.equal(action, 'story-image-titles');
      reads++;
      if (reads === 1) return { titles: metadata.titles };
      if (reads === 2) throw Error('not installed');
      return metadata;
    } });
  const [first, second] = await Promise.all([source.read(), source.read()]);
  assert.equal(reads, 1);
  assert.equal(first, second);
  assert.deepEqual(first.titles, metadata.titles);
  assert.deepEqual(first.stories, {});
  assert.deepEqual(first.albums, {});
  assert.deepEqual(first.names, {}, 'tools that read no names leave them out');
  const old = source.snapshot();
  fs.writeFileSync(f.list, 'second release');
  assert.notEqual(source.snapshot().key, old.key);
  assert.equal(source.snapshot().index, undefined);
  assert.deepEqual((await source.read()).refs, {});
  assert.deepEqual(await source.read(), metadata);
  assert.equal(await source.read(), source.snapshot().index);
  assert.equal(reads, 3);
});

test('the game catalogue survives restarts but not a changed manifest or a broken cache', async t => {
  const f = fixture(t);
  const dir = path.join(f.temp, 'cache');
  // The game path must not encompass the cache.
  const game = path.join(f.temp, 'game');
  fs.mkdirSync(game);
  fs.renameSync(path.dirname(path.dirname(path.dirname(f.list))), path.join(game, 'Arknights_Data'));
  fs.renameSync(f.gamePath, path.join(game, 'Arknights.exe'));
  f.gamePath = path.join(game, 'Arknights.exe');
  let calls = 0, tools = 'one';
  const create = () => createStoryIndex({
    cacheDir: () => dir, paths: () => f, tools: () => tools,
    runWorker: () => { calls++; return metadata; }
  });
  assert.deepEqual(await create().read(), metadata);
  assert.deepEqual(await create().read(), metadata);
  assert.equal(calls, 1);
  fs.writeFileSync(path.join(game, 'Arknights_Data/PersistentData/Bundles/hot_update_list.json'), 'changed');
  assert.deepEqual(await create().read(), metadata);
  assert.equal(calls, 2);
  fs.writeFileSync(path.join(dir, fs.readdirSync(dir)[0]), '{');
  assert.deepEqual(await create().read(), metadata);
  assert.equal(calls, 3);
  // Newer tools read more of the game: what the older ones left is read again.
  tools = 'two';
  assert.deepEqual((await create().read()).names, metadata.names);
  assert.equal(calls, 4);
  assert.deepEqual(await create().read(), metadata);
  assert.equal(calls, 4);
  assert.deepEqual(require('../app/src/main/games/arknights/story-index.cjs').catalogue(metadata, []).names, metadata.names);
});

test('character IPC joins the existing subject scan by Mod, keeps saved keys, and refreshes only the requested character', async t => {
  const f = fixture(t), handlers = new Map();
  const character = { characterRootPath: path.join(f.temp, 'Mods', 'Demo'), displayName: 'Demo' };
  for (const mod of ['One', 'DISABLED_Two']) fs.mkdirSync(path.join(character.characterRootPath, mod), { recursive: true });
  let scans = 0, workers = 0;
  const entry = require.resolve('../app/src/main/ipc/characters.cjs');
  const mocks = {
    electron: { ipcMain: { handle: (name, fn) => handlers.set(name, fn) } },
    '../games/settings.cjs': { getActiveGameScopeId: () => 'arknights', getModsPathStatus: () => ({ ok: true, modsPath: path.join(f.temp, 'Mods') }) },
    '../games/neverness/loader.cjs': { isNevernessDx12Mode: () => false },
    '../characters/catalog.cjs': { getCharacterAliasCandidates: () => [] },
    '../characters/directories.cjs': { readCharacterInventory: async () => { scans++; return { entries: [character], listings: new Map() }; }, resolveCharacterEntry: () => character },
    '../characters/hidden.cjs': { isCharacterHidden: () => false },
    '../games/arknights/service.cjs': { validateLibrary() {}, paths: () => f, runWorker: async () => { workers++; return metadata; } },
    '../games/arknights/appearance.cjs': {
      inspectLibrarySubjects: async entries => entries.map(({ characterName, modName, enabled }) => ({
        characterName, modName, enabled, subjects: [{ category: 'cg', key: album }, { category: 'story', key: portrait }],
        bundles: [{ key: album, enabled, targets: [target(modName === 'One' ? '20_i00' : '20_i03')] }]
      })),
      subjectConflicts: async () => ({}),
      inspectResourceConflicts: async entries => require('../app/src/main/games/arknights/deployment.cjs').findConflicts(entries)
    },
    '../games/arknights/bundle-selection.cjs': { getSelection: dir => dir.endsWith('Two') ? [album] : null },
    '../mods/metadata.cjs': { readModMetadataFromDir: () => ({}) }
  };
  const load = Module._load;
  t.mock.method(Module, '_load', function (name, parent, ...rest) {
    if (parent?.filename === entry && mocks[name]) return mocks[name];
    if (parent?.filename === entry && name.startsWith('../') && !/arknights\/(story-index|files)\.cjs$/.test(name)) return {};
    return load.call(this, name, parent, ...rest);
  });
  t.after(() => { delete require.cache[entry]; });
  require(entry).registerIpc();
  const invoke = options => handlers.get('character:refresh')({}, { arknightsSubjects: true, ...options });
  const quick = await invoke({});
  assert.equal(quick.success, true, quick.error);
  assert.equal(workers, 0);
  assert.equal(quick.mods.length, 2);
  assert.equal(quick.mods[0].bundles[0].targets, undefined);
  const initial = await invoke({ storyTitles: true });
  assert.deepEqual(initial.albums, metadata.albums);
  assert.deepEqual(initial.modRefs['Demo/One'][album].storyIds, ['act12side']);
  assert.deepEqual(initial.modRefs['Demo/Two'][album].storyIds, ['act12side', 'story_chen2_set_1']);
  const detail = await invoke({ storyRefs: true, characterName: 'Demo' });
  assert.equal(detail.success, true, detail.error);
  const mod = detail.mods.find(item => item.modName === 'Two');
  assert.deepEqual(mod.bundleKeys, [album]);
  assert.deepEqual(mod.subjects[0].storyIds, ['act12side', 'story_chen2_set_1']);
  assert.equal(mod.subjects[1].operatorId, 'char_1013_chen2');
  assert.equal(workers, 1);
  assert.equal(scans, 1);
  const add = (dir, targetName, contents) => {
    const folder = path.join(character.characterRootPath, dir);
    fs.mkdirSync(folder, { recursive: true });
    fs.writeFileSync(path.join(folder, 'same.png'), contents);
    fs.writeFileSync(path.join(folder, '.qaqr-resources.json'), JSON.stringify({
      schemaVersion: 1, resources: [{ file: 'same.png', bundle: album, target: target(targetName) }]
    }));
  };
  add('One', '20_i00', 'different');
  add('DISABLED_Two', '20_i00', 'replacement');
  add('Disabled_other', '20_i00', 'different');
  add('Identical', '20_i00', 'replacement');
  add('SameAlbum', '20_i01', 'different');
  const preview = await invoke({ characterName: 'Demo', displaceFor: 'Two' });
  assert.deepEqual(preview, { success: true, displaced: ['One'] });
  assert.equal(fs.existsSync(path.join(character.characterRootPath, 'DISABLED_Two')), true);
  assert.equal(fs.existsSync(path.join(character.characterRootPath, 'One')), true);
  assert.equal(scans, 1);
  assert.equal(workers, 1);
  // The library overview carries the whole catalogue, the game's names included: a page that has
  // it asks for nothing more.
  const overview = await invoke({ overview: true });
  assert.deepEqual(overview.catalogue.names, metadata.names);
});
