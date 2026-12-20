const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const Module = require('node:module');
const { EventEmitter } = require('node:events');
const { createArchiveDownloads } = require('../app/src/main/market/archive-downloads.cjs');
const sourceLinks = require('../app/src/main/mods/source-links.cjs');

function folder(t, prefix) {
  const base = fs.realpathSync(os.tmpdir()), dir = fs.mkdtempSync(path.join(base, prefix));
  t.after(() => { assert.equal(path.dirname(dir), base); fs.rmSync(dir, { recursive: true, force: true }); });
  return dir;
}
const tick = () => new Promise(resolve => setImmediate(resolve));

test('a finished post attachment remembers its post page without showing it in the task list', async t => {
  const userData = folder(t, 'qaqr-source-attachment-'), runs = [];
  const post = { id: '9', user: '2', service: 'patreon', gameId: 'endfield', url: 'https://pawchive.pw/patreon/user/2/post/9', file: null,
    attachments: [{ name: 'mod.zip', path: '/aa/mod.zip', url: 'https://file.pawchive.pw/data/aa/mod.zip?f=mod.zip' }] };
  const manager = createArchiveDownloads({ userData, services: { pawchive: { getPost: async () => ({ post }) } }, controlTransfer: () => {},
    transfer: task => new Promise(resolve => runs.push({ task, resolve })) });
  t.after(() => manager.shutdown());
  const { task } = await manager.download({ source: 'pawchive', post: { id: '9', user: '2', service: 'patreon' }, filePath: '/aa/mod.zip' }); await tick();
  const archive = path.join(userData, 'mod.zip'); fs.writeFileSync(archive, 'zip');
  assert.equal(manager.sourceUrlFor(archive), '', 'Unfinished downloads have no installable file');
  runs[0].resolve(archive); await tick();
  assert.equal(manager.list().tasks[0].status, 'completed');
  assert.equal('sourceUrl' in manager.list().tasks[0], false);
  assert.equal(manager.sourceUrlFor(archive.toUpperCase()), post.url);
  assert.equal(manager.sourceUrlFor(path.join(userData, 'other.zip')), '');
  assert.equal(createArchiveDownloads({ userData, services: {}, controlTransfer: () => {}, transfer: () => {} }).sourceUrlFor(archive), post.url, 'The page survives a restart');
  manager.control({ taskId: task.taskId, action: 'delete' });
});

test('a site download keeps the page it was started from', t => {
  const cache = folder(t, 'qaqr-source-site-');
  const manager = createArchiveDownloads({ userData: cache, services: {}, getCacheDir: () => cache, controlTransfer: () => {}, transfer: () => {} });
  t.after(() => manager.shutdown());
  const item = Object.assign(new EventEmitter(), { savePath: '', getFilename: () => 'mod.7z', getMimeType: () => 'application/x-7z-compressed', getTotalBytes: () => 3,
    getReceivedBytes: () => 3, isPaused: () => false, setSavePath(value) { this.savePath = value; } });
  const page = 'https://gamebanana.com/mods/123456';
  assert.equal(manager.adoptBrowserDownload({ source: 'gamebanana', gameId: 'endfield', sourceUrl: page, item }), true);
  fs.writeFileSync(item.savePath, '7z');
  item.emit('done', {}, 'completed');
  assert.equal(manager.sourceUrlFor(item.savePath), page);
});

