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
const storyModel = import('../app/src/renderer/features/characters/model/arknightsStories.js');

test('chibis and character bundles follow the operator, including reserve and old prefab IDs, and portraits follow the scripts', async () => {
  const { extra } = require('../app/src/main/games/arknights/operators.cjs');
  const { place } = require('../app/src/main/games/arknights/placement.cjs');
  const { isOperator } = await model;
  const operators = { char_1035_wisdel: '维什戴尔', char_1013_chen2: '假日威龙陈' };
  for (const [name, ids] of extra) {
    assert.equal(isOperator({ name, searchTerms: extra.get(name) }), true);
    for (const id of ids) operators[id] = name;
  }
  const at = (key, refs = {}) => { const { category, item } = place(key, { operators, index: { refs, stories: {}, albums: {}, names: {} } }); return category + '/' + item; };
  for (const [id, name] of [['char_008_owl', '夜刀'], ['char_279_knit3', '芬'], ['char_4170_hdbell', '行铃'],
    ['char_504_rguard', '预备干员-近战'], ['char_609_acguad', 'Sharp'], ['char_614_acsupo', '电弧'], ['char_1001_amiya2', '阿米娅']])
    assert.equal(at('chararts/' + id + '.ab::battle::' + id), 'operators/' + name);
  // A portrait follows the operator it shows: by its name, and by the scripts where it is named otherwise.
  for (const file of ['avg_1035_wisdel_1', 'avgnew_1035_wisdel_2', 'char_1035_wisdel_1']) assert.equal(at('avg/characters/' + file + '.ab'), 'operators/维什戴尔');
  const named = 'avg/characters/avg_1013_spchen_1.ab';
  assert.equal(at(named, { [named]: { operatorId: 'char_1013_chen2' } }), 'operators/假日威龙陈');
  assert.equal(at(named), 'npcs/1013_spchen', 'not without the scripts');
  assert.equal(at('avg/characters/avg_npc_005_1.ab'), 'npcs/NPC 005');
  for (const resource of ['back_char_4152_morphs.atlas', 'front_char_4152_morphs.skel', 'build_char_4152_morphs.png', 'char_4152_morphs.ab']) {
    assert.equal(classifySubjects([{ resource }], true)[0].category, 'operators');
    assert.equal(classifySubjects([{ resource }], false)[0].category, 'other');
  }
});

test('shared episode logos yield to a scene', async () => {
  const { buildStoryGroups, storyIndexFor } = await storyModel;
  const logo = 'avg/imgs/avg_img_ep_0.ab', scene = 'avg/imgs/avg_img_1_0.ab';
  const make = (modName, key, enabled) => ({ characterName: '其他', modName, enabled,
    subjects: [{ key, category: 'cg', storyIds: ['main_1'] }], bundles: [{ key, enabled }] });
  const mods = [make('B', logo, true), make('A', scene, false), make('C', scene, true)];
  const [story] = buildStoryGroups(storyIndexFor(mods, { stories: { main_1: { title: '第一章', kind: 'main' } } }), []);
  assert.equal(story.cover.id, '其他/C');
  assert.equal(story.cover.key, scene);
});

test('name card helpers never become the main picture', async () => {
  const { buildTree, resolvePath } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const card = buildTree(['bg_rhodes_day_camera_03', 'name_card_long_1', 'name_card_long_0', 'sdk_2', 'bg'].map(id =>
    ({ id, bundle: 'arts/ui/namecardskin/[uc]nc_test.ab', name: 'nc__texture_' + id + '.png', kind: 'image' })));
  assert.equal(resolvePath(card, []).item.id, 'bg');
  assert.deepEqual(card.children.map(node => node.id), ['cardBackground', 'cardLong', 'cardVertical', 'cardExtras']);
  assert.equal(resolvePath(card, ['cardLong']).item.id, 'name_card_long_0');
});

