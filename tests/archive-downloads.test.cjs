const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { mediaFile, mergeDetailFiles, allowedFileUrl } = require('../app/src/main/market/archive-media.cjs');
const { createPawchiveService } = require('../app/src/main/market/pawchive.cjs');
const { createArchiveDownloads } = require('../app/src/main/market/archive-downloads.cjs');
const attachment = { name: 'monson-LynaeSkinModToggle.zip', path: '/45/ff/45ffcae94a334e341101cf96c9b55b47d4f5671d7de6e85505f0d5bbde24f1fc.zip' };
test('Pawchive uses the actual file host and preserves the original filename query', () => {
  assert.equal(mediaFile(attachment, 'pawchive').url, 'https://file.pawchive.pw/data' + attachment.path + '?f=monson-LynaeSkinModToggle.zip');
  const file = mediaFile({ ...attachment, name: '中文 模组 & v2.zip' }, 'pawchive');
  assert.equal(new URL(file.url).searchParams.get('f'), '中文 模组 & v2.zip');
  assert.equal(file.isImage, false);
  for (const name of ['photo.PNG', 'photo.avif', 'photo.SVG', 'photo.heic']) assert.equal(mediaFile({ name, path: '/aa/' + name }, 'pawchive').isImage, true);
  for (const url of ['file:///C:/test.zip', 'https://kemono.cr.evil.test/data/a.zip', 'https://user@kemono.cr/data/a.zip', 'http://kemono.cr/data/a.zip']) assert.equal(allowedFileUrl(url, 'kemono'), false);
});
test('Kemono detail metadata enriches raw files with CDN servers without dropping images', async () => {
  const raw = { id: '1', user: '2', service: 'patreon', file: { name: 'cover.png', path: '/aa/cover.png' }, attachments: [attachment] };
  const detail = { post: raw, attachments: [{ ...attachment, server: 'https://n3.kemono.cr' }], previews: [{ ...raw.file, server: 'https://n1.kemono.cr' }] };
  const enriched = mergeDetailFiles(raw, detail);
  assert.equal(mediaFile(enriched.attachments[0], 'kemono').url, 'https://n3.kemono.cr/data' + attachment.path + '?f=' + attachment.name);
  const service = createPawchiveService({ userData: os.tmpdir(), source: 'kemono', fetch: async () => new Response(JSON.stringify(detail), { headers: { 'content-type': 'text/css' } }) });
  const { post } = await service.getPost({ id: '1', user: '2', service: 'patreon' });
  assert.equal(post.images.length, 1);
  assert.equal(new URL(post.images[0].url).hostname, 'n1.kemono.cr');
  assert.equal(new URL(post.attachments[0].url).hostname, 'n3.kemono.cr');
  assert.equal(new URL(mediaFile({ ...attachment, server: 'https://evil.test' }, 'kemono').url).hostname, 'kemono.cr');
});
function fixture(t) {
  const base = fs.realpathSync(os.tmpdir()), userData = fs.mkdtempSync(path.join(base, 'qaq-attachments-'));
  const events = [], runs = [], controls = [], opened = []; let fetches = 0;
  const post = { id: '1', user: '2', service: 'patreon', file: mediaFile({ name: 'cover.png', path: '/aa/cover.png' }, 'pawchive'), attachments: [mediaFile(attachment, 'pawchive')] };
  const options = { userData, services: { pawchive: { getPost: async () => { fetches++; return { post }; } } }, onProgress: value => events.push(value),
    openFile: async file => opened.push(file), controlTransfer: (id, action) => controls.push([id, action]),
    transfer: (task, progress) => new Promise((resolve, reject) => runs.push({ task, progress, resolve, reject })) };
  const manager = createArchiveDownloads(options);
  t.after(() => { manager.shutdown(); assert.equal(path.dirname(userData), base); fs.rmSync(userData, { recursive: true, force: true }); });
  return { userData, events, runs, controls, opened, post, options, manager, fetches: () => fetches, payload: { source: 'pawchive', post: { id: '1', user: '2', service: 'patreon' }, filePath: attachment.path } };
}
const tick = () => new Promise(resolve => setImmediate(resolve));
test('attachment click revalidates the post, deduplicates clicks, uses shared controls and keeps downloaded bytes', async t => {
  const f = fixture(t);
  const [a,b] = await Promise.all([f.manager.download(f.payload), f.manager.download(f.payload)]); await tick();
  assert.equal(a.task.taskId, b.task.taskId); assert.equal(f.fetches(), 1); assert.equal(f.runs.length, 1);
  const id = a.task.taskId;
  assert.equal(f.runs[0].task.download.url, mediaFile(attachment, 'pawchive').url);
  assert.equal(f.runs[0].task.download.rejectHtml, true);
  f.runs[0].progress({ status: 'downloading', downloaded: 50, total: 100, percent: 50 });
  f.manager.control({ taskId: id, action: 'pause' });
  f.runs[0].progress({ status: 'downloading', percent: 60 });
  assert.equal(f.manager.list().tasks[0].status, 'paused');
  f.manager.control({ taskId: id, action: 'resume' });
  assert.equal(f.manager.list().tasks[0].status, 'downloading');
  assert.deepEqual(f.controls.map(x=>x[1]), ['pause','resume']);
  const target = path.join(f.userData, 'mod.zip'); fs.writeFileSync(target, 'bytes stay intact');
  f.runs[0].resolve(target); await tick();
  assert.equal(f.manager.list().tasks[0].status, 'completed');
  assert.deepEqual(f.manager.importPaths({ taskId: id }), { paths: [target] });
  await f.manager.open({ taskId: id }); assert.deepEqual(f.opened, [target]);
  const reloaded = createArchiveDownloads(f.options); assert.equal(reloaded.list().tasks[0].status, 'completed'); reloaded.shutdown();
  f.manager.control({ taskId: id, action: 'delete' });
  assert.equal(fs.readFileSync(target,'utf8'), 'bytes stay intact');
  assert.ok(f.events.every(event=>event.provider==='archive'));
});
test('failures remain retryable and unfinished attachment downloads restore paused', async t => {
  const f=fixture(t), {task}=await f.manager.download(f.payload); await tick();
  f.runs[0].reject(Error('HTTP 503')); await tick();
  assert.equal(f.manager.list().tasks[0].status,'error');
  f.manager.control({taskId:task.taskId,action:'retry'}); await tick();
  assert.equal(f.runs.length,2);
  const reloaded=createArchiveDownloads(f.options);assert.equal(reloaded.list().tasks[0].status,'paused');reloaded.shutdown();
});
test('images, preview-only files, unknown files and arbitrary URLs never start downloads', async t => {
  const f=fixture(t);
  for(const payload of [{...f.payload,filePath:f.post.file.path},{...f.payload,filePath:'/unknown.zip'},{...f.payload,source:'unknown'}]) await assert.rejects(f.manager.download(payload));
  f.post.attachments[0].previewOnly=true;await assert.rejects(f.manager.download(f.payload));
  f.post.attachments[0].previewOnly=false;f.post.attachments[0].url='https://evil.test/data/mod.zip';await assert.rejects(f.manager.download(f.payload));
  assert.equal(f.runs.length,0);
});
test('corrupt persisted records are preserved and cannot be overwritten', async t => {
  const f=fixture(t),state=path.join(f.userData,'attachment-downloads.json');fs.writeFileSync(state,'broken');
  const manager=createArchiveDownloads(f.options);assert.throws(()=>manager.list(),/原文件已保留/);await assert.rejects(manager.download(f.payload));manager.shutdown();
  assert.equal(fs.readFileSync(state,'utf8'),'broken');fs.unlinkSync(state);
});

