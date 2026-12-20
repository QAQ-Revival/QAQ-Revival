const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { deploy, planDeployment, fingerprint, MARKER } = require('../app/src/main/games/arknights/deployment.cjs');
const files = require('../app/src/main/games/arknights/files.cjs');
const root = path.resolve(__dirname, '../test-results');
fs.mkdirSync(root, { recursive: true });
function fixture(t) {
  const dir = fs.mkdtempSync(path.join(root, 'arknights-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const library = path.join(dir, 'library'), mod = path.join(library, 'operator', 'mod');
  fs.mkdirSync(mod, { recursive: true });
  fs.writeFileSync(path.join(mod, 'illust_char_4215_buddy_mh#2.png'), 'image');
  return { dir, library, mod, destination: path.join(dir, 'runtime', 'M4A-Mods'), entries: [{ name: 'operator/mod', path: mod }] };
}
test('a startup check never creates or replaces a deployment, even with pending changes', t => {
  const f = fixture(t);
  const check = () => deploy({ ...f, checkOnly: true, copy: () => assert.fail('unexpected copy') });
  assert.equal(check(), null);
  assert(!fs.existsSync(f.destination));
  const first = deploy(f);
  assert.deepEqual(check(), first);
  const before = fingerprint(f.destination);
  fs.appendFileSync(path.join(f.mod, 'illust_char_4215_buddy_mh#2.png'), 'updated');
  assert.equal(check(), null);
  assert.equal(fingerprint(f.destination), before);
});

test('M4A deployment excludes metadata and nested disabled resources, removes disabled Mods and rolls back copy failures', t => {
  const f = fixture(t);
  fs.writeFileSync(path.join(f.mod, 'preview.png'), 'preview');
  fs.writeFileSync(path.join(f.mod, 'tags.json'), '{}');
  fs.mkdirSync(path.join(f.mod, 'DISABLED_variant'));
  fs.writeFileSync(path.join(f.mod, 'DISABLED_variant', 'old.ab'), 'old bundle');
  let renameAttempts = 0;
  assert.equal(deploy({ ...f, rename(from, to) {
    if (renameAttempts++ === 0) throw Object.assign(Error('temporary Windows sharing violation'), { code: 'EPERM' });
    fs.renameSync(from, to);
  } }).fileCount, 1);
  assert.equal(renameAttempts, 2);
  const old = fs.readFileSync(path.join(f.destination, MARKER), 'utf8');
  fs.writeFileSync(path.join(f.mod, 'new.png'), 'new');
  assert.throws(() => deploy({ ...f, copy() { throw Error('disk full'); } }), /disk full/);
  assert.equal(fs.readFileSync(path.join(f.destination, MARKER), 'utf8'), old);
  assert.equal(deploy({ ...f, entries: [] }).modCount, 0);
  assert.deepEqual(fs.readdirSync(f.destination), [MARKER]);
  assert.equal(fs.readFileSync(path.join(f.mod, 'preview.png'), 'utf8'), 'preview');
});
test('resource keys detect cross-Mod aliases, preserve front/back identities and block raw bundles', t => {
  const f = fixture(t), second = path.join(f.library, 'operator', 'second');
  fs.mkdirSync(second);
  fs.writeFileSync(path.join(second, 'char_4215_buddy_mh_2.png'), 'duplicate');
  assert.throws(() => planDeployment([...f.entries, { name: 'second', path: second }]));
  assert.notEqual(files.resourceKey('front_char_4215_buddy.png'), files.resourceKey('back_char_4215_buddy.png'));
  assert.equal(files.resourceKey('illust_char_4215_buddy[alphe].png'), files.resourceKey('char_4215_buddy_alpha.png'));
  fs.writeFileSync(path.join(f.mod, 'char_4215_buddy.ab'), 'UnityFS');
  assert.throws(() => files.assertLoadable(f.mod));
});

test('unchanged deployments survive a manager restart without copying or replacing directories', t => {
  const f = fixture(t);
  deploy(f);
  const before = fs.readFileSync(path.join(f.destination, MARKER), 'utf8');
  deploy({ ...f, copy() { assert.fail('An unchanged resource was copied'); }, rename() { assert.fail('An unchanged deployment was replaced'); } });
  assert.equal(fs.readFileSync(path.join(f.destination, MARKER), 'utf8'), before);
  const source = path.join(f.mod, 'illust_char_4215_buddy_mh#2.png');
  const stat = fs.statSync(source);
  fs.writeFileSync(source, 'other');
  fs.utimesSync(source, stat.atime, stat.mtime);
  const copied = [];
  deploy({ ...f, copy(from, to) { copied.push(from); fs.copyFileSync(from, to); } });
  assert.deepEqual(copied, [source]);
});

test('a verified launch can skip staged files, but a rebuild repairs missing copies by directory', t => {
  const f = fixture(t);
  const { modId } = require('../app/src/main/games/arknights/reload.cjs');
  const nested = path.join(f.mod, 'nested');
  fs.mkdirSync(nested);
  for (const name of ['a.png', 'b.png', 'c.png']) fs.writeFileSync(path.join(nested, name), name);
  deploy(f);
  const original = fingerprint(f.destination);
  const staged = path.join(f.destination, modId(f.mod), 'nested');
  const missing = path.join(staged, 'c.png');
  fs.unlinkSync(missing);
  const readdir = fs.readdirSync, exists = fs.existsSync;
  let listings = 0;
  t.mock.method(fs, 'readdirSync', (dir, ...args) => {
    if (dir === staged) listings++;
    return readdir(dir, ...args);
  });
  t.mock.method(fs, 'existsSync', file => {
    assert.notEqual(path.dirname(file), staged, 'Deployment checked a file individually');
    return exists(file);
  });
  const canReuseBuild = value => value === original;
  deploy({ ...f, canReuseBuild, copy: () => assert.fail('A cached launch copied resources') });
  assert.equal(listings, 0);
  assert.equal(exists(missing), false);
  deploy(f);
  assert.equal(listings, 1);
  assert.equal(fs.readFileSync(missing, 'utf8'), 'c.png');
  fs.writeFileSync(path.join(nested, 'a.png'), 'edited');
  deploy({ ...f, canReuseBuild });
  assert.notEqual(fingerprint(f.destination), original);
  assert.equal(fs.readFileSync(path.join(staged, 'a.png'), 'utf8'), 'edited');
});

// What the file system records about a file. The tools remember a file's content by it, so a
// deployment that touches a file it could have left alone makes them read the file again.
const identity = file => { const stat = fs.statSync(file, { bigint: true }); return [stat.ino, stat.nlink, stat.mtimeNs, stat.ctimeNs].join(':'); };
test('a deployment replaces the folders of the Mods that changed and leaves every other file as it was', t => {
  const f = fixture(t), second = path.join(f.library, 'operator', 'second'), third = path.join(f.library, 'operator', 'third');
  for (const [mod, name] of [[second, 'char_002_other.png'], [third, 'char_003_third.png']]) { fs.mkdirSync(mod); fs.writeFileSync(path.join(mod, name), 'image of ' + name); }
  const entries = [...f.entries, { name: 'operator/second', path: second }, { name: 'operator/third', path: third }];
  deploy({ ...f, entries });
  const { modId } = require('../app/src/main/games/arknights/reload.cjs');
  const deployed = (mod, name) => path.join(f.destination, modId(mod), name);
  const kept = [deployed(f.mod, 'illust_char_4215_buddy_mh#2.png'), deployed(third, 'char_003_third.png')];
  const before = kept.map(identity);
  fs.writeFileSync(path.join(second, 'char_002_other.png'), 'edited image');
  const copied = [];
  const copy = (from, to) => { copied.push(path.basename(from)); fs.copyFileSync(from, to); };
  deploy({ ...f, entries, copy });
  assert.deepEqual(copied, ['char_002_other.png']);
  assert.equal(fs.readFileSync(deployed(second, 'char_002_other.png'), 'utf8'), 'edited image');
  assert.deepEqual(kept.map(identity), before);
  // A Mod that is switched off leaves, one that is switched on arrives, and the rest stays.
  deploy({ ...f, entries: entries.slice(0, 2), copy });
  assert.equal(fs.existsSync(path.join(f.destination, modId(third))), false);
  assert.deepEqual([copied.length, identity(kept[0])], [1, before[0]]);
  deploy({ ...f, entries, copy });
  assert.deepEqual([copied.slice(1), identity(kept[0])], [['char_003_third.png'], before[0]]);
  assert.deepEqual(fs.readdirSync(path.dirname(f.destination)), [path.basename(f.destination)], 'Nothing is left beside the deployment');
});
test('a deployment that stopped halfway is completed by the next one, and an earlier whole copy is removed', t => {
  const f = fixture(t), second = path.join(f.library, 'operator', 'second');
  fs.mkdirSync(second); fs.writeFileSync(path.join(second, 'char_002_other.png'), 'image');
  const entries = [...f.entries, { name: 'operator/second', path: second }];
  deploy({ ...f, entries });
  const { modId } = require('../app/src/main/games/arknights/reload.cjs');
  const kept = path.join(f.destination, modId(f.mod), 'illust_char_4215_buddy_mh#2.png'), before = identity(kept);
  fs.writeFileSync(path.join(second, 'char_002_other.png'), 'edited');
  assert.throws(() => deploy({ ...f, entries, rename() { throw Object.assign(Error('stopped'), { code: 'EIO' }); } }), /stopped/);
  // The marker no longer vouches for the Mod whose folder was taken away.
  assert.deepEqual(Object.keys(JSON.parse(fs.readFileSync(path.join(f.destination, MARKER), 'utf8')).sources), [path.join(modId(f.mod), 'illust_char_4215_buddy_mh#2.png')]);
  const previous = path.join(path.dirname(f.destination), 'DISABLE_QAQR_previous');
  fs.cpSync(f.destination, previous, { recursive: true });
  const copied = [];
  deploy({ ...f, entries, copy(from, to) { copied.push(path.basename(from)); fs.copyFileSync(from, to); } });
  assert.deepEqual(copied, ['char_002_other.png']);
  assert.equal(fs.readFileSync(path.join(f.destination, modId(second), 'char_002_other.png'), 'utf8'), 'edited');
  assert.equal(identity(kept), before);
  assert.equal(fs.existsSync(previous), false);
});

test('the fingerprint of a deployment follows edits, bindings and priority changes without looking at the deployed files', t => {
  const f = fixture(t);
  assert.equal(fingerprint(f.destination), fingerprint(path.join(f.dir, 'missing')));
  deploy(f);
  const first = fingerprint(f.destination);
  assert.notEqual(first, fingerprint(path.join(f.dir, 'missing')));
  deploy(f);
  assert.equal(fingerprint(f.destination), first, 'A deployment that changed nothing is the same one');
  const marker = path.join(f.destination, MARKER);
  const data = JSON.parse(fs.readFileSync(marker));
  fs.writeFileSync(marker, JSON.stringify({ ...data, modOrder: [...data.modOrder, 'changed-priority'] }));
  assert.notEqual(fingerprint(f.destination), first);
  fs.writeFileSync(marker, JSON.stringify(data));
  const source = path.join(f.mod, 'illust_char_4215_buddy_mh#2.png'), stat = fs.statSync(source);
  fs.writeFileSync(source, 'other'); fs.utimesSync(source, stat.atime, stat.mtime);
  deploy(f);
  const edited = fingerprint(f.destination);
  assert.notEqual(edited, first);
  fs.writeFileSync(path.join(f.mod, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources: [{ file: 'illust_char_4215_buddy_mh#2.png', target: 'illust_char_4215_buddy_mh#2.png', bundle: 'skinpack/char_4215_buddy.ab' }] }));
  deploy(f);
  assert.notEqual(fingerprint(f.destination), edited);
});
test('resource overlaps require confirmation of the exact content and never reuse an approval after a file changes', t => {
  const f = fixture(t), second = path.join(f.library, 'operator', 'second');
  fs.mkdirSync(second);
  fs.writeFileSync(path.join(second, 'char_4215_buddy_mh_2.png'), 'different image');
  const entries = [...f.entries, { name: 'operator/second', path: second }];
  const { findConflicts } = require('../app/src/main/games/arknights/deployment.cjs');
  const approvedConflictIds = findConflicts(entries).map(conflict => conflict.id);
  assert.equal(approvedConflictIds.length, 1);
  assert.throws(() => deploy({ ...f, entries }));
  assert.equal(deploy({ ...f, entries, approvedConflictIds }).fileCount, 2);
  const marker = JSON.parse(fs.readFileSync(path.join(f.destination, MARKER), 'utf8'));
  assert.equal(marker.approvedResourcePairs.length, 1);
  assert.equal(marker.approvedResourcePairs[0].length, 2);
  fs.writeFileSync(path.join(second, 'char_4215_buddy_mh_2.png'), 'updated conflicting content');
  assert.throws(() => deploy({ ...f, entries, approvedConflictIds }));
});
test('deployment refuses game writes, overlapping libraries, junctions and unowned destinations', t => {
  const f = fixture(t);
  assert.throws(() => deploy({ ...f, gamePath: path.join(f.dir, 'Arknights.exe') }));
  assert.throws(() => deploy({ ...f, destination: path.join(f.library, 'output') }));
  fs.mkdirSync(f.destination, { recursive: true });
  fs.writeFileSync(path.join(f.destination, 'existing.png'), 'user file');
  assert.throws(() => deploy(f));
  assert.equal(fs.readFileSync(path.join(f.destination, 'existing.png'), 'utf8'), 'user file');
  const link = path.join(f.dir, 'linked');
  fs.symlinkSync(f.mod, link, 'junction');
  assert.throws(() => files.walk(link));
});
test('Arknights appearances keep safe section IDs and exact legacy resource aliases', () => {
  const catalog = require('../runtime-resources/games/arknights/character-skins/catalog.json');
  require('../app/src/main/characters/skin-catalog-source.cjs').validateCatalog(catalog, 'arknights');
  const buddy = catalog.characters.find(character => character.characterId === 'char_4215_buddy');
  const skin = buddy.skins.find(skin => skin.nameZh === '露营时间喵！');
  assert(skin.aliases.includes('illust_char_4215_buddy_mh#2'));
  assert(skin.aliases.includes('illust_char_4215_buddy_mh_2'));
  assert.equal(skin.sectionId, 'skin:' + skin.id);
});

test('bundle-scoped resources keep distinct objects separate, share identical files and preserve bindings during deployment', t => {
  const f = fixture(t), second = path.join(f.library, 'operator', 'second');
  fs.mkdirSync(second);
  const filename = 'illust_char_4215_buddy_mh#2.png';
  const manifest = (root, bundle) => fs.writeFileSync(path.join(root, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources: [{ file: filename, target: filename, bundle }] }));
  manifest(f.mod, 'skinpack/char_4215_buddy.ab');
  fs.writeFileSync(path.join(second, filename), 'other object');
  manifest(second, 'arts/dynchars/char_4215_buddy_mh#2.ab');
  const entries = [...f.entries, { path: second, name: 'second' }];
  assert.equal(planDeployment(entries).length, 2);
  assert.equal(deploy({ ...f, entries }).fileCount, 2);
  assert.equal(files.readBindings(f.destination).bindings.size, 2);
  manifest(second, 'skinpack/char_4215_buddy.ab');
  assert.throws(() => planDeployment(entries));
  fs.writeFileSync(path.join(second, filename), 'image');
  assert.equal(planDeployment(entries).length, 2);
  const before = files.fingerprint(f.mod);
  manifest(f.mod, 'chararts/char_4215_buddy.ab');
  assert.notEqual(files.fingerprint(f.mod), before);
  fs.writeFileSync(path.join(f.mod, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources: [{ file: '../outside.png', target: filename, bundle: 'skinpack/char_4215_buddy.ab' }] }));
  assert.throws(() => files.inspect(f.mod));
});