test('stories combine CG and portraits by actual references with one shared Mod identity', async () => {
  const { buildStoryGroups, storyIndexFor, storyListing, storyDetail } = await storyModel;
  const { categories } = await model;
  assert.equal(categories.includes('cg'), false);
  const pic17 = 'avg/images/pic_rogue_6_17.ab', pic18 = 'avg/images/pic_rogue_6_18.ab';
  const portrait = 'avg/characters/avg_1013_spchen_1.ab', operatorId = 'char_1013_chen2';
  const characters = [{ name: '假日威龙陈', searchTerms: [operatorId] }];
  const other = 'avg/characters/avg_npc_123.ab';
  const catalogue = {
    stories: {
      rogue_6: { id: 'rogue_6', title: '沉沦者的黑流树海', kind: 'rogue' },
      event: { id: 'event', title: '多索雷斯假日', kind: 'activity' },
      record2: { id: 'record2', title: '假日威龙陈 · 道路', kind: 'record' },
      record1: { id: 'record1', title: '假日威龙陈 · 归属', kind: 'record' },
    },
    refs: {
      [pic17]: { storyIds: ['rogue_6'] }, [pic18]: { storyIds: ['rogue_6'] },
      [portrait]: { storyIds: ['event', 'record1', 'record2'], operatorId },
      [other]: { storyIds: ['event', 'rogue_6'] },
    },
  };
  const mod = {
    characterName: 'NPC', modName: '多索雷斯假日 合集', enabled: true,
    subjects: [pic17, pic18, portrait, other].map(key => ({ key, category: key.includes('images') ? 'cg' : 'story' })),
    bundles: [pic17, pic18, portrait, other].map(key => ({ key, enabled: key !== pic18 })),
  };
  const groups = buildStoryGroups(storyIndexFor([mod], catalogue), characters);
  assert.deepEqual(groups.map(g => g.id), ['event', 'rogue_6', 'record1', 'record2']);
  assert.equal(storyListing(groups, '').modCount, 1);
  assert.equal(storyListing(groups, '多索雷斯假日').stories.length, 1, 'exact chapter takes priority over Mod names');
  for (const query of ['pic_rogue_6_17', 'pic_rogue_6_18', '沉沦者的黑流树海']) {
    assert.deepEqual(storyListing(groups, query).stories.map(g => g.id), ['rogue_6']);
  }
  assert.equal(storyListing(groups, 'avg_1013_spchen_1').stories.length, 3);
  assert.equal(storyListing(groups, '', 'record').stories.length, 2);
  const [chapter] = storyListing(groups, '', 'all', 'partial').stories;
  assert.deepEqual([chapter.id, chapter.cg, chapter.portraits, chapter.enabled], ['rogue_6', 1, 1, 1]);
  assert.deepEqual(storyDetail(chapter), { story: chapter, modCount: 1 });
});

test('one album can supply different stories per Mod, including unassigned and newly imported objects', async () => {
  const { buildStoryGroups, storyIndexFor, storyListing } = await storyModel;
  const key = 'avg/imgs/avg_img_12_0.ab';
  const mods = ['a', 'b', 'c'].map(modName => ({
    characterName: '其他', modName, enabled: false, subjects: [{ key, category: 'cg' }],
  }));
  const data = {
    stories: { one: { id: 'one', kind: 'main', title: '第一章' }, two: { id: 'two', kind: 'main', title: '第二章' } },
    refs: { [key]: { storyIds: ['one'] } },
    modRefs: { '其他/b': { [key]: { storyIds: ['two'] } }, '其他/c': { [key]: { storyIds: [] } } },
  };
  const groups = () => buildStoryGroups(storyIndexFor(mods, data), []);
  assert.deepEqual(groups().map(g => [g.id, g.mods.map(m => m.modName)]), [['one', ['a']], ['two', ['b']], ['unassigned', ['c']]]);
  assert.equal(storyListing(groups(), 'avg_img_12_0', 'other').modCount, 1);
  mods[1].subjects[0].storyIds = ['one'];
  assert.deepEqual(groups().map(g => [g.id, g.mods.length]), [['one', 2], ['unassigned', 1]]);
  assert.equal(buildStoryGroups(storyIndexFor([mods[0]], {}), [])[0].id, 'unassigned');
});

test('only operators appear as characters', async () => {
  const { isOperator } = await model;
  for (const name of ['NPC', '其他', '剧情图集', '名片', 'char_504_rguard']) assert.equal(isOperator({ name, searchTerms: [name] }), false);
  assert.equal(isOperator({ name: '澄闪', searchTerms: ['澄闪', 'char_377_gdglow'] }), true);
});

test('selection keys stay precise across a whole pack and separate outfit and role groups', async () => {
  const { describeBundles } = require('../app/src/main/games/arknights/bundle-selection.cjs');
  const { resourceParts } = await import('../app/src/renderer/features/arknights/modLibrary.js');
  const outfit = 'char_377_gdglow_summer#12', bundle = 'skinpack/char_377_gdglow.ab';
  const resources = ['illust_', 'front_', 'back_', 'build_'].map(prefix => ({ bundle, ext: '.png', resource: prefix + outfit + '.png' }));
  resources.push({ bundle: 'arts/dynchars/' + outfit + '.ab', ext: '.skel', resource: 'dyn_illust_' + outfit + '.skel' });
  const groups = describeBundles('DISABLED_fixture', resources, false).map(group => ({ ...group, enabled: true }));
  const sections = [{ nameZh: '夏卉 FA394', aliases: ['char_377_gdglow@summer#12'] }];
  const parts = resourceParts(groups, sections);
  assert.deepEqual(parts.map(p => p.name), ['立绘', '动态立绘', '战斗小人', '基建小人']);
  assert.ok(parts.every(p => p.group === '夏卉 FA394'));
});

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
  const [mixed, own, upper] = mods;
  assert.deepEqual(mixed.subjects.map(subject => [subject.key, subject.category]).sort(), [[cg, 'cg'], ['avg/bg/scene.ab', 'cg'], [npc, 'story'], [portrait, 'story']].sort());
  assert.deepEqual(own.subjects.filter(subject => subject.category === 'story').map(subject => subject.key), [npc]);
  assert.equal(own.bundles.find(group => group.bundle === npc).enabled, true);
  assert.deepEqual(upper.subjects.map(subject => subject.key), [npc]);
});

