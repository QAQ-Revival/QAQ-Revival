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
  // Enabling or disabling a Mod keeps its metadata.
  assert.equal(metadata.readModMetadataFromDir(path.join(root, 'data', 'Mods', 'Char', 'B')).sourceUrl, page);
  const local = path.join(root, 'data', 'Mods', 'Char', 'Local');
  assert.equal(sourceLinks.recordSourceUrl(path.join(root, 'Desktop', 'local.zip'), local), '');
  assert.equal(metadata.readModMetadataFromDir(local).sourceUrl, undefined);
  assert.equal(sourceLinks.readSourceUrl({ sourceUrl: page }), page);
  for (const value of ['http://arca.live/1', 'javascript:alert(1)', 'file:///C:/x', 42, undefined]) assert.equal(sourceLinks.readSourceUrl({ sourceUrl: value }), '');
});
