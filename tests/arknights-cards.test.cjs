const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const Module = require('node:module');
const { EventEmitter } = require('node:events');
const { createJobRegistry } = require('../app/src/main/core/jobs.cjs');
const { createModPreview } = require('../app/src/main/games/arknights/preview.cjs');
const { createThumbnails, MARK, VERSION } = require('../app/src/main/games/arknights/thumbnails.cjs');
const gallery = require('../app/src/main/mods/preview-gallery.cjs');
const store = require('../app/src/main/mods/store.cjs');
const files = require('../app/src/main/games/arknights/files.cjs');

function fixture(t) {
  const temp = fs.realpathSync(os.tmpdir());
  const dir = fs.mkdtempSync(path.join(temp, 'qaqr-arknights-cards-'));
  for (const key of ['QAQR_USER_DATA', 'QAQR_DATA_DIR']) {
    const previous = process.env[key];
    process.env[key] = path.join(dir, key);
    t.after(() => { if (previous === undefined) delete process.env[key]; else process.env[key] = previous; });
  }
  t.after(() => {
    store.close();
    assert.equal(path.dirname(fs.realpathSync(dir)), temp);
    fs.rmSync(dir, { recursive: true });
  });
  const root = path.join(process.env.QAQR_DATA_DIR, 'Arknights'), library = path.join(root, 'Mods');
  const mod = { characterName: 'Demo', modName: 'Mod', path: path.join(library, 'Demo', 'DISABLED_Mod') };
  const output = path.join(root, 'output');
  for (const d of [mod.path, output]) fs.mkdirSync(d, { recursive: true });
  const calls = [], notifications = [];
  const cards = (preview, mods = [mod]) => createThumbnails({
    store, gallery, preview, jobs: createJobRegistry({ throttleMs: 0 }), rendererPage: () => 'stub',
    listMods: () => mods, busy: () => false, notify: (...args) => notifications.push(args)
  });
  const worker = (index, extract) => ({
    async open() { calls.push('index'); return index; },
    async extract({ ids: [id] }) { calls.push(id); return { results: { [id]: { directory: output, ...extract(id) } } }; }
  });
  return { root, library, mod, key: store.owner(mod.path), output, cards, worker, calls, notifications };
}

test('scoped artwork uses the bound image for each chapter and honours manual covers', async t => {
  const f = fixture(t);
  const art = require('../app/src/main/games/arknights/art-cover.cjs');
  const card = 'arts/ui/namecardskin/[uc]nc_test.ab', cg = 'avg/imgs/avg_img_1_0.ab';
  const resources = ['camera', 'bg', 'avg_1_1', 'bg_1_reflect'].map((name, i) => {
    const file = 'actual' + i + '.png';
    fs.writeFileSync(path.join(f.mod.path, file), 'fixture');
    return { file, target: 'demo__texture_' + name + '.png', bundle: i < 2 ? card : cg };
  });
  store.set(f.key, files.BINDING_FIELD, JSON.stringify({ schemaVersion: 1, resources }));
  gallery.customImage(f.mod.path, Buffer.from('camera'), '.png', { arknightsPreview: VERSION });
  const images = { avg_1_1: ['main_0'], bg_1_reflect: ['main_1'] };
  assert.equal(art.coverFile(f.mod.path, card), path.join(f.mod.path, 'actual1.png'));
  assert.equal(art.coverFile(f.mod.path, cg, 'main_1', images), path.join(f.mod.path, 'actual3.png'));
  assert.equal(art.coverFile(f.mod.path, cg, 'main_0', images), path.join(f.mod.path, 'actual2.png'));
  assert.equal(art.coverFile(f.mod.path, cg, 'main_2', images), null);
  gallery.customImage(f.mod.path, Buffer.from('manual'), '.png');
  assert.equal(art.coverFile(f.mod.path, card), null);
  gallery.selectImage(f.mod.path, 'actual0.png');
  assert.equal(art.coverFile(f.mod.path, cg, 'main_1', images), null);
});

