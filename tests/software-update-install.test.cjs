'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const { pathToFileURL } = require('node:url');
const { createHash } = require('node:crypto');
const { spawnSync } = require('node:child_process');
const { inventory } = require('../tools/package-files.cjs');
const { releaseNames } = require('../tools/package-release.cjs');
const { RELEASE, INSTALLED, EXE, checkName, digest } = require('../app/src/main/runtime/software-update/payload.cjs');
const { HOME, newSlot, slotPath, readState, begin, apply, confirm, restore, dryRun, retire } = require('../app/src/main/runtime/software-update/transaction.cjs');
const { REPO, portableAssets, prepareDownload, checkListing, unpack } = require('../app/src/main/runtime/software-update/download.cjs');
const { createInstaller } = require('../app/src/main/runtime/software-update/service.cjs');
const { execute, SWITCH, prepareWorker } = require('../app/src/main/runtime/software-update/worker.cjs');
const { API_URL, createSoftwareUpdates } = require('../app/src/main/runtime/software-updates.cjs');

const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const content = (dir, name) => fs.readFileSync(path.join(dir, name), 'utf8');
const exists = (dir, name) => fs.existsSync(path.join(dir, name));
function put(dir, name, bytes) {
  fs.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
  fs.writeFileSync(path.join(dir, name), bytes);
}
const main = 'resources/app/out/main/index.js', oldFile = 'resources/app/out/main/orphan.cjs';
const fresh = 'resources/app/out/main/new.cjs';
async function portable(dir, version, extras = {}) {
  const files = {
    [EXE]: 'mock executable ' + version, [main]: version, 'resources/UnRAR.exe': 'fixture',
    'resources/app/out/renderer/index.html': 'renderer', 'resources/app/out/preload/index.js': 'bridge',
    'ffmpeg.dll': 'ffmpeg', 'icudtl.dat': 'icu', 'snapshot_blob.bin': 'blob', 'v8_context_snapshot.bin': 'v8',
    'resources/app/package.json': JSON.stringify({ productName: 'QAQ-Revival', version, main: './out/main/index.js' }),
    ...extras
  };
  for (const [name, value] of Object.entries(files)) put(dir, name, value);
  put(dir, RELEASE, JSON.stringify({ product: 'QAQ-Revival', version, architecture: 'x64', files: await inventory(dir) }));
}
async function fixture(t) {
  const base = fs.realpathSync(os.tmpdir()), folder = fs.mkdtempSync(path.join(base, 'qaqr-updater-'));
  t.after(() => {
    assert.equal(path.dirname(fs.realpathSync(folder)), base);
    fs.rmSync(folder, { recursive: true, force: true });
  });
  const root = path.join(folder, 'portable');
  await portable(root, '1.0.0', { [oldFile]: 'retired', 'resources/app/out/edited.js': 'original' });
  const personal = ['data/save', 'QAQM_DownloadCache/archive.rar', 'user-data/config.json', 'saves/1',
    'resources/app/out/edited.js', 'resources/app/out/unknown.js', 'r7bb28c52ac.exe'];
  for (const name of personal) put(root, name, 'mine');
  const check = () => { for (const name of personal) assert.equal(content(root, name), 'mine'); };
  async function stage(from = '1.0.0', to = '1.1.0', extras = { [fresh]: 'new' }) {
    const job = newSlot(root, from, to), source = path.join(root, HOME, job.slot, 'payload');
    await portable(source, to, extras);
    job.pin = await digest(source, RELEASE);
    return { job, source };
  }
  return { folder, root, check, stage };
}
const offline = { running: async () => false, launch: async () => {}, started: async () => false };
function frame(root) {
  const senderFrame = { url: pathToFileURL(path.join(root, 'resources/app/out/renderer/index.html')).href };
  return { senderFrame, sender: { mainFrame: senderFrame } };
}
test('preview is read-only, first portable upgrade uses release inventory, then waits for the new UI and remains reversible', async t => {
  const { root, check, stage } = await fixture(t);
  const { job } = await stage();
  const before = await inventory(root);
  assert.deepEqual((await dryRun(root, job)).summary, { added: 1, changed: 3, removed: 1, preserved: 1 });
  assert.deepEqual(await inventory(root), before);
  await begin(root, job);
  await apply(root, job);
  assert.equal(readState(root).pending.phase, 'starting');
  assert.equal(exists(slotPath(root, job), 'payload'), false);
  assert.equal(content(root, INSTALLED), content(root, RELEASE));
  assert.equal(exists(root, oldFile), false);
  assert.equal(content(root, fresh), 'new');
  check();
  const service = createInstaller({ root, version: job.to, publish() {}, argv: [SWITCH + job.slot] });
  service.acknowledge({ ...frame(root), senderFrame: { url: 'https://example.invalid' } });
  assert.ok(readState(root).pending);
  service.acknowledge(frame(root));
  assert.equal(service.state().result.status, 'installed');
  await execute(root, job, 'install', offline);
  assert.equal(content(root, main), job.to);
  put(root, fresh, 'local changes');
  await assert.rejects(restore(root, job.slot), { code: 'collision' });
  assert.equal(content(root, fresh), 'local changes');
  put(root, fresh, 'new');
  assert.ok(await restore(root, job.slot));
  assert.equal(await restore(root, job.slot), false);
  assert.equal(content(root, main), job.from);
  assert.equal(content(root, oldFile), 'retired');
  assert.equal(exists(root, INSTALLED), false);
  assert.equal(exists(root, fresh), false);
  check();
});
test('two consecutive upgrades rotate slots, keep the prior backup, and permit both restores', async t => {
  const { root, stage, check } = await fixture(t);
  const first = (await stage()).job;
  await begin(root, first); await apply(root, first); confirm(root, first);
  const second = (await stage(first.to, '1.2.0')).job;
  await begin(root, second); await apply(root, second); confirm(root, second);
  assert.match(first.slot, /^RollbackSlot-A-/);
  assert.match(second.slot, /^RollbackSlot-B-/);
  assert.equal(readState(root).prior.slot, first.slot);
  await restore(root, second.slot);
  assert.equal(content(root, main), first.to);
  await restore(root, first.slot);
  assert.equal(content(root, main), first.from);
  check();
});
test('retiring the oldest of three successful updates removes only recognized backups and helper files', async t => {
  const { root, stage, check } = await fixture(t);
  const first = (await stage()).job;
  await prepareWorker(root, first);
  await begin(root, first); await apply(root, first); confirm(root, first);
  const old = slotPath(root, first);
  put(old, 'backup/keep.txt', 'mine');
  const second = (await stage(first.to, '1.2.0')).job;
  await begin(root, second); await apply(root, second); confirm(root, second);
  const third = (await stage(second.to, '1.3.0')).job;
  await begin(root, third); await apply(root, third);
  const retired = confirm(root, third);
  await retire(root, retired);
  assert.equal(content(old, 'backup/keep.txt'), 'mine');
  assert.equal(exists(old, 'backup/' + EXE), false);
  assert.equal(exists(old, 'engine'), false);
  assert.equal(readState(root).last.slot, third.slot);
  assert.equal(readState(root).prior.slot, second.slot);
  check();
});
test('a locked file in the middle of installation rolls back files already replaced', async t => {
  const { root, stage, check } = await fixture(t);
  const { job } = await stage();
  const rename = fs.renameSync;
  let failed = false;
  t.mock.method(fs, 'renameSync', (src, dest) => {
    if (dest === path.join(root, main) && !failed) {
      failed = true;
      assert.equal(content(root, EXE), 'mock executable ' + job.to);
      throw Object.assign(Error('locked'), { code: 'EBUSY' });
    }
    rename(src, dest);
  });
  await execute(root, job, 'install', offline);
  assert.equal(failed, true);
  assert.equal(content(root, EXE), 'mock executable ' + job.from);
  assert.equal(content(root, main), job.from);
  assert.equal(readState(root).result.status, 'rolledBack');
  check();
});
test('an interrupted replacement and interrupted undo can resume without touching unrelated files', async t => {
  const { root, stage, check } = await fixture(t);
  const { job, source } = await stage();
  await begin(root, job);
  fs.renameSync(path.join(source, main), path.join(root, main));
  fs.unlinkSync(path.join(root, oldFile));
  const backup = path.join(slotPath(root, job), 'backup');
  fs.renameSync(path.join(backup, main), path.join(root, main));
  await restore(root, job.slot, 'rolledBack');
  assert.equal(content(root, oldFile), 'retired');
  assert.equal(content(root, main), job.from);
  assert.equal(readState(root).result.status, 'rolledBack');
  check();
});
test('startup failure rolls back, including when a prior confirmed slot exists', async t => {
  const { root, stage, check } = await fixture(t);
  const first = (await stage()).job;
  await begin(root, first); await apply(root, first); confirm(root, first);
  const job = (await stage(first.to, '1.2.0')).job;
  await execute(root, job, 'install', offline);
  assert.equal(readState(root).result.status, 'rolledBack');
  assert.equal(readState(root).last.slot, first.slot);
  assert.equal(content(root, main), first.to);
  assert.equal(content(root, fresh), 'new');
  check();
});
test('unowned collisions, missing ownership, post-preview changes and tampered payloads stop before installation', async t => {
  const { root, stage, check } = await fixture(t);
  const { job, source } = await stage();
  await dryRun(root, job);
  put(root, fresh, 'mine');
  await assert.rejects(begin(root, job), { code: 'collision' });
  assert.equal(content(root, fresh), 'mine');
  fs.unlinkSync(path.join(root, fresh));
  put(root, main, 'custom');
  await assert.rejects(begin(root, job), { code: 'collision' });
  put(root, main, job.from);
  put(source, main, 'wrong');
  await assert.rejects(begin(root, job), { code: 'checksum' });
  put(source, main, job.to);
  fs.unlinkSync(path.join(root, RELEASE));
  await assert.rejects(begin(root, job), { code: 'noManifest' });
  assert.equal(content(root, main), job.from);
  assert.equal(readState(root).pending, undefined);
  check();
});
test('an overlaid local build is identified before creating a slot or requesting an archive', async t => {
  const { root, check } = await fixture(t);
  const old = JSON.parse(content(root, RELEASE));
  put(root, RELEASE, JSON.stringify({ ...old, version: '0.9.0' }));
  const service = createInstaller({ root, version: '1.0.0', publish() {}, fetch: () => assert.fail('no requests') });
  await service.action({ action: 'download', version: '1.1.0' }, { updateAvailable: true, release: { version: '1.1.0' } });
  assert.equal(service.state().error.code, 'localOverride');
  assert.equal(exists(root, HOME), false);
  assert.equal(exists(root, INSTALLED), false);
  assert.equal(content(root, main), '1.0.0');
  check();
});
test('reject protected paths, aliases, duplicate or linked entries, and destination junctions', async t => {
  for (const name of ['../a', 'resources/app/out/../b', 'C:/test', 'data/save', 'AppData/config.json',
    'QAQM_DownloadCache/mod', 'local-components/aux.txt', 'resources/app/out/file:stream', 'resources/app/out/foo.',
    'resources/app/out/SAVES/test', 'resources/app/out/file~1', 'resources/app/out/config.json', INSTALLED]) {
    assert.throws(() => checkName(name), { code: 'unsafePath' });
  }
  const entry = 'Name: release-manifest.json\nType: File\nSize: 23\n';
  assert.throws(() => checkListing(entry + entry), { code: 'unsafePath' });
  assert.throws(() => checkListing(entry + 'Name: resources\nType: Symbolic link\n'), { code: 'unsafePath' });
  const { root, stage } = await fixture(t);
  const { job } = await stage(undefined, undefined, { 'resources/app/out/junction/x': 'bad' });
  // The sandbox forbids creating reparse points. Model the lstat result of a junction.
  const link = path.join(root, 'resources/app/out/junction'), original = fs.lstatSync;
  t.mock.method(fs, 'lstatSync', (file, options) => file === link ? { isSymbolicLink: () => true } : original(file, options));
  await assert.rejects(dryRun(root, job), { code: 'unsafePath' });
  assert.equal(exists(root, 'resources/app/out/junction'), false);
});
function mockRelease(bytes = Buffer.from('simulated archive')) {
  const names = releaseNames('1.1.0'), files = new Map();
  const release = { tag_name: names.tag, html_url: REPO + 'tag/' + names.tag, assets: [] };
  for (const [name, data] of [[names.archive, bytes], [names.archive + '.sha256', Buffer.from(sha(bytes) + '  ' + names.archive + '\n')]]) {
    const url = REPO + 'download/' + names.tag + '/' + name;
    files.set(url, data);
    release.assets.push({ name, size: data.length, browser_download_url: url, digest: 'sha256:' + sha(data) });
  }
  const fetch = async (url, options) => {
    assert.equal(options.credentials, 'omit');
    if (url === API_URL) return Response.json(release);
    assert.ok(files.has(url));
    assert.equal(options.redirect, 'manual');
    return new Response(files.get(url));
  };
  return { files, release, fetch };
}
test('a corrupted cached release cannot expose a link or installer and is left untouched', async t => {
  const { folder } = await fixture(t);
  const data = JSON.stringify({ enabled: true, intervalDays: 1, release: {
    url: 'https://github.com/another/repository/releases/tag/v1.1.0', version: '1.1.0', portable: true
  } });
  put(folder, 'software-updates.json', data);
  const service = createSoftwareUpdates({ userData: folder, version: '1.0.0' });
  assert.equal(service.getState().release, null);
  assert.equal(service.getState().updateAvailable, false);
  assert.equal(content(folder, 'software-updates.json'), data);
});
test('reject missing checksums, wrong sources, corrupt archives and redirects before unpacking', async t => {
  const { release, files, fetch } = mockRelease();
  assert.equal(portableAssets({ ...release, assets: release.assets.slice(0, 1) }), null);
  const wrong = structuredClone(release);
  wrong.assets[0].browser_download_url = 'https://example.invalid/x';
  assert.equal(portableAssets(wrong), null);
  const { folder, root } = await fixture(t);
  const assets = portableAssets(release);
  files.set(assets.archive.url, Buffer.alloc(assets.archive.size));
  const params = { root, directory: folder, assets, signal: new AbortController().signal, fetch,
    extract: () => assert.fail('must not unpack invalid data') };
  await assert.rejects(prepareDownload(params), { code: 'checksum' });
  await assert.rejects(prepareDownload({ ...params, fetch: async () => Response.redirect('https://github.com.invalid/asset') }), { code: 'untrusted' });
});
test('download, cancel, preview and queue never launch or close the manager before a normal quit', async t => {
  const { root, check } = await fixture(t);
  const { fetch } = mockRelease();
  const calls = [];
  const current = { updateAvailable: true, release: { version: '1.1.0' } };
  const service = createInstaller({ root, version: '1.0.0', api: API_URL, fetch, publish() {},
    extract: async (_exe, _rar, source) => portable(source, '1.1.0'), launch: (...args) => calls.push(args) });
  const run = action => service.action({ action, version: '1.1.0' }, current);
  const pending = run('download');
  await run('cancel'); await pending;
  assert.equal(service.state().phase, 'idle');
  await run('download');
  assert.equal(service.state().phase, 'ready');
  await run('dryRun');
  await run('install');
  assert.equal(service.state().phase, 'queued');
  assert.equal(calls.length, 0);
  assert.equal(content(root, main), '1.0.0');
  await run('cancel');
  service.onQuit();
  assert.equal(calls.length, 0);
  await run('download'); await run('install'); service.onQuit();
  assert.equal(calls.length, 1);
  assert.equal(calls[0][2], 'install');
  check();
});
const rar = path.resolve(__dirname, '../.cache/release-tools/winrar/Rar.exe');
test('local simulated RAR5 archive round-trips through bundled UnRAR', { skip: !fs.existsSync(rar) }, async t => {
  const { folder } = await fixture(t);
  const src = path.join(folder, 'synthetic'), dest = path.join(folder, 'unpacked'), file = path.join(folder, 'test.rar');
  await portable(src, '1.1.0', { 'resources/app/out/测试.txt': 'test' });
  const packed = spawnSync(rar, ['a', '-ma5', '-m5', '-r', '-idq', file, '.\\*'], { cwd: src, windowsHide: true });
  assert.equal(packed.status, 0);
  await unpack(path.resolve(__dirname, '../runtime-resources/UnRAR.exe'), file, dest, new AbortController().signal);
  assert.deepEqual(await inventory(dest), await inventory(src));
});