test('installs record the page on every Mod folder from that file; files from elsewhere record nothing', t => {
  const base = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(base, 'qaqr-source-record-'));
  const load = Module._load, override = process.env.QAQR_DATA_DIR;
  const electron = { app: { isPackaged: false, getAppPath: () => root, getPath: () => path.join(root, 'profile') }, ipcMain: { handle() {} }, nativeImage: {} };
  Module._load = function (name, ...rest) { return name === 'electron' ? electron : load.call(this, name, ...rest); };
  process.env.QAQR_DATA_DIR = path.join(root, 'data');
  const store = require('../app/src/main/mods/store.cjs');
  const metadata = require('../app/src/main/mods/metadata.cjs');
  t.after(() => {
    store.close(); Module._load = load;
    if (override === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = override;
    assert.equal(path.dirname(root), base); fs.rmSync(root, { recursive: true, force: true });
  });
  const archive = path.join(root, 'Downloads', 'pack.zip'), page = 'https://arca.live/b/thingzyoa/1';
  const unregister = sourceLinks.registerSourceResolver(file => file === archive ? page : '');
  t.after(unregister);
  const mods = ['A', 'DISABLED_B'].map(name => path.join(root, 'data', 'Mods', 'Char', name));
  metadata.updateMetadata(mods[0], { notes: 'kept' });
  assert.equal(sourceLinks.recordSourceUrl(archive, mods), page);
  assert.equal(metadata.readModMetadataFromDir(mods[0]).sourceUrl, page);
  assert.equal(metadata.readModMetadataFromDir(mods[0]).notes, 'kept');
  const manual = 'https://gamebanana.com/mods/567';
  metadata.updateMetadata(mods[0], { sourceUrl: manual });
  sourceLinks.recordSourceUrl(archive, mods);
  assert.equal(metadata.readModMetadataFromDir(mods[0]).sourceUrl, manual, 'A second install preserves a hand-entered page');
  const other = sourceLinks.registerSourceResolver(file => file === archive ? manual : '');
  assert.equal(sourceLinks.sourceUrlFor(archive), '', 'Conflicting providers do not win by registration order');
  other();
  // Enabling or disabling a Mod keeps its metadata.
  assert.equal(metadata.readModMetadataFromDir(path.join(root, 'data', 'Mods', 'Char', 'B')).sourceUrl, page);
  const local = path.join(root, 'data', 'Mods', 'Char', 'Local');
  assert.equal(sourceLinks.recordSourceUrl(path.join(root, 'Desktop', 'local.zip'), local), '');
  assert.equal(metadata.readModMetadataFromDir(local).sourceUrl, undefined);
  assert.equal(sourceLinks.readSourceUrl({ sourceUrl: page }), page);
  for (const value of ['http://arca.live/1', 'javascript:alert(1)', 'file:///C:/x', 42, undefined]) assert.equal(sourceLinks.readSourceUrl({ sourceUrl: value }), '');
});

test('source links retain only supported public post locations and safe anchors', () => {
  const { publicPage } = sourceLinks;
  for (const page of ['https://gamebanana.com/mods/123', 'https://kemono.cr/patreon/user/13/post/19',
    'https://arca.live/b/thingzyoa/4321', 'https://kekehxl.org/product/fixture/', 'https://www.patreon.com/posts/art-123']) {
    assert.equal(publicPage(page + '?sig=private&token=secret#other'), page);
  }
  for (const page of ['https://www.loverslab.com/topic/123-demo/page/2/#comment-44', 'https://huiyue.org/#page=0123456789abcdef01234567']) {
    assert.equal(publicPage(page), page);
  }
  for (const value of ['https://user:password@gamebanana.com/mods/42', 'https://mega.nz/folder/AbcdEF12#private',
    'https://drive.google.com/file/d/secret', 'https://pan.baidu.com/s/id?pwd=secret', 'https://gamebanana.com/dl/1',
    'https://gamebanana.com/mods/games/42', 'https://arca.live/b/forum?category=private', 'https://gamebanana.com.evil/mods/42',
    'https://kemono.cr/data/secret.zip', 'https://file.pawchive.pw/data/test.zip', 'https://huiyue.org/#key=private']) {
    assert.equal(sourceLinks.readSourceUrl({ sourceUrl: value }), '');
  }
  assert.equal(publicPage('https://gamebanana.com/mods/123', 'arca'), '');
});

