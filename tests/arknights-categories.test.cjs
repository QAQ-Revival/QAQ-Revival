const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { once } = require('node:events');
const { Worker } = require('node:worker_threads');
const files = require('../app/src/main/games/arknights/files.cjs');
const { classifyContentTypes, classifySubjects } = require('../app/src/main/games/arknights/content-types.cjs');
const store = require('../app/src/main/mods/store.cjs');
const model = import('../app/src/renderer/features/characters/model/arknightsCategories.js');

test('returning from Mod details restores the grid until a filter or category is selected', async () => {
  const { createCategorySelection } = await model;
  const grid = new EventTarget();
  const story = createCategorySelection('story');
  let showTop;
  const show = value => { showTop = value; };
  const leave = story.trackGridScroll(grid, true, false, show);
  grid.scrollTop = 1100;
  grid.dispatchEvent(new Event('scroll'));
  assert.equal(showTop, true);
  leave();
  grid.scrollTop = 0;
  grid.dispatchEvent(new Event('scroll'));
  const back = story.trackGridScroll(grid, true, false, show);
  assert.equal(grid.scrollTop, 1100);
  back();
  const filtered = story.trackGridScroll(grid, true, true, show);
  assert.equal(grid.scrollTop, 0);
  assert.equal(showTop, false);
  grid.scrollTop = 750;
  grid.dispatchEvent(new Event('scroll'));
  filtered();
  const reselected = createCategorySelection('story');
  reselected.trackGridScroll(grid, true, false, show)();
  assert.equal(grid.scrollTop, 0);
});

test('a filter change during loading discards the saved position before results arrive', async () => {
  const { createCategorySelection } = await model;
  const grid = new EventTarget();
  const { trackGridScroll } = createCategorySelection('cg');
  const show = () => {};
  const leave = trackGridScroll(grid, true, false, show);
  grid.scrollTop = 800;
  grid.dispatchEvent(new Event('scroll'));
  leave();
  trackGridScroll(grid, false, true, show);
  assert.equal(grid.scrollTop, 0);
  trackGridScroll(grid, true, false, show)();
  assert.equal(grid.scrollTop, 0);
});

test('story portraits and CG use game paths before texture names, including NPCs and legacy bundles', () => {
  for (const [bundle, resource, type, category] of [
    ['avg/characters/avg_npc_083_1.ab', 'bg_cloud.png', 'storyPortrait', 'story'],
    ['', 'avg_npc_083.png', 'storyPortrait', 'story'],
    ['avg/imgs/event.ab', 'avg_npc_083.png', 'cg', 'cg'],
    ['avg/images/event.ab', 'event__texture_bg_sky.png', 'background', 'cg'],
    ['avg/bg/scene.ab', 'texture.png', 'background', 'cg'],
    ['avg/backgrounds/scene.ab', 'texture.png', 'background', 'cg'],
    ['audio/sound_beta_2/bgm/scene.ab', 'track.wav', 'music', 'audio'],
    ['audio/sound_beta_2/player/scene.ab', 'effect.wav', 'sound', 'audio'],
    ['arts/ui/homebackground/home.ab', 'bg_sky.png', 'ui', 'interface'],
    ['spritepack/portraits.ab', 'icon.png', 'ui', 'interface'],
    ['arts/charavatars/avatar.ab', 'avatar.png', 'avatar', 'interface'],
    ['arts/dynchars/effect_1.ab', 'fx.png', 'effect', 'other'],
    ['battle/prefabs/enemies/boss.ab', 'enemy_boss.png', 'enemy', 'other'],
  ]) {
    const records = [{ bundle, resource }];
    assert.deepEqual(classifyContentTypes(records, () => ''), [type], bundle);
    assert.equal(classifySubjects(records, true)[0].category, category, bundle);
  }
  const raw = [
    { relative: 'copy\\AVG\\Characters\\avg_npc_083_1.FB6D92.ab', resource: 'avg_npc_083_1.FB6D92.ab' },
    { relative: 'arts/ui/home.ab', resource: 'home.ab' },
    { resource: 'mod.ini' },
  ];
  assert.deepEqual(classifySubjects(raw, false), [
    { key: 'avg/characters/avg_npc_083_1.ab', category: 'story' },
    { key: 'arts/ui/home.ab', category: 'interface' },
  ]);
});

