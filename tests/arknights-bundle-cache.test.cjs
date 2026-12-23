const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { buildGeneration, evaluate, record, started, leftoverBuilds, discard } = require('../app/src/main/games/arknights/bundle-cache.cjs');

const manifest = (sourceCommit, capabilities = ['current-pc-bundle-rebuild', 'incremental-bundle-build-v1']) => ({ protocol: 1, sourceCommit, capabilities, files: { 'loader/ArkLoader.exe': sourceCommit } });
const gamePath = 'D:\\Games\\Arknights\\Arknights.exe';
const current = (commit, capabilities) => ({ generation: buildGeneration(manifest(commit, capabilities)), gamePath, resourceFingerprint: 'resources' });

test('a rebuilt tools package keeps the bundle cache', () => {
  const state = record(current('aaaa'), { bundleCount: 2409, resourceCount: 28458 });
  assert.deepEqual(evaluate(state, current('bbbb')), { reusable: true, unchanged: true });
  assert.deepEqual([state.bundleCount, state.resourceCount], [2409, 28458]);
});

test('the HD setting changes the manifest but keeps compatible packages available', () => {
  const v3 = current('v3', ['incremental-bundle-build-v3']);
  const enabled = { ...v3, generation: v3.generation + '+stock' };
  const v4 = current('v4', ['incremental-bundle-build-v4']);
  for (const [a, b] of [[v3, enabled], [enabled, v3], [v3, v4], [enabled, { ...v4, generation: v4.generation + '+stock' }]]) {
    assert.deepEqual(evaluate(record(a, {}), b), { reusable: true, unchanged: false });
  }
});

test('changed resources rebuild from the cache instead of from nothing', () => {
  const state = record(current('aaaa'), { bundleCount: 1, resourceCount: 1 });
  assert.deepEqual(evaluate(state, { ...current('bbbb'), resourceFingerprint: 'edited' }), { reusable: true, unchanged: false });
});

test('only a new build generation discards the cache; a moved game rebuilds from it', () => {
  const state = record(current('aaaa'), { bundleCount: 1, resourceCount: 1 });
  assert.deepEqual(evaluate(state, current('aaaa', ['incremental-bundle-build-v3'])), { reusable: false, unchanged: false });
  assert.deepEqual(evaluate(state, { ...current('aaaa'), gamePath: 'E:\\Arknights.exe' }), { reusable: true, unchanged: false });
});

