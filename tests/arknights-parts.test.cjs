const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const model = import('../app/src/renderer/features/arknights/parts.js');

test('the game browser promotes only the changed summon and maps its merged name, not the entire bundle', async () => {
  await model;
  const { replacements } = require('../app/src/main/games/arknights/bundle-selection.cjs');
  const { mapItems, memberLabels } = require('../app/src/main/games/arknights/effective-preview.cjs');
  const { buildTree, effectiveTree, resolvePath } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const bundle = 'skinpack/token_10014_bstalk_crab.ab';
  const items = ['unveiling', 'snow'].map(id => ({ id, source: bundle, name: 'token_10014_bstalk_crab_' + id + '#4', kind: 'spine', role: 'other' }));
  const changes = replacements({ items, bundles: [bundle] }, () => [{
    characterName: 'other', modName: 'Snow', bundles: [bundle],
    groups: [{ bundle, key: bundle, targets: ['token_10014_bstalk_crab_snow_4.skel'] }]
  }]);
  assert.equal(changes.snow.length, 1);
  assert.deepEqual(changes.unveiling, []);
  const tree = effectiveTree(buildTree(items), changes);
  assert.equal(resolvePath(tree, []).item.id, 'snow');
  const ids = mapItems(items, items.toReversed().map(item => ({ ...item, id: 'merged-' + item.id })));
  assert.equal(ids.get('snow'), 'merged-snow');
  assert.equal(ids.get('unveiling'), 'merged-unveiling');
  const labelled = memberLabels(items, {
    operators: { char_452_bstalk: '豆苗' },
    sections: { 豆苗: [{ nameZh: '未完成的礼物', aliases: ['char_452_bstalk_snow#4'] }] }
  });
  assert.equal(labelled[1].title, '未完成的礼物');
  assert.equal(labelled[0].title, undefined);
});

test('oversized comparison textures use a bounded preview and preserve the source aspect ratio', async t => {
  const { decode } = await import('../app/src/renderer/features/arknights/compare/stage.js');
  const old = globalThis.createImageBitmap;
  t.after(() => { if (old) globalThis.createImageBitmap = old; else delete globalThis.createImageBitmap; });
  let closed = 0;
  globalThis.createImageBitmap = async (_, options) => ({ ...options, close: () => closed++ });
  const image = Buffer.alloc(24);
  image.writeUInt32BE(8192, 16);
  image.writeUInt32BE(4096, 20);
  const full = await decode({ image }, 8192);
  assert.equal(full.sampled, false);
  assert.equal(full.pages[0].resizeWidth, undefined);
  full.close();
  const preview = await decode({ image }, 2048);
  assert.equal(preview.sampled, true);
  assert.equal(preview.pages[0].resizeWidth, 2048);
  assert.equal(preview.pages[0].resizeHeight, 1024);
  preview.close();
  assert.equal(closed, 2);
});

test('comparisons always start from the effective version, including an original on either side', async () => {
  const { comparisonSides, settle } = await model;
  const first = { id: 'a', enabled: false, mod: { name: 'a' } }, second = { id: 'z', enabled: false, mod: { name: 'z' } };
  const part = { versions: [first, second] };
  settle(part);
  assert.deepEqual(comparisonSides(part, second), [2, 1]);
  second.enabled = true;
  settle(part);
  // The version in use comes first in the list, so its side is found wherever it stands.
  assert.deepEqual(part.versions.map(version => version.id), ['z', 'a']);
  assert.deepEqual(comparisonSides(part, first), [0, 1]);
  assert.deepEqual(comparisonSides(part, null), [0, 2]);
});
const art = 'chararts/char_377_gdglow.ab', skins = 'skinpack/char_377_gdglow.ab', live = 'arts/dynchars/char_377_gdglow_summer#12.ab';
const key = (bundle, role, outfit) => [bundle, role, outfit].join('::');

test('a version card toggles one layer while original clears the entire selection', async () => {
  const { partChanges, partRequest, partSummary, settle } = await model;
  const make = (name, enabled, target) => ({ id: '其他/' + name, owner: { characterName: '其他', modName: name },
    mod: { name }, enabled, group: { key: 'skinpack/token_10003_cgbird_bird.ab', targets: [target] } });
  const a = make('挽歌', true, 'witch_1.png'), b = make('流辉', false, 'sightseer_1.png');
  const c = make('替换', false, 'witch_1[alpha].png');
  const part = { versions: [a, b, c] };
  settle(part);
  assert.deepEqual(partChanges(part, b.id).map(item => item.modName), ['流辉']);
  assert.deepEqual(partChanges(part, c.id).map(item => [item.modName, item.enable]), [['挽歌', false], ['替换', true]]);
  b.enabled = true;
  settle(part);
  assert.match(partSummary(part), /2/);
  const release = partRequest(part, b.id);
  assert.equal(release.choice, null);
  assert.deepEqual(release.others, [b.owner]);
  assert.deepEqual(partChanges(part, b.id).map(item => item.modName), ['流辉']);
  assert.equal(partChanges(part, null).length, 2);
});

