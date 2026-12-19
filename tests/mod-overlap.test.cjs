const test = require('node:test');
const assert = require('node:assert/strict');

const load = () => import('../app/src/renderer/features/mods/model/modOverlap.js');
const loaders = [
  { id: 'efmr', label: 'EFMR', primary: true, enabled: true },
  { id: 'efmi', label: 'EFMI', primary: false, enabled: false },
  { id: 'eff', label: 'EFF', primary: false, enabled: true }
];
const mod = (name, loader, enabled = true, appearanceSectionId = 'base') => ({ name, loader, enabled, appearanceSectionId });

test('the single-select switch keeps its old setting and stores the part mode apart from it', async () => {
  const { exclusiveModeOf, exclusivePreferences } = await load();
  assert.equal(exclusiveModeOf(undefined), 'off');
  assert.equal(exclusiveModeOf({ exclusiveMode: true }), 'character');
  assert.equal(exclusiveModeOf({ exclusiveMode: false, partExclusive: true }), 'part');
  assert.equal(exclusiveModeOf({ exclusiveMode: true, partExclusive: true }), 'character', 'the overlay switching it on wins');
  for (const mode of ['off', 'character', 'part']) assert.equal(exclusiveModeOf(exclusivePreferences(mode)), mode);
  assert.equal(exclusivePreferences('part').exclusiveMode, false, 'the overlay sees part mode as off');
});

test('enabling a Mod displaces the whole character, or in part mode the same loader and section of a loader without overlap checks', async () => {
  const { displacedBy } = await load();
  const mods = [mod('a', 'efmr'), mod('b', 'efmr', true, 'skin:x'), mod('c', 'eff'), mod('d', 'eff', true, 'skin:x'), mod('e', 'eff', false), mod('f', 'eff')];
  const names = list => list.map(item => item.name);
  assert.deepEqual(names(displacedBy(mods, mods[5], 'off', loaders)), []);
  assert.deepEqual(names(displacedBy(mods, mods[5], 'character', loaders)), ['a', 'b', 'c', 'd']);
  assert.deepEqual(names(displacedBy(mods, mods[5], 'part', loaders)), ['c']);
  assert.deepEqual(names(displacedBy(mods, mods[0], 'part', loaders)), [], 'the primary loader leaves overlaps to the main process');
  assert.deepEqual(names(displacedBy([mod('x'), mod('y')], mod('z'), 'part', [])), [], 'a single loader carries no loader field');
});

test('a cross-loader conflict needs both loaders on and enabled Mods of both in one section', async () => {
  const { crossLoaderConflicts } = await load();
  const mods = [mod('外套', 'efmr'), mod('泳装', 'eff'), mod('礼服', 'eff', false), mod('皮肤', 'efmr', true, 'skin:x'), mod('停放', 'efmi')];
  assert.deepEqual(crossLoaderConflicts(mods, loaders), [{
    sectionId: 'base',
    loaders: [{ id: 'efmr', label: 'EFMR', mods: ['外套'] }, { id: 'eff', label: 'EFF', mods: ['泳装'] }]
  }]);
  assert.deepEqual(crossLoaderConflicts(mods, loaders.map(loader => loader.id === 'eff' ? { ...loader, enabled: false } : loader)), []);
  assert.deepEqual(crossLoaderConflicts(mods.filter(item => item.name !== '泳装'), loaders), []);
  assert.deepEqual(crossLoaderConflicts([mod('a', 'eff'), mod('b', 'eff')], loaders), [], 'one loader alone is single select\'s business');
});
