const test = require('node:test');
const assert = require('node:assert/strict');
const { groupResources, logicalKey, selectionKey, bundleOf } = require('../app/src/main/games/arknights/resource-groups.cjs');

const operator = 'char_377_gdglow';
const bundle = 'skinpack/' + operator + '.ab';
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
