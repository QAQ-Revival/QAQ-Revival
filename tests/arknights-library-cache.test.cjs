const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const store = require('../app/src/main/mods/store.cjs');
const files = require('../app/src/main/games/arknights/files.cjs');
const { createLibraryCache } = require('../app/src/main/games/arknights/library-cache.cjs');
const { inspectSubjectEntries, inspectAppearance } = require('../app/src/main/games/arknights/appearance.cjs');

function setup(t) {
  const temp = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(temp, 'ak-listing-'));
  const before = process.env.QAQR_DATA_DIR;
  const data = process.env.QAQR_DATA_DIR = path.join(root, 'data');
  const library = path.join(data, 'Arknights/Mods');
  const entries = ['A', 'B'].map(modName => {
    const directory = path.join(library, 'Demo', modName);
    fs.mkdirSync(path.join(directory, 'nested'), { recursive: true });
    fs.writeFileSync(path.join(directory, 'nested', 'art.png'), 'pixels');
    return { characterName: 'Demo', directory, modName, enabled: true, hasOperator: false };
  });
  let cache;
  function restart() {
    cache?.close();
    store.close();
    cache = createLibraryCache(path.join(root, 'cache'), 'library');
  }
  restart();
  t.after(() => {
    cache.close();
    store.close();
    if (before == null) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = before;
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true });
  });
  const scan = (fast = false) => cache.batch({ library, fast }, get => inspectSubjectEntries(entries, get));
  return { entries, scan, restart, cache };
}

const manifest = bundle => JSON.stringify({ schemaVersion: 1, resources: [{ file: 'nested/art.png', target: 'art.png', bundle }] });
test('a fresh process reads the overview without walking the Mod tree, then validates only changed inputs', t => {
  const { entries, scan, restart } = setup(t);
  const dir = entries[0].directory;
  const file = path.join(dir, files.RESOURCE_MANIFEST);
  fs.writeFileSync(file, manifest('avg/imgs/a.ab'));
  const walk = t.mock.method(files, 'walk');
  const initial = scan(true);
  assert.equal(initial.stats.scanned, 2);
  assert.equal(initial.result[0].subjects[0].category, 'cg');
  restart();
  const warm = scan(true);
  assert.equal(warm.stats.provisional, true);
  assert.deepEqual(warm.result, initial.result);
  assert.equal(scan().stats.scanned, 0);
  assert.equal(walk.mock.callCount(), 2);
  fs.writeFileSync(file, manifest('avg/characters/p.ab'));
  const change = scan();
  assert.equal(change.stats.scanned, 1);
  assert.equal(change.result[0].subjects[0].category, 'story');
  fs.writeFileSync(path.join(dir, 'nested', 'extra.png'), 'new');
  assert.equal(scan().stats.scanned, 1);
  fs.unlinkSync(path.join(dir, 'nested', 'extra.png'));
  assert.equal(scan().stats.scanned, 1);
  entries.shift();
  assert.deepEqual(scan().result.map(m => m.modName), ['B']);
});

test('managed bindings, labels and switches invalidate a single row, while thumbnails are irrelevant', t => {
  const { entries, scan, restart } = setup(t);
  const dir = entries[0].directory, owner = store.owner(dir);
  store.set(owner, files.BINDING_FIELD, manifest('avg/imgs/a.ab'));
  assert.equal(scan().stats.scanned, 2);
  store.set(owner, 'arknightsPreview', 3);
  assert.equal(scan().stats.scanned, 0);
  store.set(owner, files.BINDING_FIELD, manifest('avg/characters/a.ab'));
  restart();
  const changed = scan(true);
  assert.equal(changed.result[0].subjects[0].category, 'story');
  assert.equal(changed.stats.scanned, 1);
  store.set(owner, 'metadata', JSON.stringify({ displayName: 'new name' }));
  assert.equal(scan().result[0].displayName, 'new name');
  store.set(owner, 'arknights-split', JSON.stringify({ source: '原来的包' }));
  assert.equal(scan().result[0].packageName, '原来的包');
  entries[0].enabled = false;
  assert.equal(scan(true).result[0].bundles[0].enabled, false);
});

test('operator appearance cache matches fresh classification and respects the current skin catalogue', t => {
  const { cache, entries } = setup(t);
  const dir = entries[0].directory;
  const run = id => cache.batch({}, get => get(dir, id, listing => inspectAppearance(dir, [], listing)));
  assert.deepEqual(run('catalogue').result, inspectAppearance(dir, []));
  assert.equal(run('catalogue').stats.scanned, 0);
  assert.equal(run('other').stats.scanned, 1);
});
