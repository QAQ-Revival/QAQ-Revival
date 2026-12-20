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
const { execute, SWITCH, prepareWorker, SCRIPTS } = require('../app/src/main/runtime/software-update/worker.cjs');
const { API_URL, createSoftwareUpdates } = require('../app/src/main/runtime/software-updates.cjs');
const receipt = require('../app/src/main/runtime/software-update/receipt.cjs');
const { deploymentReceipt } = require('../tools/software-update-receipt.cjs');
const { PACKAGE, installedFiles } = require('../app/src/main/runtime/software-update/payload.cjs');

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
  for (const name of SCRIPTS) files['resources/app/out/main/runtime/software-update/' + name] = 'mock script ' + name;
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
  await prepareWorker(root, first, 0, (await installedFiles(root, first.from)).files);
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
test('the installer rechecks the stable tag and verifies the archive when the API is rate limited', async t => {
  const { root } = await fixture(t);
  const mock = mockRelease();
  const fetch = async (url, options) => {
    if (url === API_URL) return new Response(null, { status: 429 });
    if (url === REPO + 'latest') return Response.redirect(mock.release.html_url);
    if (options.method === 'HEAD') return new Response(null, {headers:{'content-length':String(mock.files.get(url).length)}});
    return mock.fetch(url,options);
  };
  const installer = createInstaller({root, version:'1.0.0', api:API_URL, fetch, publish(){},
    extract: async (_exe, _rar, source) => portable(source, '1.1.0')});
  const current = {updateAvailable:true,release:{version:'1.1.0'}};
  await installer.action({action:'download',version:'1.1.0'}, current);
  assert.equal(installer.state().phase,'ready');
  await installer.action({action:'cancel'}, current);
  const rar = mock.release.assets[0];
  mock.files.set(rar.browser_download_url, Buffer.alloc(rar.size));
  await installer.action({action:'download',version:'1.1.0'}, current);
  assert.equal(installer.state().error.code,'checksum');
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
const component = 'local-components/efmr/efmr.dll';
const presetCode = 'resources/app/out/main/presets/service.cjs';
async function mixed(t, realProtection = false) {
  if (!realProtection || process.platform !== 'win32') {
    const sealed = new Map();
    t.mock.method(receipt, 'protect', async (value, open) => {
      if (open) return sealed.get(value);
      const token = sha('protected fixture ' + value);
      sealed.set(token, value);
      return token;
    });
  }
  const f = await fixture(t), { folder, root } = f;
  const build = path.join(folder, 'reviewed'), baseSha256 = await digest(root, RELEASE);
  await portable(build, '1.0.1', { [component]: 'local DLL', [presetCode]: 'project code' });
  for (const name of [PACKAGE, EXE, main, component, presetCode]) put(root, name, content(build, name));
  const options = { build, root, baseSha256 };
  return { ...f, build, options };
}
test('mixed deployment uses a pinned independent build and a separate receipt, preserving the release manifest', async t => {
  const { options, build, root, check } = await mixed(t, true);
  const original = content(root, RELEASE);
  await assert.rejects(deploymentReceipt({ ...options, build: root }), { code: 'unsafePath' });
  await assert.rejects(deploymentReceipt({ ...options, baseSha256: '0'.repeat(64) }), { code: 'checksum' });
  for (const name of ['resources/app/out/main/presets/personal.json', 'local-components/user-note/file.bin']) {
    put(root, name, 'mine'); put(build, name, 'mine');
  }
  const preview = await deploymentReceipt(options);
  assert.equal(preview.written, false);
  assert.equal(exists(root, receipt.RECEIPT), false);
  assert.deepEqual(preview.components, ['efmr']);
  assert.equal(preview.verified, 5);
  assert.equal(receipt.eligible(presetCode, new Map()), true);
  for (const name of receipt.DIRECTX) assert.equal(receipt.eligible(name, new Map()), true);
  assert.equal(receipt.eligible('resources/app/out/main/presets/mine.json', new Map()), false);
  assert.ok((await deploymentReceipt({ ...options, write: true })).written);
  const { local } = await installedFiles(root, '1.0.1');
  assert.equal(local.overlay.size, 5);
  assert.equal(content(root, RELEASE), original);
  assert.equal(exists(root, INSTALLED), false);
  check();
});
test('mixed preview requires explicit confirmation, backs up actual bytes, restores the receipt and supports later upgrades', async t => {
  const { options, root, check, stage } = await mixed(t);
  await deploymentReceipt({ ...options, write: true });
  const original = content(root, RELEASE), proof = content(root, receipt.RECEIPT);
  const current = { updateAvailable: true, release: { version: '1.1.0' } };
  let job;
  const service = createInstaller({ root, version: '1.0.1', api: API_URL, fetch: mockRelease().fetch, publish() {},
    extract: async (_exe, _rar, source) => portable(source, '1.1.0', { [component]: 'official DLL' }),
    launch: (_root, scheduled) => { job = scheduled; } });
  const run = (action, version = '1.1.0') => service.action({ action, version }, current);
  await run('download');
  const { review, summary } = service.state();
  assert.equal(summary.local.original, '1.0.0');
  assert.equal(summary.local.appFiles, 4);
  assert.equal(summary.local.componentFiles, 1);
  assert.ok(summary.local.backupFiles > summary.changed);
  await run('install');
  assert.equal(service.state().error.code, 'previewChanged');
  await run('confirmLocal', { version: '1.1.0', review: 'incorrect' });
  assert.equal(service.state().phase, 'ready');
  await run('confirmLocal', { version: '1.1.0', review });
  assert.equal(service.state().phase, 'queued');
  assert.equal(job, undefined);
  service.onQuit();
  await begin(root, job);
  const backup = path.join(slotPath(root, job), 'backup');
  for (const name of [component, main, EXE, PACKAGE, presetCode, 'ffmpeg.dll', RELEASE, receipt.RECEIPT])
    assert.equal(content(backup, name), content(root, name));
  await apply(root, job);
  confirm(root, job);
  assert.equal(content(root, component), 'official DLL');
  assert.equal(exists(root, receipt.RECEIPT), false);
  assert.equal(exists(root, presetCode), false);
  const next = (await stage(job.to, '1.2.0')).job;
  assert.equal((await dryRun(root, next)).summary.local, undefined);
  await begin(root, next); await apply(root, next); confirm(root, next);
  await restore(root, next.slot);
  await restore(root, job.slot);
  assert.equal(content(root, RELEASE), original);
  assert.equal(content(root, receipt.RECEIPT), proof);
  assert.equal(content(root, component), 'local DLL');
  assert.equal(content(root, main), '1.0.1');
  assert.equal(content(root, presetCode), 'project code');
  const again = (await stage('1.0.1')).job;
  assert.ok((await dryRun(root, again)).summary.local);
  check();
});
test('a changed extractor or helper cannot run after deployment verification', async t => {
  const { options, root, check } = await mixed(t);
  await deploymentReceipt({ ...options, write: true });
  let extracted = false, launched = false;
  const current = { updateAvailable: true, release: { version: '1.1.0' } };
  const service = createInstaller({ root, version: '1.0.1', api: API_URL, fetch: mockRelease().fetch, publish() {},
    extract: async (_exe, _rar, source) => { extracted = true; await portable(source, '1.1.0'); },
    launch: () => { launched = true; } });
  put(root, 'resources/UnRAR.exe', 'modified extractor');
  await service.action({ action: 'download', version: '1.1.0' }, current);
  assert.equal(service.state().error.code, 'modifiedFile');
  assert.equal(extracted, false);
  put(root, 'resources/UnRAR.exe', 'fixture');
  await service.action({ action: 'download', version: '1.1.0' }, current);
  const script = 'resources/app/out/main/runtime/software-update/worker.cjs';
  put(root, script, 'modified after preview');
  await service.action({ action: 'confirmLocal', version: { version: '1.1.0', review: service.state().review } }, current);
  assert.equal(service.state().error.code, 'modifiedFile');
  service.onQuit();
  assert.equal(launched, false);
  assert.equal(content(root, script), 'modified after preview');
  check();
});
test('mixed launch failure restores the local application, component and deployment credential', async t => {
  const { root, options, stage, check } = await mixed(t);
  await deploymentReceipt({ ...options, write: true });
  const credential = content(root, receipt.RECEIPT);
  const { job } = await stage('1.0.1');
  job.review = (await dryRun(root, job)).review;
  await execute(root, job, 'install', offline);
  assert.equal(readState(root).result.status, 'rolledBack');
  assert.equal(content(root, receipt.RECEIPT), credential);
  assert.equal(content(root, component), 'local DLL');
  assert.equal(content(root, main), '1.0.1');
  assert.equal(await digest(root, RELEASE), options.baseSha256);
  check();
});
test('forged receipts, changed release inventories, foreign targets and changes after review cannot authorize a mixed upgrade', async t => {
  const { root, options, stage, check } = await mixed(t);
  await deploymentReceipt({ ...options, write: true });
  const proof = content(root, receipt.RECEIPT), forged = JSON.parse(proof);
  const { job } = await stage('1.0.1', '1.1.0', { [component]: 'new DLL', [fresh]: 'next' });
  forged.data.files.push({ name: fresh, size: 4, sha256: sha('mine') });
  put(root, receipt.RECEIPT, JSON.stringify(forged));
  await assert.rejects(dryRun(root, job), { code: 'receiptInvalid' });
  put(root, receipt.RECEIPT, proof);
  const original = content(root, RELEASE);
  put(root, RELEASE, original + '\n');
  await assert.rejects(dryRun(root, job), { code: 'receiptInvalid' });
  put(root, RELEASE, original);
  put(root, fresh, 'mine');
  await assert.rejects(dryRun(root, job), { code: 'unknownFile' });
  assert.equal(content(root, fresh), 'mine');
  fs.unlinkSync(path.join(root, fresh));
  put(root, component, 'personal');
  await assert.rejects(dryRun(root, job), { code: 'modifiedFile' });
  put(root, component, 'local DLL');
  job.review = (await dryRun(root, job)).review;
  put(root, oldFile, 'edited after preview');
  await assert.rejects(begin(root, job), { code: 'previewChanged' });
  assert.equal(content(root, oldFile), 'edited after preview');
  assert.equal(content(root, main), '1.0.1');
  assert.equal(readState(root).pending, undefined);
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
