const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const model = import('../app/src/renderer/features/arknights/parts.js');

test('comparisons always start from the effective version, including an original on either side', async () => {
  const { comparisonSides, settle } = await model;
  const first = { id: 'a', enabled: false }, second = { id: 'z', enabled: false };
  const part = { versions: [first, second] };
  settle(part);
  assert.deepEqual(comparisonSides(part, second), [2, 1]);
  second.enabled = true;
  settle(part);
  assert.deepEqual(comparisonSides(part, first), [1, 0]);
  assert.deepEqual(comparisonSides(part, null), [1, 2]);
  first.enabled = true;
  settle(part);
  assert.deepEqual(comparisonSides(part, first), [1, 0]);
});
const art = 'chararts/char_377_gdglow.ab', skins = 'skinpack/char_377_gdglow.ab', live = 'arts/dynchars/char_377_gdglow_summer#12.ab';
const key = (bundle, role, outfit) => [bundle, role, outfit].join('::');

test('an operator lists every part the game has, outfit by outfit, with the Mods that offer each one', async () => {
  const { operatorParts, partCards, partRequest, partChanges, partSummary } = await model;
  const base = key(art, 'illustration', 'char_377_gdglow'), chibi = key(art, 'battle', 'char_377_gdglow');
  const snow = key(skins, 'illustration', 'char_377_gdglow_snow#5'), moving = key(live, 'dynamic', 'char_377_gdglow_summer#12');
  const portrait = 'avg/characters/avg_377_gdglow_1.ab', voice = 'audio/sound_beta_2/voice/char_377_gdglow.ab';
  const items = [[base, 'image'], [base, 'image'], [chibi, 'spine'], [snow, 'image'], [moving, 'spine'], [portrait, 'portrait'], [voice, 'audio'], [art, 'image']]
    .map(([part, kind], i) => ({ id: 'item' + i, kind, part }));
  const index = { items, partKeys: Object.fromEntries(items.map(item => [item.id, item.part])) };
  const group = (part, enabled, extra) => ({ key: part, bundle: part.split('::')[0], kind: part.split('::')[1] || 'bundle', skin: part.split('::')[2] || '', enabled, targets: [], ...extra });
  const mods = [
    { name: 'B art', enabled: true, arknightsScope: { bundles: [group(base, true), group(chibi, false)] } },
    { name: 'A art', enabled: true, arknightsScope: { bundles: [group(base, true)] } },
    { name: 'Snow', enabled: false, arknightsScope: { bundles: [group(snow, false)] } },
    { name: 'Unsplit', enabled: true, arknightsScope: { bundles: [group(art, true)] } },
    { name: 'Raw', enabled: false, arknightsScope: { bundles: [], needsConversion: true } },
    { name: 'Portrait', enabled: false, arknightsScope: { bundles: [group(portrait, false)] } },
  ];
  const sections = [{ sectionId: 'skin:snow', nameZh: '喜夜侍者', aliases: ['char_377_gdglow_snow#5'] }, { sectionId: 'skin:summer', nameZh: '夏卉 FA394', aliases: ['char_377_gdglow_summer@12'] }];
  const result = operatorParts({ index, mods, sections, characterName: '澄闪' });
  assert.deepEqual(result.sections.map(section => [section.title, section.parts.map(part => part.kind)]),
    [['原皮', ['illustration', 'battle']], ['喜夜侍者', ['illustration']], ['夏卉 FA394', ['dynamic']], ['剧情立绘', ['story']]]);
  assert.equal(result.parts.some(part => part.bundle === voice || part.key === art), false, 'voices and the leftover whole bundle are not parts');
  assert.deepEqual(result.whole.map(mod => mod.name), ['Unsplit', 'Raw']);
  const [artwork, model2, snowArt, , story] = result.parts;
  assert.deepEqual(artwork.versions.map(version => [version.id, version.enabled]), [['澄闪/A art', true], ['澄闪/B art', true]]);
  assert.equal(artwork.conflict, true);
  assert.equal(artwork.effective.id, '澄闪/B art', 'the Mod laid on last is the one the game shows');
  assert.equal(partSummary(artwork), 'B art');
  assert.equal(result.conflicts, 1);
  assert.equal(artwork.items.length, 2);
  assert.equal(partSummary(model2), '游戏原版');
  assert.equal(partSummary(snowArt), '游戏原版');
  assert.equal(story.title, '剧情立绘 1');
  assert.deepEqual(partCards(artwork), ['澄闪/A art', '澄闪/B art', null]);
  assert.deepEqual(partCards(snowArt), [null, '澄闪/Snow']);
  assert.deepEqual(partRequest(artwork, '澄闪/B art'), { key: base, choice: { characterName: '澄闪', modName: 'B art' },
    others: [{ characterName: '澄闪', modName: 'A art' }, { characterName: '澄闪', modName: 'B art' }], expected: { '澄闪/A art': true, '澄闪/B art': true } });
  assert.deepEqual(partChanges(artwork, '澄闪/B art').map(change => [change.modName, change.enable]), [['A art', false]]);
  assert.deepEqual(partChanges(artwork, null).map(change => [change.modName, change.enable]), [['A art', false], ['B art', false]]);
  // Without the game's listing the Mods' own parts are still there, and nothing is called "no Mods".
  const offline = operatorParts({ index: null, mods, sections, characterName: '澄闪' });
  assert.deepEqual(offline.parts.map(part => part.key).sort(), [base, chibi, portrait, snow].sort());
});

