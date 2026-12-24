const assert = require('node:assert/strict');
const test = require('node:test');

test('category membership keeps custom characters and separates exact resource names', async () => {
  const { categoryOf, sectionsOf } = await import('../app/src/renderer/features/characters/model/libraryCategories.js');
  const rows = ['UI', '小刻', '通用资源', '模块依赖', '米米诺', '大世界', '功能', '其他', 'NPC', 'UI-chan'].map(name => ({ name }));
  const groups = sectionsOf(rows);
  assert.deepEqual(groups.map(([id]) => id), ['characters', 'npc', 'world', 'interface', 'shared', 'utilities', 'other']);
  assert.deepEqual(groups[0][1].map(row => row.name), ['小刻', '米米诺', 'UI-chan']);
  assert.deepEqual(groups[4][1], [rows[2], rows[3]]);
  assert.equal(categoryOf('武器'), 'weapons');
  assert.equal(categoryOf('光锥'), 'weapons');
  assert.equal(categoryOf('UI', { UI: 'characters' }), 'characters');
  assert.equal(categoryOf('共享贴图', { 共享贴图: 'shared' }), 'shared');
  assert.equal(categoryOf('界面', { 界面: 'unknown' }), 'interface');
  assert.equal(categoryOf('constructor'), 'characters');
  for (const name of ['ModularFollow', 'ModularMenuFocus', 'ModularPalette']) {
    assert.equal(categoryOf(name), 'shared');
    assert.equal(categoryOf(name, { [name]: 'utilities' }), 'utilities');
  }
});

test('every game but Arknights comes with groups besides its characters, and a library opens with them', async () => {
  const { missingGroups, RESOURCE_DIRS } = require('../app/src/main/characters/catalog-source.cjs');
  const { categoryOf } = await import('../app/src/renderer/features/characters/model/libraryCategories.js');
  for (const [game, directory] of Object.entries(RESOURCE_DIRS)) {
    if (game === 'arknights') continue;
    const { defaultCharacters: roster } = require(`../runtime-resources/games/${directory}/character-config.json`);
    const shown = new Set(roster.map(name => categoryOf(name)));
    for (const id of ['characters', 'npc', 'weapons', 'world', 'interface', 'utilities']) assert.ok(shown.has(id), `${game}: ${id}`);
    assert.deepEqual(missingGroups([], roster), roster);
    assert.deepEqual(missingGroups([roster[0]], roster), roster.filter(name => categoryOf(name) !== 'characters'), game);
    assert.deepEqual(missingGroups([roster[0], 'NPC'], roster), []);
  }
});

test('tabs are there without folders, and the old catch-all folders only show while they hold Mods', async () => {
  const { libraryLayout, placeOf } = await import('../app/src/renderer/features/characters/model/libraryCategories.js');
  const tabs = ['all', 'characters', 'npc', 'weapons', 'world', 'interface', 'utilities', 'other'];
  const row = (name, modCount = 0) => ({ name, modCount }), names = layout => layout.rows.map(item => item.name);
  assert.deepEqual(libraryLayout('zzz', [], {}).tabs, tabs);
  const map = { 千古洑流: 'weapons', 云海之翼: 'world.gliders', 旧选择: 'world' };
  const waves = libraryLayout('wuthering-waves', [row('今汐'), row('武器'), row('滑翔翼', 2), row('载具'), row('千古洑流'), row('云海之翼'), row('旧选择')], map);
  assert.deepEqual(waves.tabs, tabs);
  assert.deepEqual(names(waves), ['今汐', '滑翔翼', '千古洑流', '云海之翼', '旧选择']);
  assert.deepEqual([waves.isLoose('滑翔翼'), waves.isLoose('云海之翼')], [true, false]);
  assert.deepEqual(waves.kinds('world'), ['world.scenes', 'world.gliders', 'world.vehicles']);
  assert.deepEqual(waves.kinds('weapons'), []);
  assert.ok(waves.places.includes('world.vehicles') && !waves.places.includes('world'));
  assert.deepEqual(['云海之翼', '旧选择', '载具'].map(name => placeOf(name, map)), ['world.gliders', 'world.scenes', 'world.vehicles']);
  // One kind only: no division. A folder the user filed elsewhere is one like any other.
  assert.deepEqual(libraryLayout('zzz', [row('大世界', 1)], {}).kinds('world'), []);
  assert.deepEqual(names(libraryLayout('zzz', [row('武器')], { 武器: 'characters' })), ['武器']);
  // Endfield keeps the tabs of the folders it has, under their own names.
  const endfield = libraryLayout('endfield', [row('佩丽卡'), row('UI')], {});
  assert.deepEqual([endfield.tabs, names(endfield), endfield.isLoose('UI')], [['all', 'characters', 'interface'], ['佩丽卡', 'UI'], false]);
});