test('large overlay lists refer only to registered images and respect changed selections', async t => {
  const f = fixture(t);
  const { createCharacterImageCache } = require('../app/src/main/characters/image-cache.cjs');
  const cache = createCharacterImageCache({ cacheDir: f.root });
  const bytes = Buffer.from('synthetic thumbnail');
  gallery.customImage(f.mod.path, bytes, '.png');
  const url = gallery.cardUrl(f.mod.path);
  assert.match(url, /^qaq-character-cover:\/\/mod\/[a-f0-9]{64}$/);
  const response = await cache.handle({ method: 'GET', url });
  assert.deepEqual(Buffer.from(await response.arrayBuffer()), bytes);
  assert.equal((await cache.handle({ method: 'GET', url: 'qaq-character-cover://mod/' + '0'.repeat(64) })).status, 404);
  store.set(f.key, 'selection', null);
  assert.equal((await cache.handle({ method: 'GET', url })).status, 404);
});

test('large groups load only requested cards and coalesce shared covers', async t => {
  const f = fixture(t);
  const mods = Array.from({length: 2000}, (_, i) => ({ ...f.mod, path: f.mod.path + i }));
  const cards = f.cards(f.worker({ items: [], cardItems: [] }), mods);
  await cards.prioritize('Demo');
  assert.deepEqual(f.calls, []);
  await Promise.all([cards.visible(f.mod), cards.visible(f.mod), cards.visible(f.mod)]);
  assert.deepEqual(f.calls, ['index']);
  await cards.visible(f.mod);
  assert.deepEqual(f.calls, ['index']);
});

test('the shared index caches bundle identities and ranked IDs, and a card extracts only the first usable candidate', async t => {
  const f = fixture(t);
  const [a, b, c] = ['a', 'b', 'c'].map(letter => letter.repeat(16));
  const bundle = 'avg/images/demo.ab', binding = { file: 'nested/a.png', target: 'cg_demo.png', bundle };
  fs.mkdirSync(path.join(f.mod.path, 'nested'));
  fs.writeFileSync(path.join(f.mod.path, binding.file), 'art');
  store.set(f.key, files.BINDING_FIELD, JSON.stringify({ schemaVersion: 1, resources: [binding] }));
  store.set(f.key, MARK, 'kept');
  let listings = 0;
  const list = fs.readdirSync;
  t.mock.method(fs, 'readdirSync', (dir, ...args) => {
    if (dir === path.join(f.mod.path, 'nested')) listings++;
    return list(dir, ...args);
  });
  const index = { items: [{ id: a, kind: 'image', category: 'background' }, { id: b, kind: 'image', category: 'cg', bundle }, { id: c, kind: 'spine' }], cardItems: [c, b, a], bundles: [] };
  const preview = createModPreview({
    paths: () => ({ root: f.root, library: f.library, gamePath: '' }), supported: () => true,
    resolveMod: () => f.mod.path, characterIds: () => [], sections: () => [],
    ask: async (request, priority) => {
      f.calls.push(request.items || request.action);
      assert.deepEqual(request.bindings, [binding]);
      assert.equal(request.checkPreview, undefined);
      if (request.action === 'preview-index') return index;
      assert.equal(priority, 'background');
      const id = request.items[0], target = path.join(request.output, id);
      fs.mkdirSync(target);
      const result = id === c ? { error: 'broken' } : { image: 'image.png' };
      fs.writeFileSync(path.join(target, 'result.json'), JSON.stringify(result));
      fs.writeFileSync(path.join(target, 'image.png'), id);
      return id === c ? { success: true } : { success: true, results: { [id]: result } };
    }
  });
  const opened = await preview.open(f.mod);
  assert.equal(listings, 1);
  assert.deepEqual(opened.cardItems, index.cardItems);
  const cached = JSON.parse(fs.readFileSync(path.join(f.root, 'Preview', opened.key, 'index.json')));
  assert.equal(cached.items[1].bundle, bundle);
  assert.deepEqual(cached.cardItems, index.cardItems);
  const cards = f.cards(preview);
  await cards.sweep();
  await cards.sweep();
  assert.deepEqual(f.calls, ['preview-index', [c], [b]]);
  assert.equal(store.get(f.key, MARK), VERSION);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), b);
  assert.equal(f.notifications.length, 1);
  assert.equal(gallery.findPreviewImageFile(f.mod.path), f.notifications[0][2]);
  assert.deepEqual(fs.readdirSync(f.mod.path), ['nested']);
});