test('deleteFiles removes downloaded files, cleans empty browser dirs, and retains task on removal failure', async t => {
  const f = fixture(t);
  const trashed = [];
  let failTarget = '';
  const manager = createArchiveDownloads({
    ...f.options,
    getCacheDir: () => path.join(f.userData, 'cache'),
    removePath: async target => {
      if (target === failTarget) throw Error('file is locked');
      trashed.push(target);
      fs.rmSync(target, { force: true });
    }
  });
  t.after(() => manager.shutdown());
  const { task } = await manager.download(f.payload); await tick();
  const target = path.join(f.userData, 'downloaded.zip');
  fs.writeFileSync(target, 'archive bytes');
  f.runs[0].resolve(target); await tick();

  // Locked file prevents task deletion and surfaces error
  failTarget = path.resolve(target);
  await assert.rejects(() => manager.control({ taskId: task.taskId, action: 'delete', deleteFiles: true }), /file is locked/);
  assert.equal(manager.list().tasks.length, 1);
  assert.equal(fs.existsSync(target), true);

  // Unlocking succeeds and removes both file and task
  failTarget = '';
  await manager.control({ taskId: task.taskId, action: 'delete', deleteFiles: true });
  assert.equal(manager.list().tasks.length, 0);
  assert.equal(fs.existsSync(target), false);
  assert.deepEqual(trashed, [path.resolve(target)]);

  // Browser download removes file and cleans up its empty sites/<uuid> directory
  const handlers = {};
  let savePath = '';
  const fakeItem = {
    getFilename: () => 'browser-mod.zip',
    getMimeType: () => 'application/zip',
    getTotalBytes: () => 10,
    getReceivedBytes: () => 10,
    isPaused: () => false,
    setSavePath: value => { savePath = value; },
    on: (name, fn) => { handlers[name] = fn; },
    once: (name, fn) => { handlers[name] = fn; },
    cancel: () => {}
  };
  assert.equal(manager.adoptBrowserDownload({ source: 'gamebanana', gameId: 'endfield', sourceUrl: 'https://gamebanana.com/mods/1', item: fakeItem }), true);
  fs.writeFileSync(savePath, 'zip data');
  handlers.done({}, 'completed');
  const browserTask = manager.list().tasks[0];
  await manager.control({ taskId: browserTask.taskId, action: 'delete', deleteFiles: true });
  assert.equal(manager.list().tasks.length, 0);
  assert.equal(fs.existsSync(savePath), false);
  assert.equal(fs.existsSync(path.dirname(savePath)), false);
});