test('deleting a part requires an exact, independent folder even after a manual edit', t => {
  const { available, canRemovePart } = require('../app/src/main/games/arknights/bundle-selection.cjs');
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-part-delete-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  fs.writeFileSync(path.join(dir, 'illust_char_4133_logos_ambiencesynesthesia#6.png'), '');
  const first = available(dir).bundles[0].key;
  assert.equal(canRemovePart(dir, first), true);
  assert.equal(canRemovePart(dir, first.replace('illustration', 'battle')), false);
  fs.writeFileSync(path.join(dir, 'other.png'), '');
  assert.equal(canRemovePart(dir, first), false);
  fs.unlinkSync(path.join(dir, 'other.png'));
  fs.writeFileSync(path.join(dir, 'build_char_4133_logos_ambiencesynesthesia#6.png'), '');
  assert.equal(available(dir).bundles.length, 2);
  assert.equal(canRemovePart(dir, first), false);
});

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
    { name: '原皮 · 立绘›B art', displayName: 'B art', enabled: true, arknightsScope: { bundles: [group(base, true)] } },
    { name: '原皮 · 立绘›A art', displayName: 'A art', enabled: false, arknightsScope: { bundles: [group(base, false)] } },
    { name: '喜夜侍者 · 立绘›Snow', displayName: 'Snow', enabled: false, arknightsScope: { bundles: [group(snow, false)] } },
    { name: '语音 · 中文›Raw', displayName: 'Raw', enabled: false, arknightsScope: { bundles: [], needsConversion: true, contentTypes: ['voice'] } },
    { name: '剧情立绘 1›Portrait', displayName: 'Portrait', enabled: false, arknightsScope: { bundles: [group(portrait, false)] } },
  ];
  const sections = [{ sectionId: 'skin:snow', nameZh: '喜夜侍者', aliases: ['char_377_gdglow_snow#5'] }, { sectionId: 'skin:summer', nameZh: '夏卉 FA394', aliases: ['char_377_gdglow_summer@12'] }];
  const result = operatorParts({ index, mods, sections, characterName: '澄闪' });
  const initial = operatorParts({ originalParts: [base, chibi, snow, moving, portrait], mods, sections, characterName: '澄闪' });
  assert.deepEqual(initial.parts.map(p => p.key), result.parts.map(p => p.key));
  assert.deepEqual(result.sections.map(section => [section.title, section.parts.map(part => part.kind)]),
    [['原皮', ['illustration', 'battle']], ['喜夜侍者', ['illustration']], ['夏卉 FA394', ['dynamic']], ['剧情立绘', ['story']], ['语音', ['voice']]]);
  assert.equal(result.parts.some(part => part.bundle === voice || part.key === art), false, 'voices and the leftover whole bundle are not parts');
  const [artwork, model2, snowArt, , story, voices] = result.parts;
  assert.deepEqual(artwork.versions.map(version => [version.mod.displayName, version.enabled]), [['B art', true], ['A art', false]]);
  assert.equal(artwork.effective.mod.displayName, 'B art');
  assert.equal(partSummary(artwork), 'B art');
  assert.equal(artwork.items.length, 2);
  assert.equal(partSummary(model2), '暂无 Mod');
  assert.equal(partSummary(snowArt), '游戏原版');
  assert.equal(story.title, '剧情立绘 1');
  // What the PC client cannot load is listed with its part, to look at and not to use.
  assert.deepEqual([voices.title, voices.blocked, partCards(voices)], ['语音 · 中文', true, ['澄闪/语音 · 中文›Raw']]);
  const [a, b] = ['A art', 'B art'].map(version => '原皮 · 立绘›' + version);
  assert.deepEqual(partCards(artwork), ['澄闪/' + b, null, '澄闪/' + a]);
  assert.deepEqual(partCards(snowArt), [null, '澄闪/喜夜侍者 · 立绘›Snow']);
  assert.deepEqual(partRequest(artwork, '澄闪/' + a), { choice: { characterName: '澄闪', modName: a },
    others: [{ characterName: '澄闪', modName: b }, { characterName: '澄闪', modName: a }], expected: { ['澄闪/' + a]: false, ['澄闪/' + b]: true } });
  assert.deepEqual(partChanges(artwork, '澄闪/' + a).map(change => [change.modName, change.enable]), [[b, false], [a, true]]);
  assert.deepEqual(partChanges(artwork, null).map(change => [change.modName, change.enable]), [[b, false]]);
  // Without the game's listing the Mods' own parts are still there, and nothing is called "no Mods".
  const offline = operatorParts({ index: null, mods, sections, characterName: '澄闪' });
  assert.deepEqual(offline.parts.map(part => part.key).sort(), [base, portrait, snow, 'raw:语音 · 中文'].sort());
});

