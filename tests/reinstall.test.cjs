const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createArchiveDownloads } = require('../app/src/main/market/archive-downloads.cjs');
const { createReinstall } = require('../app/src/main/market/reinstall.cjs');

function folder(t, prefix) {
  const base = fs.realpathSync(os.tmpdir()), dir = fs.mkdtempSync(path.join(base, prefix));
  t.after(() => { assert.equal(path.dirname(dir), base); fs.rmSync(dir, { recursive: true, force: true }); });
  return dir;
}
const tick = () => new Promise(resolve => setImmediate(resolve));

function setup(t, { archive = null, mega = null } = {}) {
  const cache = folder(t, 'qaqr-reinstall-');
  const removed = [];
  const managers = {
    archive: archive || { importPaths: () => { throw Error('none'); }, referencedPaths: () => [] },
    mega: mega || { importPaths: () => { throw Error('none'); }, referencedPaths: () => [] }
  };
  const reinstall = createReinstall({
    archive: () => managers.archive,
    mega: () => managers.mega,
    cacheDir: () => cache,
    loaderIds: gameId => gameId === 'endfield' ? ['efmr', 'efmi', 'eff'] : ['gimi'],
    removePath: async file => { removed.push(file); fs.rmSync(file); }
  });
  return { cache, reinstall, removed, managers };
}

test('a market archive installs again from the download folder, to any loader of the game', t => {
  const { cache, reinstall } = setup(t);
  const archive = path.join(cache, '0123456789abcdef-Mod.7z');
  fs.writeFileSync(archive, '7z');
  assert.deepEqual(reinstall.sourcePaths({ archivePath: archive, gameId: 'endfield' }), { paths: [archive], loader: '' });
  assert.deepEqual(reinstall.sourcePaths({ provider: 'market', archivePath: archive, gameId: 'endfield', loader: 'eff' }), { paths: [archive], loader: 'eff' });
  assert.throws(() => reinstall.sourcePaths({ archivePath: archive, gameId: 'genshin', loader: 'eff' }), /没有这个加载器/, 'A loader of another game is refused');
  assert.throws(() => reinstall.sourcePaths({ archivePath: archive, gameId: 'endfield', loader: 'EFF' }));
});

test('only an existing archive directly in the download folder counts as a market download', t => {
  const { cache, reinstall } = setup(t);
  const outside = folder(t, 'qaqr-reinstall-outside-');
  const nested = path.join(cache, 'sites', 'x', 'Mod.zip');
  fs.mkdirSync(path.dirname(nested), { recursive: true });
  fs.writeFileSync(nested, 'zip');
  fs.writeFileSync(path.join(outside, 'Mod.zip'), 'zip');
  fs.writeFileSync(path.join(cache, 'notes.txt'), 'txt');
  fs.mkdirSync(path.join(cache, 'folder.zip'));
  for (const [archivePath, message] of [
    [path.join(outside, 'Mod.zip'), /不在下载目录/],
    [nested, /不在下载目录/],
    [path.join(cache, 'notes.txt'), /不在下载目录/],
    [path.join(cache, '..', path.basename(outside), 'Mod.zip'), /不在下载目录/],
    [path.join(cache, 'gone.zip'), /已不在/],
    [path.join(cache, 'folder.zip'), /已不在/],
    ['Mod.zip', /已不在/],
    ['', /已不在/]
  ]) assert.throws(() => reinstall.sourcePaths({ archivePath, gameId: 'endfield' }), message, String(archivePath));
});

test('stored downloads are installed again through their own manager, which checks the task and its file', async t => {
  const userData = folder(t, 'qaqr-reinstall-archive-'), runs = [];
  const post = { id: '9', user: '2', service: 'patreon', gameId: 'endfield', url: 'https://pawchive.pw/patreon/user/2/post/9', file: null,
    attachments: [{ name: 'mod.zip', path: '/aa/mod.zip', url: 'https://file.pawchive.pw/data/aa/mod.zip?f=mod.zip' }] };
  const archive = createArchiveDownloads({ userData, services: { pawchive: { getPost: async () => ({ post }) } }, controlTransfer: () => {},
    transfer: task => new Promise(resolve => runs.push({ task, resolve })) });
  t.after(() => archive.shutdown());
  const megaCalls = [];
  const { reinstall } = setup(t, { archive, mega: { importPaths: payload => { megaCalls.push(payload); return { paths: ['C:\\MEGA\\id'] }; }, referencedPaths: () => [] } });
  const { task } = await archive.download({ source: 'pawchive', post: { id: '9', user: '2', service: 'patreon' }, filePath: '/aa/mod.zip', loader: 'eff' });
  await tick();
  assert.throws(() => reinstall.sourcePaths({ provider: 'archive', taskId: task.taskId, gameId: 'endfield' }), /下载完成/, 'Not finished yet');
  const file = path.join(userData, 'mod.zip');
  fs.writeFileSync(file, 'zip');
  runs[0].resolve(file);
  await tick();
  // The same file installs again as often as asked, to the loader picked now.
  for (const loader of ['', 'efmi', 'eff']) assert.deepEqual(reinstall.sourcePaths({ provider: 'archive', taskId: task.taskId, gameId: 'endfield', loader }), { paths: [file], loader });
  fs.rmSync(file);
  assert.throws(() => reinstall.sourcePaths({ provider: 'archive', taskId: task.taskId, gameId: 'endfield' }), /已被移动或删除/, 'A cleaned file');
  assert.deepEqual(reinstall.sourcePaths({ provider: 'mega', taskId: 'mega:1', gameId: 'endfield', loader: 'efmr' }), { paths: ['C:\\MEGA\\id'], loader: 'efmr' });
  assert.deepEqual(megaCalls, [{ taskId: 'mega:1' }]);
  // The archive path a renderer sends is never used for a stored download.
  assert.throws(() => reinstall.sourcePaths({ provider: 'archive', taskId: 'attachment:missing', archivePath: file, gameId: 'endfield' }));
});

test('deleting a market task with files removes its archive unless a stored download names the same file', async t => {
  const referenced = [];
  const { cache, reinstall, removed, managers } = setup(t);
  managers.archive.referencedPaths = () => referenced;
  const shared = path.join(cache, 'aaaa-Shared.zip'), own = path.join(cache, 'bbbb-Own.zip');
  fs.writeFileSync(shared, 'zip');
  fs.writeFileSync(own, 'zip');
  referenced.push(shared.toUpperCase());
  assert.deepEqual(await reinstall.removeMarketArchive({ archivePath: shared }), { removed: false });
  assert.deepEqual(await reinstall.removeMarketArchive({ archivePath: own }), { removed: true });
  assert.deepEqual(await reinstall.removeMarketArchive({ archivePath: own }), { removed: false }, 'Already gone');
  assert.deepEqual(await reinstall.removeMarketArchive({ archivePath: path.join(os.tmpdir(), 'elsewhere.zip') }), { removed: false });
  assert.deepEqual(removed, [own]);
  assert.equal(fs.existsSync(shared), true);
});