test('MEGA keeps a verified post with a completed task and its nested batch paths, without leaking the share', async t => {
  const { createMegaTaskManager } = require('../app/src/main/market/mega/task-manager.cjs');
  const { createPostLinks } = require('../app/src/main/market/post-links.cjs');
  const { createReinstall } = require('../app/src/main/market/reinstall.cjs');
  const { PassThrough } = require('node:stream');
  const root = folder(t, 'qaqr-source-mega-'), posts = createPostLinks(), children = [], events = [];
  const link = 'https://mega.nz/folder/AbcdEF12#' + 'a'.repeat(22);
  const page = 'https://pawchive.pw/patreon/user/10/post/12';
  const post = { url: page, title: 'Demo', content: '<a href="' + link + '">file</a> ' + link + ' https://pan.quark.cn/s/private',
    megaLinks: [{ url: link, type: 'folder', id: 'AbcdEF12' }], links: [{ url: link }],
    attachments: [{ path: 'https://arca.live/a.zip?signature=secret', url: 'https://arca.live/a.zip?signature=secret', name: 'a.zip' }] };
  const shown = posts.response('pawchive', { post }).post;
  assert.doesNotMatch(JSON.stringify(shown), /mega\.nz|AbcdEF12|secret|quark\.cn\/|a{22}/);
  const options = { userData: root, getCacheDir: () => root, executable: __filename, resolvePostLink: posts.resolve,
    onProgress: task => events.push(task),
    spawn: () => {
      const child = Object.assign(new EventEmitter(), { stdin: new PassThrough(), stdout: new PassThrough(), stderr: new PassThrough() });
      children.push(child);
      process.nextTick(() => child.emit('spawn'));
      return child;
    } };
  const manager = createMegaTaskManager(options);
  const request = { links: [{ token: shown.megaLinks[0].token }], sourceUrl: 'https://gamebanana.com/mods/999' };
  const { tasks: [task] } = await manager.download(request);
  await tick();
  const pack = path.join(task.archivePath, 'pack'), nested = path.join(pack, 'nested', 'mod.ini');
  fs.mkdirSync(path.dirname(nested), { recursive: true });
  fs.writeFileSync(nested, 'fixture');
  assert.equal(manager.sourceUrlFor(nested), '');
  const another = posts.response('pawchive', { post: { ...post, url: page + '3' } }).post;
  const { tasks: [second] } = await manager.download({ links: another.megaLinks });
  assert.notEqual(second.taskId, task.taskId, 'the same link on a different post stays distinct');
  await tick();
  for (const child of children) {
    child.stdout.write('{"status":"completed","percent":100}\n');
    child.emit('close');
  }
  assert.doesNotMatch(JSON.stringify([manager.list(), events]), /sourceUrl|mega\.nz|AbcdEF12|a{22}|pawchive\.pw/);
  manager.shutdown();
  const restored = createMegaTaskManager(options);
  restored.shutdown();
  const reinstall = createReinstall({ mega: () => restored, loaderIds: () => ['efmr', 'eff'] });
  for (const loader of ['efmr', 'eff']) {
    assert.deepEqual(reinstall.sourcePaths({ provider: 'mega', taskId: task.taskId, loader }), { paths: [pack], loader });
  }
  for (const file of [task.archivePath, pack, nested]) assert.equal(restored.sourceUrlFor(file), page);
  assert.equal(restored.sourceUrlFor(second.archivePath), page + '3');
  const sibling = task.archivePath + '-copy';
  fs.mkdirSync(sibling);
  assert.equal(restored.sourceUrlFor(sibling), '');
  assert.equal(restored.sourceUrlFor(path.join(pack, 'missing.zip')), '');
  await assert.rejects(manager.download({ links: [{ token: 'expired' }] }));
});

