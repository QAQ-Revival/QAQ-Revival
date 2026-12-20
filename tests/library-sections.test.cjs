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
  assert.equal(categoryOf('UI', { UI: 'characters' }), 'characters');
  assert.equal(categoryOf('共享贴图', { 共享贴图: 'shared' }), 'shared');
  assert.equal(categoryOf('界面', { 界面: 'unknown' }), 'interface');
  assert.equal(categoryOf('constructor'), 'characters');
  for (const name of ['ModularFollow', 'ModularMenuFocus', 'ModularPalette']) {
    assert.equal(categoryOf(name), 'shared');
    assert.equal(categoryOf(name, { [name]: 'utilities' }), 'utilities');
  }
});