test('a story lists its albums, backgrounds and portraits from the catalogue, with or without a Mod', async () => {
  const { storyParts, storyPicture, partSummary } = await model;
  const album = 'avg/imgs/avg_img_1_0.ab', titles = 'avg/imgs/avg_img_ep_0.ab', back = 'avg/bg/avg_bkg_h1_bg_ch_0.ab';
  const amiya = 'avg/characters/char_002_amiya_1.ab', npc = 'avg/characters/avg_npc_012.ab';
  const index = {
    albums: { [album]: { avg_1_1: ['main_1'], bg_1_reflect: ['main_1', 'main_3'], avg_1_3: ['main_3'] }, [titles]: { avg_ep01: ['main_1'] }, [back]: { street: ['main_1'] }, 'avg/imgs/avg_img_9_0.ab': { other: ['main_9'] } },
    refs: { [amiya]: { storyIds: ['main_1'], operatorId: 'char_002_amiya' }, [npc]: { storyIds: ['main_1'] }, 'avg/characters/avg_npc_099.ab': { storyIds: ['main_2'] } },
  };
  const mod = (modName, bundle, enabled) => ({ characterName: '其他', modName, enabled, subjects: [{ key: bundle, category: 'cg' }], bundles: [{ key: bundle, enabled, targets: [] }] });
  const story = { id: 'main_1', mods: [mod('Red', album, true), mod('Blue', album, true), { ...mod('Whole', amiya, false), bundles: [] }] };
  const result = storyParts({ story, index, conflicts: { [album]: ['其他/Red', '其他/Blue'] }, operators: new Map([['char_002_amiya', '阿米娅']]) });
  assert.deepEqual(result.sections.map(section => [section.title, section.parts.map(part => part.title)]), [
    ['剧情 CG', ['图集 1 · 1', '章节标题图 · 1']], ['剧情背景', ['背景图集 ch · 1']], ['剧情立绘', ['NPC 012', '阿米娅 1']]]);
  const [pictures] = result.parts;
  assert.equal(pictures.pictures, 2);
  assert.equal(pictures.conflict, true);
  assert.equal(partSummary(pictures), 'Red · 本章 2 张');
  assert.deepEqual(result.whole.map(item => item.modName), ['Whole']);
  assert.equal(result.parts.at(-1).versions.length, 0);
  const prefer = storyPicture(index, story, pictures);
  assert.deepEqual(['avg_1_1.png', 'avg_1_3.png'].map(name => prefer.test({ name })), [true, false]);
  assert.equal(storyPicture(index, story, result.parts.at(-1)), undefined);
  // Resources of no story are listed from their Mods alone.
  const loose = storyParts({ story: { id: 'unassigned', mods: [mod('Red', album, true)] }, index });
  assert.deepEqual(loose.parts.map(part => [part.key, part.pictures]), [[album, 0]]);
});