test('clear removes ended records with or without deleting files while preserving active tasks and failed items', async t => {
  const f = fixture(t);
  const post2 = { id: '2', user: '2', service: 'patreon', file: mediaFile({ name: 'c2.png', path: '/bb/c2.png' }, 'pawchive'), attachments: [mediaFile({ name: 'second.zip', path: '/bb/second.zip' }, 'pawchive')] };
  const post3 = { id: '3', user: '2', service: 'patreon', file: mediaFile({ name: 'c3.png', path: '/cc/c3.png' }, 'pawchive'), attachments: [mediaFile({ name: 'third.zip', path: '/cc/third.zip' }, 'pawchive')] };
  const posts = { '1': f.post, '2': post2, '3': post3 };
  let locked = '';
  const manager = createArchiveDownloads({
    ...f.options,
    services: { pawchive: { getPost: async ref => ({ post: posts[ref.id] }) } },
    removePath: async target => {
      if (target === locked) throw Error('busy');
      fs.rmSync(target, { force: true });
    }
  });
  t.after(() => manager.shutdown());

  // Task 1: completed (clearable), Task 2: paused (kept)
  const { task: t1 } = await manager.download(f.payload);
  const { task: t2 } = await manager.download({ source: 'pawchive', post: { id: '2', user: '2', service: 'patreon' }, filePath: '/bb/second.zip' });
  await tick();
  const file1 = path.join(f.userData, 'one.zip');
  fs.writeFileSync(file1, 'keep-on-record-clear');
  f.runs[0].resolve(file1); await tick();
  manager.control({ taskId: t2.taskId, action: 'pause' });

  const clearedRecordsOnly = await manager.clear({ deleteFiles: false });
  assert.deepEqual(clearedRecordsOnly, { removedIds: [t1.taskId], failed: [] });
  assert.equal(fs.readFileSync(file1, 'utf8'), 'keep-on-record-clear');
  assert.deepEqual(manager.list().tasks.map(item => item.taskId), [t2.taskId]);

  // Add Task 1 again (completed, deletable) and Task 3 (completed, locked)
  const { task: t1b } = await manager.download(f.payload);
  const { task: t3 } = await manager.download({ source: 'pawchive', post: { id: '3', user: '2', service: 'patreon' }, filePath: '/cc/third.zip' });
  await tick();
  const file3 = path.join(f.userData, 'three.zip');
  fs.writeFileSync(file3, 'locked-file');
  f.runs[2].resolve(file1);
  // Complete paused run so t3 can pump, or pause keeps slot -> let's fail t2's run after pausing doesn't release slot; complete t1b first then t3 starts
  await tick();
  assert.equal(f.runs.length, 4);
  f.runs[3].resolve(file3); await tick();
  locked = path.resolve(file3);

  const clearedWithFiles = await manager.clear({ deleteFiles: true });
  assert.deepEqual(clearedWithFiles.removedIds, [t1b.taskId]);
  assert.equal(clearedWithFiles.failed.length, 1);
  assert.equal(clearedWithFiles.failed[0].taskId, t3.taskId);
  assert.equal(fs.existsSync(file1), false);
  assert.equal(fs.existsSync(file3), true);
  assert.deepEqual(manager.list().tasks.map(item => item.taskId).sort(), [t2.taskId, t3.taskId].sort());
});