test('Arknights appearance inference separates base, individual skins, shared files and multi-skin bundles', () => {
  const { classifyResources, SHARED_SECTION } = require('../app/src/main/games/arknights/appearance.cjs');
  const catalog = require('../runtime-resources/games/arknights/character-skins/catalog.json');
  const sections = catalog.characters.find(item => item.characterId === 'char_2025_shu').skins;
  const spring = sections.find(item => item.id.endsWith('.nian.11')).sectionId;
  assert.equal(classifyResources(['dyn_illust_char_2025_shu.png'], sections).sectionId, 'base');
  assert.equal(classifyResources([{ resource: 'char_2025_shu_2__texture_effect.png', bundle: 'arts/dynchars/char_2025_shu_2.ab' }], sections).sectionId, 'base');
  assert.equal(classifyResources(['illust_char_2025_shu_nian#11.png', 'dyn_portrait_char_2025_shu_nian_11.skel'], sections).sectionId, spring);
  assert.equal(classifyResources(['illust_char_2025_shu_nian#11.png', 'illust_char_2025_shu_nlc#1.png'], sections).sectionId, SHARED_SECTION);
  assert.equal(classifyResources(['illust_char_2025_shu_nian#11.png', 'build_char_2025_shu.png'], sections).sectionId, SHARED_SECTION);
  assert.equal(classifyResources(['char_2025_shu.ab'], sections).sectionId, SHARED_SECTION);
});

test('converted resource bindings live outside Mods and only deploy with their resources', t => {
  const f = fixture(t);
  const store = require('../app/src/main/mods/store.cjs');
  const previous = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = path.join(f.dir, 'data');
  try {
    const file = 'illust_char_4215_buddy_mh#2.png';
    const manifest = JSON.stringify({ schemaVersion: 1, resources: [{ file, target: file, bundle: 'skinpack/buddy.ab' }] });
    store.set(store.owner(f.mod), 'arknights-bindings', manifest);
    assert.equal(files.readBindings(f.mod).bindings.size, 1);
    deploy(f);
    assert.equal(files.readBindings(f.destination).bindings.size, 1);
    assert.deepEqual(fs.readdirSync(f.mod), [file]);
    deploy({ ...f, copy: () => assert.fail('unchanged files copied') });
  } finally {
    store.close();
    if (previous === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = previous;
  }
});