test('old kept marks are reconsidered even with a root cover, and an empty recommendation stays empty', async t => {
  const f = fixture(t);
  fs.writeFileSync(path.join(f.mod.path, 'preview.png'), 'obsolete');
  fs.writeFileSync(path.join(f.output, 'body.png'), 'first body');
  store.set(f.key, MARK, 'kept:1');
  const items = [{ id: 'p', kind: 'portrait' }, { id: 'i', kind: 'image', category: 'storyPortrait' }];
  const cards = f.cards(f.worker({ items, cardItems: ['p', 'i'] }, () => ({ variants: [{ image: 'body.png' }, { image: 'other.png' }] })));
  await cards.prioritize('Demo');
  assert.deepEqual(f.calls, ['index', 'p']);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), 'first body');
  assert.equal(fs.readFileSync(path.join(f.mod.path, 'preview.png'), 'utf8'), 'obsolete');
  const second = { ...f.mod, path: path.join(f.library, 'Demo', 'NoArt'), modName: 'NoArt' };
  fs.mkdirSync(second.path);
  const empty = f.cards(f.worker({ items, cardItems: [] }), [second]);
  await empty.add(second);
  await empty.sweep();
  assert.deepEqual(f.calls, ['index', 'p', 'index']);
  assert.equal(store.get(store.owner(second.path), 'image'), undefined);
  await cards.add(second);
  assert.equal(Buffer.from(store.get(store.owner(second.path), 'image')).toString(), 'first body', 'an import under a reused name gets a fresh card');
});

test('a legacy worker can still render a dynamic model or use a standalone illustration', async t => {
  const f = fixture(t);
  const load = Module._load, scripts = [];
  class Window {
    isDestroyed() { return false; }
    destroy() {}
    async loadFile() {}
    webContents = { executeJavaScript: async code => { scripts.push(code); return 'data:image/png;base64,Y2FyZA=='; } };
  }
  t.mock.method(Module, '_load', function (name, ...args) { return name === 'electron' ? { BrowserWindow: Window } : load.call(this, name, ...args); });
  const image = { kind: 'image', category: 'illustration', id: 'art' };
  const items = [image, { kind: 'spine', role: 'front', id: 'front' }, { kind: 'spine', role: 'dynamic', id: 'dynamic' }];
  await f.cards(f.worker({ items }, () => ({ base: 'file:///preview/', model: 'model.json' }))).sweep();
  assert.match(scripts[0], /^window\.renderThumbnail\(/);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), 'card');
  store.set(f.key, MARK, VERSION - 1);
  fs.writeFileSync(path.join(f.output, 'picture.png'), 'illustration');
  await f.cards(f.worker({ items: [image] }, () => ({ image: 'picture.png' }))).sweep();
  assert.deepEqual(f.calls, ['index', 'dynamic', 'index', 'art']);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), 'illustration');
});

test('oversized art uses the hidden renderer for a proportional card and keeps the full extraction', async t => {
  const f = fixture(t);
  const load = Module._load, sizes = [];
  class Image {
    naturalWidth = 3200;
    naturalHeight = 1600;
    async decode() { assert.match(this.src, /^file:.*body\.png$/); }
  }
  const document = { createElement: () => ({
    getContext: () => ({ drawImage: (_image, x, y, w, h) => sizes.push([x, y, w, h]) }),
    toDataURL: () => 'data:image/png;base64,c21hbGw='
  }) };
  class Window {
    isDestroyed() { return false; }
    destroy() {}
    async loadFile() {}
    webContents = { executeJavaScript: code => require('node:vm').runInNewContext(code, { Image, document }) };
  }
  t.mock.method(Module, '_load', function (name, ...args) { return name === 'electron' ? { BrowserWindow: Window } : load.call(this, name, ...args); });
  const full = path.join(f.output, 'body.png');
  fs.writeFileSync(full, 'full');
  const index = { items: [{ id: 'body', kind: 'portrait' }], cardItems: ['body'] };
  await f.cards(f.worker(index, () => ({ variants: [{ image: 'body.png', width: 3200, height: 1600 }] }))).sweep();
  assert.deepEqual(sizes, [[0, 0, 960, 480]]);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), 'small');
  assert.equal(fs.readFileSync(full, 'utf8'), 'full');
});

