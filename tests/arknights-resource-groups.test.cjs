const test = require('node:test');
const assert = require('node:assert/strict');
const { groupResources, logicalKey, selectionKey, bundleOf, looseBinding } = require('../app/src/main/games/arknights/resource-groups.cjs');

const operator = 'char_377_gdglow';
const bundle = 'skinpack/' + operator + '.ab';
test('a loose page follows the exported skin or outfit, while a bound reused skeleton follows its owner', () => {
  const targets = ['front_' + operator + '_boc@4.png', 'back_' + operator + '_boc#4.skel', 'build_' + operator + '_boc#4.png'];
  const groups = groupResources(targets.map(looseBinding));
  assert.deepEqual(groups.map(g => [g.bundle, g.kind, g.skin, g.resources.length]), [
    [bundle, 'battle', operator + '_boc#4', 2], [bundle, 'base', operator + '_boc#4', 1]
  ]);
  assert.equal(looseBinding('dyn_illust_' + operator + '_2.skel').bundle, 'arts/dynchars/' + operator + '_2.ab');
  assert.equal(looseBinding('cover.png'), null);
  const owner = 'chararts/char_008_owl.ab';
  const [reused] = groupResources([{ bundle: owner, target: 'front_char_502_nblade.skel' }]);
  assert.equal(reused.key, owner + '::battle::char_008_owl');
});
test('an unnamed sheet follows its unique illustration prefab without relying on the material name', () => {
  const entry = { bundle: 'chararts/' + operator + '.ab', target: operator + '__texture_sheet.png' };
  const [group] = groupResources([{ ...entry, appearanceAliases: [operator + '_1+'] }]);
  assert.equal(group.key, entry.bundle + '::illustration::' + operator + '_1+');
  assert.equal(groupResources([{ ...entry, appearanceAliases: [operator + '_1', operator + '_2'] }])[0].kind, 'bundle');
});
test('legacy alpha suffixes follow the selected elite stage', () => {
  for (const suffix of ['[alphe]', '_alpha']) {
    const targets = ['illust_' + operator + '_2.png', operator + '__texture_' + operator + '_2' + suffix + '.png'];
    const groups = groupResources(targets.map(target => ({ target, bundle: 'chararts/' + operator + '.ab' })));
    assert.equal(groups.length, 1);
    assert.equal(groups[0].resources.length, 2);
    assert.equal(groups[0].stage, '2');
  }
});
function outfit(variant, masked, withIllustrationMasks) {
  const skin = operator + '_' + variant;
  const targets = ['illust_' + skin + '.png', 'illust_' + skin + 'b.png'];
  if (withIllustrationMasks) for (const suffix of ['', 'b']) targets.push(operator + '__texture_' + skin + suffix + '[alpha].png');
  for (const part of ['front', 'back', 'build']) {
    for (const ext of ['.skel', '.atlas', '.png']) targets.push(part + '_' + skin + ext);
    if (part !== 'build' && masked) targets.push(part + '_' + skin + '[alpha].png');
  }
  return targets.map(target => ({ target, bundle }));
}
test('one Goldenglow pack offers independent outfits with complete pictures, battle and base models', () => {
  const resources = [...outfit('snow#5', true, true), ...outfit('summer#12', true), ...outfit('sanrio#1')];
  const groups = groupResources(resources);
  assert.equal(resources.length, 39);
  assert.deepEqual(groups.map(g => g.resources.length), [4, 8, 3, 2, 8, 3, 2, 6, 3]);
  assert.deepEqual(new Set(groups.flatMap(g => g.resources)), new Set(resources));
  assert.equal(groups[1].kind, 'battle');
  assert.ok(groups[1].resources.every(r => /^(front|back)_.*_snow#5/.test(r.target)));
  assert.ok(groups[0].resources.some(r => r.target.endsWith('b[alpha].png')));
  for (const g of groups) {
    assert.equal(bundleOf(g.key), bundle);
    assert.equal(selectionKey(g.key.toUpperCase()), g.key);
  }
  const swapped = resources.slice().reverse().map(r => ({ bundle: r.bundle.replace('.ab', '.ab76c3.ab'), resource: r.target.toUpperCase() }));
  assert.deepEqual(groupResources(swapped).map(g => g.key).sort(), groups.map(g => g.key).sort());
});
test('dynamic effects follow the owning outfit while ambiguous dependencies keep one complete control', () => {
  const dynamic = 'arts/dynchars/char_377_gdglow_summer#12.ab';
  const animation = ['dyn_illust_char_377_gdglow_summer#12.skel', 'char_377_gdglow_summer#12__texture_350_surtr_07.png']
    .map(target => ({ bundle: dynamic, target }));
  const mixed = [...outfit('summer#12', true), { bundle, target: 'unresolved.png' }];
  const [unknown, model] = groupResources([...mixed, ...animation]);
  assert.equal(unknown.key, bundle);
  assert.deepEqual(unknown.resources, mixed);
  assert.equal(model.skin, 'char_377_gdglow_summer#12');
  assert.equal(model.kind, 'dynamic');
  assert.deepEqual(model.resources, animation);
  const ambiguous = outfit('snow#5', true);
  ambiguous[0].appearanceAliases = ['char_377_gdglow_summer#12'];
  assert.equal(groupResources(ambiguous)[0].key, bundle);
});
test('old keys remain valid without accepting paths or arbitrary role suffixes', () => {
  assert.equal(selectionKey('AVG\\imgs\\cg.012abc.ab'), 'avg/imgs/cg.ab');
  for (const bad of ['../x.ab', 'C:/x.ab', 'x.ab::base::', 'x.ab::voice::char_1_a', 'x.ab::base::char_1_a::', 'a//x.ab']) {
    assert.equal(selectionKey(bad), '');
    assert.equal(logicalKey(bad), '');
  }
});
test('the default look offers its artwork by elite stage, with the cropped copy and mask of each', () => {
  const { mergedKey } = require('../app/src/main/games/arknights/resource-groups.cjs');
  const base = 'chararts/' + operator + '.ab';
  const targets = ['illust_' + operator + '_1.png', 'illust_' + operator + '_1+.png', 'illust_' + operator + '_2.png', 'illust_' + operator + '_2b.png',
    operator + '__texture_' + operator + '_2[alpha].png', 'front_' + operator + '.skel', 'back_' + operator + '.png', 'build_' + operator + '.skel'];
  const groups = groupResources(targets.map(target => ({ target, bundle: base })));
  assert.deepEqual(groups.map(g => [g.key.split('::').slice(1).join('::'), g.skin, g.stage || '', g.resources.length]), [
    ['illustration::' + operator + '_1', operator, '1', 1], ['illustration::' + operator + '_1+', operator, '1+', 1],
    ['illustration::' + operator + '_2', operator, '2', 3], ['battle::' + operator, operator, '', 2], ['base::' + operator, operator, '', 1]]);
  for (const g of groups) assert.equal(selectionKey(g.key.toUpperCase()), g.key);
  const older = base + '::illustration::' + operator;
  assert.deepEqual(groups.map(g => mergedKey(g.key)), [older, older, older, '', '']);
  assert.equal(selectionKey(older), older, 'a choice saved before the stages had keys still reads');
  assert.equal(selectionKey(base + '::battle::' + operator + '_2'), '', 'only artwork has stages');
  assert.equal(mergedKey(bundle + '::illustration::' + operator + '_snow#5'), '');
});

test('each picture of an album is a part of its own with its mask; a picture with a bundle to itself is the bundle', () => {
  const album = 'avg/imgs/avg_img_40_0.ab', single = 'avg/images/75_i02.ab';
  const groups = groupResources([
    { bundle: album, target: 'avg_img_40_0__texture_40_i01.png' }, { bundle: album, target: 'avg_img_40_0__texture_40_i02.png' },
    { bundle: album, target: 'avg_img_40_0__texture_40_i02[alpha].png' }, { bundle: single, target: '75_i02__texture_75_i02.png' }
  ]);
  assert.deepEqual(groups.map(group => [group.key, group.resources.length]), [[album + '::picture::40_i01', 1], [album + '::picture::40_i02', 2], [single, 1]]);
  for (const { key } of groups) assert.equal(selectionKey(key), key);
  assert.equal(selectionKey(single + '::picture::75_i02'), '');
});