test('operator art and voice keep the character page and remain reachable without a known operator', () => {
  for (const bundle of ['chararts/char_002_amiya.ab', 'skinpack/char_002_amiya.ab',
    'arts/dynchars/char_002_amiya_2.ab', 'audio/sound_beta_2/voice_cn/char_002_amiya.ab']) {
    const resources = [{ bundle, resource: 'image.png' }];
    assert.equal(classifySubjects(resources, true)[0].category, 'operators');
    assert.equal(classifySubjects(resources, false)[0].category, 'other');
  }
});

test('SQLite and local bindings group by logical bundle, keeping real Mod targets across categories', async t => {
  const { groupSubjects, subjectTarget } = await model;
  const base = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(base, { recursive: true });
  const root = fs.mkdtempSync(path.join(base, 'qaqr-categories-'));
  const previous = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = root;
  t.after(() => {
    store.close();
    if (previous == null) delete process.env.QAQR_DATA_DIR;
    else process.env.QAQR_DATA_DIR = previous;
    fs.rmSync(root, { recursive: true, force: true });
  });
  const npc = 'avg/characters/avg_npc_083_2.ab';
  const portrait = 'avg/characters/avg_002_amiya_1.ab';
  const cg = 'avg/imgs/avg_img_0_0.ab';
  function entry(characterName, enabled, bundles) {
    const directory = path.join(root, 'Mods', characterName, enabled ? 'sample' : 'DISABLED_sample');
    const source = enabled ? directory : path.join(directory, 'part');
    fs.mkdirSync(source, { recursive: true });
    const resources = bundles.map((bundle, index) => {
      const file = index + '.png';
      fs.writeFileSync(path.join(source, file), '');
      return { bundle, file, target: file };
    });
    const document = JSON.stringify({ schemaVersion: 1, resources });
    const file = path.join(source, files.RESOURCE_MANIFEST);
    fs.writeFileSync(file, document);
    if (!enabled) {
      const { value } = files.planBindings(directory);
      store.set(store.owner(directory), files.BINDING_FIELD, value);
      fs.unlinkSync(file);
    }
    return { characterName, directory, modName: 'sample', enabled, hasOperator: characterName === '阿米娅' };
  }
  const entries = [
    entry('其他', false, [npc, npc, portrait, cg, 'avg/bg/scene.ab']),
    entry('阿米娅', true, [npc.replace('.ab', '.abcdef.ab'), 'skinpack/char_002_amiya.ab']),
    entry('UI', true, [npc.toUpperCase()]),
  ];
  const worker = new Worker(require.resolve('../app/src/main/games/arknights/appearance-worker.cjs'), {
    workerData: { dataRoot: root },
  });
  worker.postMessage({ id: 1, action: 'subjects', entries });
  const [{ result: mods, error }] = await once(worker, 'message').finally(() => worker.terminate());
  assert.equal(error, undefined);
  const characters = [{ name: '阿米娅', searchTerms: ['char_002_amiya'] }];
  const story = groupSubjects(mods, 'story', characters);
  assert.equal(story.modCount, 3);
  assert.deepEqual(story.subjects.map(s => [s.name, s.enabled, s.mods.length]), [['NPC 083 · 2', 2, 3], ['阿米娅 1', 0, 1]]);
  assert.deepEqual(subjectTarget(story.subjects[0].mods[0]), { gameId: 'arknights', characterName: '其他', modName: 'sample' });
  const images = groupSubjects(mods, 'cg', characters);
  assert.equal(images.subjects.length, 2);
  assert.equal(images.modCount, 1);
  assert.equal(groupSubjects(mods, 'other', characters).modCount, 0);
  assert.equal(groupSubjects(mods, 'story', characters, 'NPC 083').modCount, 3);
  assert.equal(groupSubjects(mods, 'story', characters, '其他').modCount, 1);
  assert.equal(groupSubjects(mods, 'cg', characters, 'avg/imgs').subjects.length, 1);
});