test('a paste during extraction and explicit gallery or imported selections survive card refresh', async t => {
  const f = fixture(t);
  const page = 'front_char_demo.png';
  fs.writeFileSync(path.join(f.mod.path, page), 'page');
  fs.writeFileSync(path.join(f.output, 'generated.png'), 'generated');
  const index = { items: [{ kind: 'image', id: 'art' }], cardItems: ['art'], atlasFiles: [page] };
  gallery.customImage(f.mod.path, Buffer.from('old'), '.png', { arknightsPreview: VERSION - 1 });
  const cards = f.cards(f.worker(index, () => {
    gallery.customImage(f.mod.path, Buffer.from('pasted'), '.webp');
    return { image: 'generated.png' };
  }));
  await cards.sweep();
  assert.equal(store.get(f.key, MARK), undefined);
  assert.equal(Buffer.from(store.get(f.key, 'image')).toString(), 'pasted');
  await cards.sweep();
  gallery.selectImage(f.mod.path, page);
  await cards.sweep();
  await cards.add(f.mod);
  assert.deepEqual(f.calls, ['index', 'art']);
  assert.equal(f.notifications.length, 0);
  store.set(f.key, 'previewPicked', null);
  assert.equal(cards.replaceable(f.mod.path, index), true, 'old import guessed an atlas');
  store.archive(f.key, gallery.STATE_FILE, Buffer.from(JSON.stringify({ version: 1, image: page })));
  assert.equal(cards.replaceable(f.mod.path, index), false, 'an imported choice has a sidecar in the archive');
  gallery.copySelectedImage(f.mod.path, f.output);
  assert.equal(Buffer.from(store.get(store.owner(f.output), 'image')).toString(), 'page');
  assert.deepEqual(fs.readdirSync(f.output), ['generated.png']);
});

