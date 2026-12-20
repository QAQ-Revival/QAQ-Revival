const test = require('node:test');
const assert = require('node:assert/strict');
const model = import('../app/src/renderer/features/arknights/storyRelations.js');

test('an operator\'s story portraits are listed with the Mods for them that are filed elsewhere', async () => {
  const { portraitsElsewhere } = await model;
  const { operatorParts } = await import('../app/src/renderer/features/arknights/parts.js');
  const own = 'avg/characters/char_1035_wisdel_1.ab', renamed = 'avg/characters/avg_1013_spchen_1.ab', npc = 'avg/characters/avg_npc_005_1.ab';
  const group = (key, enabled) => ({ key, bundle: key, kind: 'bundle', skin: '', enabled });
  const mod = (characterName, modName, keys, enabled = false) => ({ characterName, modName, enabled,
    subjects: keys.map(key => ({ key, category: 'story' })), bundles: keys.map(key => group(key, enabled)) });
  const index = {
    operators: { char_1035_wisdel: '维什戴尔', char_1013_chen2: '假日威龙陈' }, refs: { [renamed]: { operatorId: 'char_1013_chen2' } },
    mods: [mod('NPC', 'Pack', [own, renamed, npc], true), mod('维什戴尔', 'Hers', [own]), mod('其他', 'Other', [npc]),
      { ...mod('NPC', 'Told', ['avg/characters/avg_x.ab']), subjects: [{ key: 'avg/characters/avg_x.ab', category: 'story', operatorId: 'char_1035_wisdel' }] }]
  };
  const found = portraitsElsewhere(index, '维什戴尔');
  assert.deepEqual(found.map(item => [item.characterName, item.modName, item.bundles.map(unit => unit.key), item.elsewhere]),
    [['NPC', 'Pack', [own], true], ['NPC', 'Told', ['avg/characters/avg_x.ab'], true]]);
  assert.deepEqual(portraitsElsewhere(index, '假日威龙陈').map(item => [item.modName, item.bundles.map(unit => unit.key)]), [['Pack', [renamed]]]);
  assert.deepEqual(portraitsElsewhere(index, 'NPC'), []);
  assert.deepEqual(portraitsElsewhere(null, '维什戴尔'), []);
  // On her page each is a version of the portrait, switched as the Mod it is, and never one of her whole Mods.
  const parts = operatorParts({ index: null, characterName: '维什戴尔', mods: [{ name: 'Hers', enabled: false, arknightsScope: { bundles: [group(own, false)] } }, ...found] });
  const portrait = parts.parts.find(part => part.key === own);
  assert.deepEqual(portrait.versions.map(version => [version.owner.characterName, version.owner.modName, version.enabled]), [['NPC', 'Pack', true], ['维什戴尔', 'Hers', false]]);
  assert.deepEqual(parts.whole, []);
});

const portrait = 'avg/characters/avg_1013_spchen_1.ab';
const album = 'avg/imgs/avg_img_0_0.ab';
const rogue = 'avg/images/pic_rogue_6_17.ab';
const target = { characterName: '其他', modName: 'Pack' };
const shared = ['act12side', 'story_chen2_set_1', 'story_chen2_set_2'];
const ids = stories => stories.map(story => story.id);
function fixture() {
  const stories = [
    ['act12side', 'activity', '多索雷斯假日'],
    ['act47side', 'activity', '未许之地'],
    ['rogue_6', 'rogue', '沉沦者的黑流树海'],
    ['story_chen2_set_1', 'record', '假日威龙陈 · 归属'],
    ['story_chen2_set_2', 'record', '假日威龙陈 · 道路'],
  ].map(([id, kind, title]) => ({ id, kind, title }));
  const subjects = [portrait, album, rogue].map(key => ({ key }));
  return {
    stories: Object.fromEntries(stories.map(story => [story.id, story])),
    refs: {
      [portrait]: { operatorId: 'char_1013_chen2', storyIds: [...shared, ...shared, 'unassigned', 'unknown'] },
      [rogue]: { storyIds: ['rogue_6'] },
      [album]: { storyIds: ['act47side', 'rogue_6'] },
    },
    modRefs: { '其他/Pack': { [album]: { storyIds: ['act47side'] } } },
    operators: { char_1013_chen2: '假日威龙陈' },
    mods: [{ ...target, subjects, enabled: false, bundleKeys: null,
      bundles: subjects.map(({ key }) => ({ key, bundle: key, enabled: false })) }],
  };
}

test('Mod details combine all known stories and operator aliases without changing the switch owner', async () => {
  const { storyRelations } = await model;
  const index = fixture();
  const links = storyRelations(index, target.characterName, { name: 'Pack', displayName: 'Display name' });
  assert.deepEqual(ids(links.stories), ['act12side', 'act47side', 'rogue_6', 'story_chen2_set_1', 'story_chen2_set_2']);
  assert.deepEqual(links.operators, ['char_1013_chen2']);
  assert.equal(index.mods[0].characterName, '其他');
  index.modRefs['其他/Pack'][album].storyIds = [];
  assert.ok(!ids(storyRelations(index, '其他', { name: 'Pack' }).stories).includes('act47side'));
});