test('an old market cache pairs only an exact, unique archive and never treats a download URL as its page', t => {
  const { createCacheSources, getMarketDownloadResumePath } = require('../app/src/main/market/cache-sources.cjs');
  const previous = process.env.QAQR_DATA_DIR;
  const store = require('../app/src/main/mods/store.cjs');
  t.after(() => { store.close(); if (previous === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = previous; });
  const root = folder(t, 'qaqr-source-cache-'), cache = path.join(root, 'downloads');
  process.env.QAQR_DATA_DIR = path.join(root, 'data');
  fs.mkdirSync(cache);
  const catalog = path.join(root, 'mod-market-cache.json');
  const mod = { id: '17', fileName: 'Mod.zip', sourceUrl: 'https://gamebanana.com/mods/42', downloadUrl: 'https://mega.nz/file/AbcdEF12#private' };
  const file = getMarketDownloadResumePath(cache, mod.fileName, { modId: mod.id });
  fs.writeFileSync(file, 'file');
  const plain = path.join(cache, mod.fileName), sibling = path.join(root, path.basename(file));
  fs.writeFileSync(plain, 'file');
  fs.writeFileSync(sibling, 'file');
  const options = { cacheDir: () => cache, catalogPath: () => catalog, gameId: () => 'endfield' };
  const sources = createCacheSources(options);
  fs.writeFileSync(catalog, JSON.stringify({ mods: [mod] }));
  assert.equal(sources.sourceUrlFor(file), mod.sourceUrl);
  for (const path of [plain, sibling]) assert.equal(sources.sourceUrlFor(path), '');
  for (const cacheData of [{ mods: [mod, { ...mod, sourceUrl: 'https://gamebanana.com/mods/44' }] },
    { mods: [{ ...mod, sourceUrl: null }] }, { mods: [mod], authScope: 'token:fixture' },
    { mods: [mod], marketAccess: { controlled: true, allowed: false } }]) {
    fs.writeFileSync(catalog, JSON.stringify(cacheData));
    assert.equal(sources.sourceUrlFor(file), '');
  }
  fs.unlinkSync(catalog);
  sources.remember(file, { ...mod, sourceUrl: mod.sourceUrl + '?ticket=private' });
  assert.equal(createCacheSources(options).sourceUrlFor(file), mod.sourceUrl);
  assert.doesNotMatch(JSON.stringify(store.sql('SELECT * FROM preferences').all()), /ticket|private|mega\.nz/);
  fs.writeFileSync(file, 'replacement');
  assert.equal(sources.sourceUrlFor(file), '');
});

test('an attachment click follows a rotated signature only for one matching resource on the same origin', async t => {
  const { createPostLinks } = require('../app/src/main/market/post-links.cjs');
  const root = folder(t, 'qaqr-source-rotation-');
  const source = 'loverslab', page = 'https://www.loverslab.com/topic/123-demo/#comment-42';
  const attachment = (id, ticket, host = 'www.loverslab.com') => {
    const url = 'https://' + host + '/applications/core/interface/file/attachment.php?id=' + id + '&signature=' + ticket;
    return { path: url, url, name: 'mod.zip' };
  };
  const post = { id: '42', url: page, service: source, gameId: 'demo', user: '5', attachments: [attachment(7, 'first'), attachment(8, 'second')] };
  const links = createPostLinks();
  const shown = links.response(source, { post }).post;
  const filePath = shown.attachments[0].path;
  assert.notEqual(filePath, shown.attachments[1].path, 'different id on the same endpoint');
  assert.doesNotMatch(JSON.stringify(shown), /signature|first|second/);
  const transferred = [];
  const manager = createArchiveDownloads({ userData: root, services: { [source]: { getPost: async () => ({ post }) } },
    transfer: async task => {
      transferred.push(task.download.url);
      const file = path.join(root, 'mod.zip');
      fs.writeFileSync(file, 'archive');
      return file;
    } });
  t.after(() => manager.shutdown());
  const click = () => manager.download({ source, post: shown, filePath });
  post.attachments = [attachment(8, 'rotated'), attachment(7, 'different', 'files.loverslab.com')];
  await assert.rejects(click());
  post.attachments = [attachment(7, 'one'), attachment(7, 'two')];
  const ambiguous = links.response(source, { post }).post.attachments[0].path;
  await assert.rejects(click(), { code: 'AMBIGUOUS_ATTACHMENT' });
  post.attachments = [attachment(8, 'rotated'), attachment(7, 'replacement')];
  await assert.rejects(manager.download({ source, post: shown, filePath: ambiguous }), { code: 'AMBIGUOUS_ATTACHMENT' });
  const { task } = await click();
  await tick();
  assert.deepEqual(transferred, [attachment(7, 'replacement').url]);
  post.attachments = [attachment(7, 'third')];
  assert.equal((await click()).task.taskId, task.taskId);
  assert.equal(transferred.length, 1);
  const completed = manager.list().tasks[0];
  assert.equal(manager.sourceUrlFor(completed.archivePath), page);
  assert.doesNotMatch(JSON.stringify(completed), /signature|replacement|sourceUrl|attachmentKey/);
  fs.writeFileSync(completed.archivePath, 'unrelated contents');
  assert.equal(manager.sourceUrlFor(completed.archivePath), '');
});

test('multiple old task records for one file are ambiguous even if the basename is identical', t => {
  const root = folder(t, 'qaqr-source-duplicate-');
  const archivePath = path.join(root, 'same.zip');
  fs.writeFileSync(archivePath, 'zip');
  const tasks = [12, 34].map(n => ({
    taskId: 'attachment:' + n, source: 'gamebanana', sourceUrl: 'https://gamebanana.com/mods/' + n,
    download: { url: 'https://gamebanana.com/dl/' + n }, status: 'completed', name: 'same.zip', archivePath
  }));
  fs.writeFileSync(path.join(root, 'attachment-downloads.json'), JSON.stringify(tasks));
  const manager = createArchiveDownloads({ userData: root });
  assert.equal(manager.sourceUrlFor(archivePath), '');
  manager.shutdown();
});

test('public links stay clickable, private links open only through the original site session or post', async t => {
  const { createPostLinks } = require('../app/src/main/market/post-links.cjs');
  const { createSiteSessions } = require('../app/src/main/market/sites/sessions.cjs');
  const { huiPost } = require('../app/src/main/market/sites/content.cjs');
  const registry = createPostLinks(), gameId = 'endfield', source = 'huiyue';
  const ordinary = 'https://example.org/instructions?lang=en';
  const shares = ['https://pan.baidu.com/s/hidden?pwd=secret', 'https://pan.quark.cn/s/hidden', 'https://drive.google.com/file/d/hidden/view'];
  const post = huiPost({ id: 'a'.repeat(24), title: 'demo', resource_versions: [{
    downloads: [ordinary, ...shares].map(url => ({ url, label: 'Example', code: 'unlisted-code' }))
  }] }, gameId);
  const shown = registry.response(source, { post }).post;
  assert.equal(shown.hasShareCode, true);
  assert.equal(shown.url, 'https://huiyue.org/#page=' + 'a'.repeat(24));
  assert.equal(shown.links[0].url, ordinary);
  assert.ok(shown.content.includes(ordinary));
  assert.doesNotMatch(JSON.stringify(shown), /hidden|secret|unlisted-code/);
  assert.equal(shown.privateLinks.length, shares.length);
  const opened = [], downloads = [];
  class BrowserView {
    setBounds() {}
    webContents = Object.assign(new EventEmitter(), {
      setUserAgent() {}, setWindowOpenHandler() {}, isDestroyed: () => false, destroy() {},
      getURL: () => opened.at(-1), loadURL: async url => { opened.push(url); }
    });
  }
  const app = Object.assign(new EventEmitter(), { whenReady: async () => {} });
  const partition = Object.assign(new EventEmitter(), {
    setUserAgent() {}, getUserAgent: () => 'Chrome/120.0.0.1', setPermissionRequestHandler() {}, setPermissionCheckHandler() {},
    cookies: Object.assign(new EventEmitter(), { get: async () => [] })
  });
  const sessions = createSiteSessions({ app, BrowserView, userData: folder(t, 'qaqr-source-external-'),
    session: { fromPartition: () => partition }, resolvePostLink: registry.resolveExternal,
    onDownload: data => { downloads.push(data.sourceUrl); return true; } });
  let attached;
  const owner = { isDestroyed: () => false, getContentSize: () => [100, 100], webContents: { getZoomFactor: () => 1 },
    getBrowserViews: () => [], addBrowserView: view => { attached = view; }, removeBrowserView() {} };
  const open = (url, game = gameId) => sessions.open({ source, gameId: game, url, token: 'view', bounds: { x: 0, y: 0, width: 80, height: 80 } }, owner);
  const first = shown.privateLinks[0].token;
  await assert.rejects(open(first), 'a handle alone does not grant access');
  sessions.rememberLinks(source, gameId, [ordinary, ...shares]);
  await assert.rejects(open(first, 'zzz'));
  await open(shown.url);
  await open(ordinary);
  for (const link of shown.privateLinks) await open(link.token);
  assert.deepEqual(opened, [post.url, ordinary, ...shares]);
  partition.emit('will-download', { preventDefault: assert.fail }, { getFilename: () => 'a.zip' }, attached.webContents);
  assert.deepEqual(downloads, [post.url]);
  app.emit('before-quit');
  const external = registry.response('kemono', { post: {
    url: 'https://kemono.cr/patreon/user/13/post/19', content: '<a href="' + shares[1] + '">Download</a>'
  } }).post;
  assert.equal(external.privateLinks[0].original, true);
  assert.doesNotMatch(JSON.stringify(external), /hidden/);
});