test('the story list can include the stories no Mod touches, with what the game shows in each', async () => {
  const { buildStoryGroups, storyIndexFor, storyListing, bareStory, storyDetail } = await storyModel;
  const scene = 'avg/imgs/avg_img_2_0.ab', titles = 'avg/imgs/avg_img_ep_0.ab', back = 'avg/bg/avg_bkg_h1_2_0.ab';
  const mod = { characterName: '其他', modName: 'A', enabled: true, subjects: [{ key: 'avg/imgs/avg_img_1_0.ab', category: 'cg', storyIds: ['main_1'] }],
    bundles: [{ key: 'avg/imgs/avg_img_1_0.ab', enabled: true }] };
  const catalogue = {
    stories: { main_1: { title: '第一章', kind: 'main', order: 1 }, main_2: { title: '第二章', kind: 'main', order: 2 }, act1: { title: '活动', kind: 'activity', order: 0 } },
    albums: { [scene]: { avg_2_1: ['main_2'], bg_2: ['main_2', 'act1'] }, [titles]: { avg_ep02: ['main_2'] }, [back]: { street: ['act1'] } },
    refs: { [scene]: { storyIds: [] }, 'avg/characters/avg_npc_001.ab': { storyIds: ['main_2', 'act1'] }, 'avg/characters/avg_npc_002.ab': { storyIds: ['main_2'] } },
  };
  const index = storyIndexFor([mod], catalogue);
  assert.deepEqual(buildStoryGroups(index, []).map(group => group.id), ['main_1']);
  const all = buildStoryGroups(index, [], true);
  assert.deepEqual(all.map(group => [group.id, !!group.bare, group.cg, group.portraits]), [['main_1', false, 1, 0], ['main_2', true, 3, 2], ['act1', true, 2, 1]]);
  assert.equal(all[1].coverKey, scene + '::picture::avg_2_1', 'a scene of the story stands for it before its title picture or a portrait');
  assert.equal(all[2].coverKey, 'avg/characters/avg_npc_001.ab'.replace('avg/characters/avg_npc_001.ab', scene + '::picture::bg_2'));
  assert.equal(bareStory(index, 'missing'), null);
  assert.deepEqual(storyListing(all, '', 'all', 'game').stories.map(group => group.id), ['main_1', 'main_2', 'act1']);
  assert.deepEqual(storyListing(all, '', 'all', 'enabled').stories.map(group => group.id), ['main_1']);
  assert.deepEqual(storyListing(all, '第二', 'all', 'game').stories.map(group => group.id), ['main_2']);
  assert.deepEqual(storyListing(all, '', 'all', 'game').sections, [['main', 2], ['activity', 1]]);
  assert.equal(storyDetail(all[1]).modCount, 0);
});

test('name cards, the interface and sounds are listed one by one, by kind, with the game\'s names, whether or not a Mod holds them', async () => {
  const { categoryItems, itemListing, itemGroup, itemKey, listedKinds } = await import('../app/src/renderer/features/characters/model/arknightsItems.js');
  const card = 'arts/ui/namecardskin/[uc]nc_rhodes_light.ab', other = 'arts/ui/namecardskin/[uc]nc_sports_1.ab';
  const theme = 'arts/ui/hometheme/[uc]tm_rhodes_day.ab', ui = 'ui/[uc]shop.ab', music = 'audio/sound_beta_2/music/beta1/m_sys_void.ab', sound = 'audio/sound_beta_2/avg_se_door.ab';
  const names = { namecards: { nc_rhodes_light: '决意' }, themes: { tm_rhodes_day: '日间' }, music: { 'audio/sound_beta_2/music/beta1/m_sys_void': '生命流' } };
  const mod = (modName, key, category, enabled = true) => ({ characterName: '其他', modName, enabled, subjects: [{ key, category }], bundles: [{ key, bundle: key, enabled }] });
  const mods = [mod('Card A', card, 'namecards'), mod('Card B', card, 'namecards', false), mod('Shop', ui, 'interface'), mod('Door', sound, 'audio')];
  const listings = { namecards: [card, other], themes: [theme], music: [music], sounds: [sound] };
  assert.deepEqual(listedKinds('interface'), ['themes', 'homeBackgrounds']);
  const cards = categoryItems({ category: 'namecards', listings, mods, names });
  assert.deepEqual(cards.map(item => [item.title, item.mods.length, item.enabled, item.state]), [['决意', 2, 1, 'enabled'], ['nc_sports_1', 0, 0, 'none']]);
  assert.deepEqual(itemListing(cards, '', 'all', 'all').items.map(item => item.title), ['决意'], 'by default what a Mod holds');
  assert.equal(itemListing(cards, '', 'all', 'game').items.length, 2, 'and everything the game has when asked');
  assert.equal(itemListing(cards, 'card b', 'all', 'game').items[0].title, '决意', 'found by its Mods too');
  const face = categoryItems({ category: 'interface', listings, mods, names });
  assert.deepEqual(face.map(item => [item.section, item.title]), [['themes', '日间'], ['ui', 'shop']]);
  const audio = itemListing(categoryItems({ category: 'audio', listings, mods, names }), '', 'all', 'game');
  assert.deepEqual(audio.items.map(item => [item.section, item.title]), [['music', '生命流'], ['storySounds', 'avg_se_door']]);
  assert.deepEqual(audio.itemSections, [['music', 1], ['storySounds', 1]]);
  const page = itemGroup(cards[0]);
  assert.equal(itemKey(page.id), card);
  assert.deepEqual(page.mods.map(item => item.subjects.map(subject => subject.key)), [[card], [card]]);
});