test('import and conversion queue just their own cards and keep tags, bindings and hand-picked images in the store', async t => {
  const f = fixture(t);
  const handlers = new Map(), queued = [], load = Module._load;
  const layout = require('../app/src/main/games/arknights/layout.cjs');
  const app = { getAppPath: () => f.root, whenReady: () => new Promise(() => {}), on() {} };
  const binding = { file: 'converted.png', target: 'illust_char_999_demo_1.png', bundle: 'chararts/char_999_demo.ab' };
  function spawn() {
    const child = Object.assign(new EventEmitter(), { stdin: new EventEmitter(), stdout: new EventEmitter(), stderr: new EventEmitter() });
    child.stdin.write = data => {
      const { id, request } = JSON.parse(data);
      assert.equal(request.action, 'review-import');
      child.stdout.emit('data', Buffer.from(JSON.stringify({ id, result: { success: true, status: 'new' } }) + '\n'));
      child.emit('exit', 0);
    };
    child.stdin.end = data => {
      const { output } = JSON.parse(data);
      if (output) {
        fs.mkdirSync(output);
        fs.writeFileSync(path.join(output, binding.file), 'converted');
        fs.writeFileSync(path.join(output, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources: [binding] }));
      }
      child.stdout.emit('data', Buffer.from(JSON.stringify({ success: true, plans: [{ id: '1', ...binding }], kind: 'm4a', written: 1 })));
      child.emit('close', 0);
    };
    return child;
  }
  const mocks = {
    electron: { app, ipcMain: { handle: (name, fn) => handlers.set(name, fn) } },
    'node:child_process': { spawn },
    '../settings.cjs': { getGameById: () => ({ modFolderPath: f.library }) },
    '../../config/store.cjs': { currentConfig: {} },
    '../config/store.cjs': { currentConfig: {} },
    '../../characters/hidden.cjs': { assertCharacterVisible() {} },
    '../../characters/catalog.cjs': { getCharacterMappingEntry: () => null, getCharacterAliasCandidates: () => [] },
    '../../characters/directories.cjs': { ensureDefaultCharacterFolders() {}, resolveExistingStandardModDirectory: (name, modName) => layout.resolveMod(layout.characterRoot(f.library, name), modName) },
    '../characters/directories.cjs': {},
    '../../ipc/characters.cjs': { storyCatalogue: async () => null },
    './names.cjs': { context: () => ({ operators: { char_999_demo: 'Demo' }, sections: {}, index: null }) },
    '../../characters/skins.cjs': { assertSafeAppearancePathSegment: name => name, getMergedAppearanceSectionDefinitions: () => [], getOfficialAppearanceSections: () => [] },
    '../../desktop/notifications.cjs': { notifyCharacterListChanged() {}, notifyAllModWindowsChanged() {} },
    '../../system/files.cjs': { moveDirectoryWithFallback: fs.renameSync },
    '../../mods/appearance.cjs': { writeModAppearanceSectionMetadata() {} },
    './component.cjs': { resolveFile: () => 'stub.exe', packageInfo: () => ({ manifest: { capabilities: ['preview-serve-v1'] } }) },
    './thumbnails.cjs': { createThumbnails: () => ({ add: mod => queued.push(mod) }) }
  };
  t.mock.method(Module, '_load', function (name, ...args) { return mocks[name] || load.call(this, name, ...args); });
  const service = require('../app/src/main/games/arknights/service.cjs');
  const metadata = require('../app/src/main/mods/metadata.cjs');
  service.registerIpc();
  fs.rmSync(f.library, { recursive: true });
  service.initialize();
  const incoming = path.join(f.library, layout.INCOMING, 'Demo', 'Mod');
  fs.mkdirSync(incoming, { recursive: true });
  fs.writeFileSync(path.join(incoming, 'illust_char_999_demo_1.png'), 'art');
  fs.writeFileSync(path.join(incoming, 'tags.json'), JSON.stringify({ tags: [{ name: 'author' }], notes: 'description' }));
  f.mod.modName = '原皮 · 立绘 · 默认›Mod';
  f.mod.path = path.join(f.library, '干员', 'Demo', '原皮 · 立绘 · 默认', 'DISABLED_Mod');
  assert.equal(await service.prepareImportedMod(incoming), f.mod.path);
  assert.equal(store.get(store.owner(f.mod.path), 'selection'), undefined);
  await new Promise(setImmediate);
  assert.deepEqual(queued, [f.mod]);
  async function convert() {
    const analysis = await handlers.get('arknights:analyze')({}, f.mod);
    assert.equal(analysis.success, true, analysis.error);
    const copy = await handlers.get('arknights:create-copy')({}, { token: analysis.token });
    assert.equal(copy.success, true, copy.error);
    await new Promise(setImmediate);
    assert.equal(queued.at(-1).path, copy.path);
    assert.deepEqual(fs.readdirSync(copy.path), [binding.file]);
    assert.equal([...files.readBindings(copy.path).bindings.values()][0].bundle, binding.bundle);
    return copy.path;
  }
  fs.writeFileSync(path.join(f.mod.path, 'preview.png'), 'old cover');
  const first = await convert();
  assert.equal(store.get(store.owner(first), 'selection'), undefined);
  assert.deepEqual(metadata.readModMetadataFromDir(first), { tags: [{ name: 'author' }], notes: 'description' });
  const owner = store.owner(f.mod.path);
  store.set(owner, 'tagsSource', store.archive(owner, 'tags.json', Buffer.from('{"tags":["archived"],"notes":"archived note"}')));
  fs.unlinkSync(path.join(f.mod.path, 'tags.json'));
  metadata.writeModTagsToDir(f.mod.path, ['edited']);
  gallery.customImage(f.mod.path, Buffer.from('manual'), '.jpg');
  const second = await convert();
  assert.deepEqual(metadata.readModMetadataFromDir(second), { tags: ['edited'], notes: 'archived note' });
  assert.equal(gallery.findPreviewImageFile(second), gallery.findPreviewImageFile(f.mod.path));
  assert.equal(fs.readFileSync(path.join(f.mod.path, 'preview.png'), 'utf8'), 'old cover');
});