test('the game\'s own bundle is the one its current list names, downloads before the installed files', t => {
  const { gameBundle, gameBundles } = require('../app/src/main/games/arknights/game-bundles.cjs');
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-game-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const game = path.join(root, 'Arknights.exe');
  const downloaded = path.join(root, 'Arknights_Data/PersistentData/Bundles'), installed = path.join(root, 'Arknights_Data/StreamingAssets/AB/Windows');
  function write(folder, versionId, names) {
    for (const name of names) {
      fs.mkdirSync(path.dirname(path.join(folder, name)), { recursive: true });
      fs.writeFileSync(path.join(folder, name), versionId);
    }
    fs.writeFileSync(path.join(folder, 'hot_update_list.json'), JSON.stringify({ versionId, abInfos: [{ name: 'x.idx' }, ...names.map(name => ({ name }))] }));
  }
  write(installed, '26-11-22', ['avg/imgs/avg_img_1_0.aaaaaa.ab', 'arts/ui/namecardskin/[uc]nc_a.ab']);
  write(downloaded, '26-12-16', ['avg/imgs/avg_img_1_0.bbbbbb.ab', 'arts/ui/namecardskin/[uc]nc_b.cccccc.ab']);
  fs.writeFileSync(path.join(downloaded, 'avg/imgs/stale.ab'), 'unlisted');
  assert.equal(gameBundle(game, 'AVG/Imgs/avg_img_1_0.ab'), path.join(downloaded, 'avg/imgs/avg_img_1_0.bbbbbb.ab'));
  assert.equal(gameBundle(game, 'arts/ui/namecardskin/[uc]nc_a.ab'), path.join(installed, 'arts/ui/namecardskin/[uc]nc_a.ab'));
  assert.equal(gameBundle(game, 'avg/imgs/stale.ab'), null);
  assert.equal(gameBundle(game, '../avg/imgs/avg_img_1_0.ab'), null);
  assert.deepEqual(gameBundles(game, 'arts/ui/namecardskin/'), ['arts/ui/namecardskin/[uc]nc_a.ab', 'arts/ui/namecardskin/[uc]nc_b.ab']);
  assert.deepEqual(gameBundles(game, '../'), []);
  // Downloads from before the installed version are what the game replaces, not what it loads.
  write(installed, '27-01-01', ['avg/imgs/avg_img_1_0.dddddd.ab']);
  assert.equal(gameBundle(game, 'avg/imgs/avg_img_1_0.ab'), path.join(installed, 'avg/imgs/avg_img_1_0.dddddd.ab'));
  assert.equal(gameBundle(game, 'arts/ui/namecardskin/[uc]nc_b.ab'), null);
});

test('a category of single bundles lists every one the game has, the ones with a Mod first', async () => {
  const { bundleParts, partSummary } = await model;
  const card = name => 'arts/ui/namecardskin/[uc]nc_' + name + '.ab';
  const mod = (modName, bundle, enabled) => ({ characterName: '名片', modName, enabled, subjects: [{ key: bundle, category: 'namecards' }], bundles: [{ key: bundle, enabled, targets: [] }] });
  const result = bundleParts({ bundles: [card('a'), card('b'), card('c')], kind: 'namecards', title: '名片',
    mods: [mod('B one', card('b'), true), mod('B two', card('b'), false), mod('Gone', card('z'), false), { ...mod('Raw', card('a'), false), bundles: [] }] });
  assert.deepEqual(result.parts.map(part => [part.title, part.versions.length, partSummary(part)]),
    [['nc_b', 2, 'B one'], ['nc_z', 1, '游戏原版'], ['nc_a', 0, '暂无 Mod'], ['nc_c', 0, '暂无 Mod']]);
  assert.deepEqual(result.sections.map(section => [section.title, section.modded, section.parts.length]), [['名片', 1, 4]]);
  assert.deepEqual(result.whole.map(item => item.modName), ['Raw']);
  assert.deepEqual(bundleParts({ kind: 'namecards', title: '名片' }), { sections: [], parts: [], whole: [], conflicts: 0 });
  assert.deepEqual(bundleParts({ bundles: [card('a'), card('b')], kind: 'namecards', title: '名片', names: { namecards: { nc_b: '决意' } } }).parts.map(part => part.title),
    ['nc_a', '决意'], 'the game\'s own name where it has one');
});