test('the complete inventory groups summons by resource even under operators, retains other bindings and finds pack members', async () => {
  const { categoryItems, itemListing, itemGroup, orderSubjects } = await import('../app/src/renderer/features/characters/model/arknightsItems.js');
  const { withResourceNames, listedName } = await import('../app/src/renderer/features/arknights/listed.js');
  const { createCategorySelection } = await model;
  const id = 'token_10030_mlyss_wtrman', key = 'skinpack/' + id + '.ab';
  const beast = 'skinpack/token_10034_ray_sndbst.ab', enemy = 'battle/enm_pfb_0.ab';
  const device = 'chararts/trap_024_npcsld.ab', extra = 'future/another-kind.ab';
  const names = { tokens: { [id]: '流形', token_10034_ray_sndbst: '沙地兽', trap_024_npcsld: '装置' },
    bundles: { [enemy]: '敌人合包' }, members: { [enemy]: ['源石虫', '士兵'] } };
  const files = [key, beast, enemy, device, extra, 'scenes/obt/main/level_1/level_1.ab', 'building/diy/materials/chair.ab',
    'arts/maps/common/trap/token_10061_nasti_nstbld/mt_token_10061_nasti_nstbld_1_01.ab', 'spritepack/skill.ab'];
  const prepared = categoryItems({ category: 'all', names, listings: { files } });
  const mod = { characterName: '其他', modName: '召唤物 · ' + id, enabled: true,
    subjects: [{ category: 'other', key }, { category: 'other', key: device }],
    bundles: [{ key, enabled: true }, { key: device, enabled: false }] };
  const named = withResourceNames(mod, names);
  assert.equal(named.displayName, '召唤物 · 流形');
  assert.equal(named.modName, mod.modName);
  assert.equal(named.bundles[1].resourceName, '装置');
  assert.equal(withResourceNames({ ...mod, displayName: '自定名称' }, names).displayName, '自定名称');
  const mods = [named, { ...mod, characterName: '缪尔赛思', modName: '另一版', enabled: false, subjects: [{ category: 'operators', key }] }];
  const items = categoryItems({ category: 'other', listings: { prepared }, names, mods });
  assert.deepEqual(new Set(items.map(item => item.key)), new Set(files));
  const status = createCategorySelection('other').status;
  assert.equal(itemListing(items, '', 'all', status).items.length, files.length);
  const summons = itemListing(items, '', 'summons', status).items;
  assert.deepEqual(summons.map(item => [item.title, item.mods.length, item.enabled]), [['流形', 2, 1], ['沙地兽', 0, 0]]);
  assert.equal(itemListing(items, '士兵', 'all', status).items[0].key, enemy);
  assert.equal(itemListing(items, 'another-kind', 'all', status).items[0].section, 'misc');
  assert.equal(itemListing(items, '沙地兽', 'all', 'all').items.length, 0);
  const detail = itemGroup(summons[0]);
  assert.deepEqual(detail.mods.map(mod => mod.subjects.map(s => s.key)), [[key], [key]]);
  assert.equal(detail.mods[0].bundles.length, 2);
  assert.equal(listedName(names, key), '流形');
  const recent = orderSubjects(items, 'common', ['item:' + extra, 'item:' + device]);
  assert.deepEqual(recent.slice(0, 3).map(item => item.key), [device, key, extra]);
  assert.equal(orderSubjects(items, 'modCount')[0].key, key);
});