test('leftover builds are found by their exact names and removed without following links', t => {
  const base = path.resolve(__dirname, '../test-results'); fs.mkdirSync(base, { recursive: true });
  const root = fs.mkdtempSync(path.join(base, 'ark-cache-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const stopped = path.join(root, '.qaqr-bundles-s0e9ne2l'), finished = path.join(root, 'bundle-build-0f8fad5b-d9cb-469f-a165-70867728950e');
  const kept = ['PC-Bundles', 'PC-Bundles.previous', 'Resources', 'bundle-build-notes', '.qaqr-bundles-', 'conversion-0f8fad5b-d9cb-469f-a165-70867728950e'].map(name => path.join(root, name));
  for (const directory of [stopped, finished, ...kept]) { fs.mkdirSync(path.join(directory, 'bundles'), { recursive: true }); fs.writeFileSync(path.join(directory, 'bundles/a.ab'), 'bundle'); }
  fs.writeFileSync(path.join(root, '.qaqr-bundles-aaaaaaaa'), 'a file, not a build');
  const outside = path.join(root, 'Resources'), link = path.join(root, '.qaqr-bundles-linked00');
  fs.symlinkSync(outside, link, 'junction');
  assert.deepEqual(leftoverBuilds(root), [stopped, finished].sort());
  assert.deepEqual(leftoverBuilds(path.join(root, 'missing')), []);
  discard([...leftoverBuilds(root), path.join(root, 'missing')]);
  assert.deepEqual(leftoverBuilds(root), []);
  for (const directory of kept) assert.equal(fs.readFileSync(path.join(directory, 'bundles/a.ab'), 'utf8'), 'bundle');
});

test('builds recorded with the package hash carry over as generation 1', () => {
  const state = { schemaVersion: 2, resourceFingerprint: 'resources', componentFingerprint: 'c'.repeat(64), gamePath, bundleCount: 1, resourceCount: 1 };
  assert.deepEqual(evaluate(state, current('bbbb')), { reusable: true, unchanged: true });
  assert.deepEqual(evaluate(state, current('bbbb', ['incremental-bundle-build-v3'])), { reusable: false, unchanged: false });
  assert.deepEqual(evaluate({ ...state, schemaVersion: 1 }, current('bbbb')), { reusable: false, unchanged: false });
});

test('a package without a build generation is keyed by its whole manifest', () => {
  const state = record(current('aaaa', []), { bundleCount: 1, resourceCount: 1 });
  assert.deepEqual(evaluate(state, current('aaaa', [])), { reusable: true, unchanged: true });
  assert.deepEqual(evaluate(state, current('bbbb', [])), { reusable: false, unchanged: false });
  assert.deepEqual(evaluate(null, current('aaaa')), { reusable: false, unchanged: false });
});

test('a build that left Mods out is used as it is until the game has other bundles or the tools fit more', () => {
  const skippedMods = [{ mod: 'lost', missing: ['gone.png'], ambiguous: [] }];
  const at = gameVersion => ({ ...current('aaaa'), gameVersion });
  const state = record(at('26-11-22'), { bundleCount: 1, resourceCount: 1, skippedMods });
  assert.deepEqual(evaluate(state, at('26-11-22')), { reusable: true, unchanged: true });
  assert.deepEqual(evaluate(state, at('26-12-05')), { reusable: true, unchanged: false });
  // Without a version to compare, and for builds recorded before versions were, it is tried again.
  assert.deepEqual(evaluate(record(at(''), { bundleCount: 1, resourceCount: 1, skippedMods }), at('')), { reusable: true, unchanged: false });
  assert.deepEqual(evaluate({ ...state, gameVersion: undefined }, at('26-11-22')), { reusable: true, unchanged: false });
  // Tools that fit more Mods try those again.
  assert.deepEqual(evaluate(state, { ...at('26-11-22'), partialBindings: true }), { reusable: true, unchanged: false });
  const partial = record({ ...at('26-11-22'), partialBindings: true }, state);
  assert.deepEqual(evaluate(partial, { ...at('26-11-22'), partialBindings: true }), { reusable: true, unchanged: true });
});

test('a game update is built for even when no Mod was left out', () => {
  const at = gameVersion => ({ ...current('aaaa'), gameVersion });
  const state = record(at('26-11-22'), { bundleCount: 1, resourceCount: 1 });
  assert.deepEqual(evaluate(state, at('26-11-22')), { reusable: true, unchanged: true });
  // The originals it was made from may still be there, with newer ones beside them.
  assert.deepEqual(evaluate(state, at('26-12-05')), { reusable: true, unchanged: false });
  assert.deepEqual(evaluate(state, { ...at('26-11-22'), partialBindings: true }), { reusable: true, unchanged: true });
});

test('a directory being built in lends its bundles and is never launched from', () => {
  const state = started(current('aaaa'));
  assert.deepEqual(evaluate(state, current('bbbb')), { reusable: true, unchanged: false });
  assert.deepEqual(evaluate(state, current('aaaa', ['incremental-bundle-build-v3'])), { reusable: false, unchanged: false });
});

test("the split-alpha builder migrates v1 entries but never launches their manifest directly", () => {
  const v2 = current('bbbb', ['incremental-bundle-build-v2']);
  const state = record(current('aaaa'), { bundleCount: 1, resourceCount: 1 });
  assert.deepEqual(evaluate(state, v2), { reusable: true, unchanged: false });
  assert.deepEqual(evaluate(record(v2, state), v2), { reusable: true, unchanged: true });
  assert.deepEqual(evaluate(record(v2, state), current('aaaa')), { reusable: false, unchanged: false });
});
