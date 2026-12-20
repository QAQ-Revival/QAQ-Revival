'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { fail, inspect, installedFiles, digest, readJson } = require('./payload.cjs');
const { portableAssets, prepareDownload } = require('./download.cjs');
const { HOME, readState, newSlot, slotPath, dryRun, confirm, checkRestore, retire } = require('./transaction.cjs');
const { SWITCH, alive, prepareWorker, launchWorker, RUNTIME, SCRIPTS } = require('./worker.cjs');

function problem(error) {
  if (error.file !== undefined) return { code: error.code, file: error.file };
  return { code: ['EACCES', 'EPERM', 'EROFS'].includes(error.code) ? 'permissions'
    : error.code === 'ENOSPC' ? 'space' : 'updateFailed' };
}
function isMainFrame(event, root) {
  const frame = event?.senderFrame;
  if (!frame || frame !== event.sender.mainFrame) return false;
  const page = new URL(frame.url);
  page.hash = page.search = '';
  return page.href === pathToFileURL(path.join(root, 'resources/app/out/renderer/index.html')).href;
}
async function verifyWorker(root, job) {
  const dir = slotPath(root, job);
  const files = readJson(dir, 'engine.json');
  for (const name of [...RUNTIME, ...SCRIPTS]) {
    const key = 'engine/' + name;
    if (!files[key] || await digest(dir, key) !== files[key]) fail('checksum', name);
  }
}
function createInstaller({ root, version, api, fetch, extract, publish, argv = process.argv, launch = launchWorker }) {
  let saved, problemState, controller, staged, queued, summary, backupBytes;
  let phase = 'idle', received = 0, total = 0, lastProgress = 0;
  function refresh() {
    try { saved = readState(root); }
    catch (error) { problemState = problem(error); }
  }
  refresh();
  if (saved?.retired) retire(root, saved.retired).catch(() => {});
  function state() {
    const interrupted = saved?.pending;
    const previous = interrupted || saved?.last;
    return {
      phase, received, total, summary, error: problemState, result: saved?.result,
      target: queued?.mode === 'restore' ? queued.job.from : staged?.to,
      restoreVersion: previous?.from, interrupted: !!interrupted,
      waiting: !!interrupted && alive(interrupted.worker)
    };
  }
  // The React root invokes software-update:state once mounted. Do not accept an acknowledgement
  // from an overlay, a stale instance or a release which did not start this transaction.
  function acknowledge(event) {
    const job = saved?.pending;
    if (!job || job.phase !== 'starting' || job.to !== version || !argv.includes(SWITCH + job.slot)
      || !isMainFrame(event, root)) return;
    try {
      const retired = confirm(root, job);
      refresh();
      retire(root, retired).catch(() => {});
      publish();
    } catch (error) { problemState = problem(error); }
  }
  function setPhase(next) {
    phase = next;
    publish();
  }
  async function discard() {
    queued = null;
    summary = null;
    received = total = 0;
    const job = staged;
    staged = null;
    // Only the fresh, private staging directory created by this session is disposable.
    if (job && inspect(root, HOME + '/' + job.slot, true)) {
      await fs.promises.rm(path.join(root, HOME, job.slot), { recursive: true, force: true });
    }
  }
  async function download(release, signal) {
    installedFiles(root, version);
    // The saved check result is for display only. Resolve the exact assets again without using
    // URLs, sizes or digests supplied by a renderer or a cached preference file.
    const response = await fetch(api, {
      credentials: 'omit', redirect: 'error', cache: 'no-store',
      headers: { Accept: 'application/vnd.github+json' },
      signal: AbortSignal.any([signal, AbortSignal.timeout(15000)])
    });
    if (response.status !== 200) fail('downloadFailed');
    const data = await response.json();
    const assets = portableAssets(data);
    if (!assets || data.tag_name !== 'v' + release.version) fail('untrusted');
    signal.throwIfAborted();
    staged = newSlot(root, version, release.version);
    const directory = path.join(root, HOME, staged.slot);
    staged.pin = await prepareDownload({
      root, assets, directory, fetch, signal, extract,
      progress(bytes, size, next) {
        received = bytes;
        total = size;
        if (next) setPhase(next);
        else if (Date.now() - lastProgress >= 150) {
          lastProgress = Date.now();
          publish();
        }
      }
    });
  }
  async function action({ action, version: requested } = {}, current) {
    if (action === 'cancel' && controller) {
      controller.abort();
      return;
    }
    if (controller || (queued && action !== 'cancel')) fail('busy');
    controller = new AbortController();
    const { signal } = controller;
    problemState = null;
    try {
      if (action === 'cancel') {
        await discard();
        phase = 'idle';
        return;
      }
      saved = readState(root);
      if (action === 'restore') {
        const job = saved.pending || saved.last;
        if (staged || !job || requested !== job.from || (saved.pending ? alive(job.worker) : job.to !== version)) fail('busy');
        setPhase('verifying');
        await checkRestore(root, job, signal);
        await verifyWorker(root, job);
        signal.throwIfAborted();
        queued = { mode: 'restore', job };
      } else {
        if (!current.updateAvailable || requested !== current.release?.version || saved.pending
          || !['download', 'dryRun', 'install'].includes(action)) fail('wrongVersion');
        if (action === 'download') {
          if (staged) fail('busy');
          setPhase('downloading');
          await download(current.release, signal);
        }
        if (staged?.to !== requested) fail('wrongVersion');
        setPhase('verifying');
        if (action !== 'install') {
          ({ summary, backupBytes } = await dryRun(root, staged, signal));
          signal.throwIfAborted();
          phase = 'ready';
          return;
        }
        if (!summary) fail('badManifest');
        await prepareWorker(root, staged, backupBytes);
        signal.throwIfAborted();
        queued = { mode: 'install', job: staged };
      }
      phase = 'queued';
    } catch (error) {
      if (!signal.aborted) problemState = problem(error);
      phase = 'idle';
      await discard();
    } finally {
      controller = null;
      publish();
    }
  }
  function onQuit() {
    if (queued) launch(root, queued.job, queued.mode);
    else if (controller) controller.abort();
    else if (staged) discard().catch(() => {});
  }
  return { state, action, acknowledge, onQuit };
}
module.exports = { createInstaller, isMainFrame };