test('one shared unit prompts once, independent units and unchanged choices do not', async () => {
  const { affectedStories } = await model;
  const index = fixture();
  const change = { ...target, enable: true };
  const run = keys => ids(affectedStories(index, [{ ...change, keys }]));
  assert.deepEqual(run([album, rogue]), []);
  assert.deepEqual(run([portrait]), shared);
  assert.deepEqual(run(null), shared);
  assert.deepEqual(affectedStories(index, [{ ...change, enable: false }]), []);
  assert.deepEqual(affectedStories(index, [{ ...change, mod: { pendingEnabled: true } }]), []);
  index.mods[0].bundles[0].enabled = true;
  assert.deepEqual(run(null), []);
  assert.deepEqual(ids(affectedStories(index, [{ ...target, keys: [portrait], enable: false }])), shared);
});

test('parent switches restore the remembered subset, explicit bulk and batches use actual changed keys', async () => {
  const { affectedStories } = await model;
  const index = fixture();
  const mod = index.mods[0];
  const change = { ...target, enable: true };
  mod.bundleKeys = [rogue];
  assert.deepEqual(affectedStories(index, [change]), []);
  assert.deepEqual(ids(affectedStories(index, [{ ...change, keys: null }])), shared);
  mod.bundleKeys = [portrait];
  const second = { ...mod, characterName: 'A', bundleKeys: [album] };
  index.mods.push(second);
  const another = { ...change, characterName: 'A' };
  assert.deepEqual(ids(affectedStories(index, [change, another, change])),
    ['act12side', 'act47side', 'rogue_6', 'story_chen2_set_1', 'story_chen2_set_2']);
  mod.enabled = true;
  mod.bundles[2].enabled = true;
  assert.deepEqual(affectedStories(index, [{ ...target, enable: false }]), []);
});

test('single-select includes a displaced shared resource even when the requested Mod has only one story', async () => {
  const { affectedStories } = await model;
  const index = fixture();
  const enabled = { ...target, enable: true };
  index.mods[0].bundleKeys = [rogue];
  index.mods.push({ ...target, modName: 'Previous', enabled: true, bundles: [{ key: portrait, enabled: true }] });
  const displaced = { ...target, modName: 'Previous', enable: false };
  assert.deepEqual(affectedStories(index, [enabled]), []);
  assert.deepEqual(ids(affectedStories(index, [enabled, displaced])), shared);
  assert.deepEqual(affectedStories(index, [enabled, { ...displaced, mod: { pendingEnabled: true } }]), []);
});

test('only lists longer than three fold, and a compact story row has exactly one switch', async t => {
  const { registerHooks, createRequire } = require('node:module');
  const { transformSync } = await import('rolldown/experimental');
  const hooks = registerHooks({
    load(url, context, next) {
      if (!url.endsWith('.jsx')) return next(url, context);
      const file = require('node:url').fileURLToPath(url);
      const { code } = transformSync(file, require('node:fs').readFileSync(file, 'utf8'), { jsx: { runtime: 'classic' } });
      return { format: 'module', source: code, shortCircuit: true };
    },
  });
  t.after(() => hooks.deregister());
  const app = createRequire(require.resolve('../app/package.json'));
  const { createElement: h } = app('react');
  const { renderToStaticMarkup: render } = app('react-dom/server');
  const { ArknightsStoryContext, ArknightsStoryRelations } = await import('../app/src/renderer/features/arknights/ArknightsStoryRelations.jsx');
  const { ArknightsBundles } = await import('../app/src/renderer/features/arknights/ArknightsBundles.jsx');
  const index = fixture();
  const details = () => render(h(ArknightsStoryContext.Provider, { value: index },
    h(ArknightsStoryRelations, { characterName: '其他', mod: { name: 'Pack' } })));
  const folded = details();
  assert.equal(folded.match(/data-ak-story-link=/g).length, 3);
  assert.match(folded, /aria-expanded="false"/);
  assert.match(folded, /data-ak-operator="char_1013_chen2"/);
  index.mods[0].subjects.length = 1;
  const short = details();
  assert.equal(short.match(/data-ak-story-link=/g).length, 3);
  assert.doesNotMatch(short, /is-folded|aria-expanded/);
  const row = render(h(ArknightsBundles, { ...target, storyIndex: index, compact: true,
    bundles: [index.mods[0].bundles[0]], total: 3 }));
  assert.equal(row.match(/role="switch"/g).length, 1);
  assert.doesNotMatch(row, /ak-bundle-actions/);
});