test('a story lists each picture, background and portrait from the catalogue, with or without a Mod', async () => {
  const { storyParts, partSummary } = await model;
  const album = 'avg/imgs/avg_img_1_0.ab', back = 'avg/bg/avg_bkg_h1_bg_ch_0.ab', single = 'avg/images/75_i02.ab';
  const amiya = 'avg/characters/char_002_amiya_1.ab', npc = 'avg/characters/avg_npc_012.ab';
  const index = {
    albums: { [album]: { avg_1_1: ['main_1'], bg_1_reflect: ['main_1', 'main_3'], avg_1_3: ['main_3'] }, [back]: { street: ['main_1'] }, 'avg/imgs/avg_img_9_0.ab': { other: ['main_9'] }, [single]: { '75_i02': ['main_1'] } },
    refs: { [amiya]: { storyIds: ['main_1'], operatorId: 'char_002_amiya' }, [npc]: { storyIds: ['main_1'] }, 'avg/characters/avg_npc_099.ab': { storyIds: ['main_2'] } },
  };
  const version = (modName, bundle, enabled, picture) => ({ characterName: '剧情图集', modName, displayName: modName, enabled, subjects: [{ key: bundle, category: 'cg' }],
    bundles: [{ key: picture ? bundle + '::picture::' + picture : bundle, bundle, enabled, targets: [] }] });
  const story = { id: 'main_1', mods: [version('Red', album, true, 'avg_1_1'), version('Blue', album, false, 'avg_1_1')] };
  const result = storyParts({ story, index, operators: new Map([['char_002_amiya', '阿米娅']]) });
  assert.deepEqual(result.sections.map(section => [section.title, section.parts.map(part => part.title)]), [
    ['剧情 CG', ['CG 02', 'CG 1']], ['剧情背景', ['street', '背景 1 · reflect']], ['剧情立绘', ['NPC 012', '阿米娅 1']]]);
  const picture = result.parts.find(part => part.picture === 'avg_1_1');
  assert.equal(picture.key, album + '::picture::avg_1_1');
  assert.equal(partSummary(picture), 'Red · 图集 1 · 1');
  assert.equal(picture.versions.length, 2);
  assert.equal(result.parts.find(part => part.picture === 'bg_1_reflect').versions.length, 0);
  // Resources of no story are listed from their Mods alone.
  const loose = storyParts({ story: { id: 'unassigned', mods: [version('Red', album, true, 'avg_1_1')] }, index });
  assert.deepEqual(loose.parts.map(part => part.key), [album + '::picture::avg_1_1']);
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

test('story pictures are called by their number and what is on them, never by their file', async () => {
  const { pictureTitle } = await import('../app/src/shared/arknights-art.mjs');
  for (const [file, title] of [['75_i02', 'CG 02'], ['avg_8_14_2', 'CG 14 · 2'], ['ac16_6', 'CG 6'], ['avg_5_7_chen', 'CG 7 · chen'], ['avg_ep11', '标题图 11'],
    ['21_g1_interrogat_room', '背景 1 · interrogat room'], ['bg_0_rhodes3', '背景 0 · rhodes3'], ['bg_snowfield_gd', '背景 · snowfield gd'], ['cg_letter', 'CG · letter'], ['24_rl04', 'CG · rl04']])
    assert.equal(pictureTitle(file), title);
});

test('a category of single bundles lists every one the game has, the ones with a Mod first', async () => {
  const { bundleParts, partSummary } = await model;
  const card = name => 'arts/ui/namecardskin/[uc]nc_' + name + '.ab';
  const mod = (modName, bundle, enabled) => ({ characterName: '名片', modName, enabled, subjects: [{ key: bundle, category: 'namecards' }], bundles: [{ key: bundle, enabled, targets: [] }] });
  const result = bundleParts({ bundles: [card('a'), card('b'), card('c')], kind: 'namecards', title: '名片',
    mods: [mod('B one', card('b'), true), mod('B two', card('b'), false), mod('Gone', card('z'), false), { ...mod('Raw', card('a'), false), bundles: [] }] });
  assert.deepEqual(result.parts.map(part => [part.title, part.versions.length, partSummary(part)]),
    [['nc_a', 1, '游戏原版'], ['nc_b', 2, 'B one'], ['nc_z', 1, '游戏原版'], ['nc_c', 0, '暂无 Mod']]);
  assert.deepEqual(result.sections.map(section => [section.title, section.modded, section.parts.length]), [['名片', 1, 4]]);
  assert.deepEqual(bundleParts({ kind: 'namecards', title: '名片' }), { sections: [], parts: [] });
  assert.deepEqual(bundleParts({ bundles: [card('a'), card('b')], kind: 'namecards', title: '名片', names: { namecards: { nc_b: '决意' } } }).parts.map(part => part.title),
    ['nc_a', '决意'], 'the game\'s own name where it has one');
});
