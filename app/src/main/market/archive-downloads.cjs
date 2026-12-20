'use strict';

const i18n = require("../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { publicPage, fileStamp } = require('../mods/source-links.cjs');
const { attachmentId, publicText } = require('./post-links.cjs');
const {
  readJsonFileSync,
  writeJsonFileSync
} = require("../core/json-store.cjs");
const {
  allowedFileUrl
} = require('./archive-media.cjs');
const {
  SITES,
  siteUrl
} = require("./sites/definitions.cjs");
const ENDED_STATUSES = new Set(['completed', 'error', 'canceled']);
function createArchiveDownloads({
  userData,
  services,
  transfer,
  controlTransfer,
  getCacheDir,
  getPartialPath = () => '',
  removePath = async target => {
    if (fs.existsSync(target)) fs.rmSync(target, {
      force: true
    });
  },
  openSource,
  onProgress = () => {},
  openFile = async () => {}
}) {
  const stateFile = path.join(userData, 'attachment-downloads.json');
  const tasks = new Map(),
    running = new Set(),
    runningPromises = new Map(),
    pending = new Map();
  const browserItems = new Map(),
    browserDonePromises = new Map();
  let stopping = false,
    stateError = '',
    saveTimer;
  try {
    const saved = readJsonFileSync(stateFile);
    if (!Array.isArray(saved)) throw Error(i18n.t("backend.archiveDownloads.invalidAttachmentState"));
    for (const task of saved) {
      if (!task.taskId?.startsWith('attachment:')) continue;
      if (task.browser) {
        if (!Object.hasOwn(SITES, task.source) || (task.sourceUrl && !siteUrl(task.sourceUrl, task.source))) continue;
        if (!['completed', 'canceled', 'error'].includes(task.status)) {
          task.status = 'error';
          task.error = i18n.t("backend.archiveDownloads.restartInterrupted");
        }
      } else {
        if (!allowedFileUrl(task.download?.url, task.source)) continue;
        if (['queued', 'checking', 'downloading'].includes(task.status)) task.status = 'paused';
      }
      task.sourceUrl = publicPage(task.sourceUrl || task.ref?.url || task.ref?.id, task.source);
      tasks.set(task.taskId, task);
    }
  } catch (error) {
    if (error.code !== 'ENOENT') stateError = i18n.t("backend.archiveDownloads.storageReadFailed");
  }
  const displayFields = ['taskId', 'source', 'gameId', 'loader', 'browser', 'archivePath', 'name', 'fileName',
    'status', 'downloaded', 'total', 'percent', 'speed', 'resumedBytes', 'error', 'code', 'createdAt', 'updatedAt'];
  const view = task => ({
    ...Object.fromEntries(displayFields.filter(field => task[field] !== undefined).map(field => [field, publicText(task[field])])),
    provider: 'archive',
    retryPayload: {
      provider: 'archive'
    },
    canImport: /\.(zip|rar|7z|mp4|ini)$/i.test(task.name)
  });
  function resolveTaskFile(task) {
    const explicit = task.archivePath || task.partialPath || task.savePath;
    if (explicit) return explicit;
    if (task.browser) return '';
    try {
      return getPartialPath(task) || '';
    } catch {
      return '';
    }
  }
  function collectProtectedPaths(excludedIds) {
    const protectedPaths = new Set();
    for (const [id, item] of tasks.entries()) {
      if (excludedIds.has(id)) continue;
      const candidate = resolveTaskFile(item);
      if (candidate) protectedPaths.add(path.resolve(candidate).toLowerCase());
    }
    return protectedPaths;
  }
  async function removeTaskFile(task, protectedPaths, removedPaths = new Set()) {
    const filePath = resolveTaskFile(task);
    if (!filePath) return;
    const resolved = path.resolve(filePath);
    const key = resolved.toLowerCase();
    if (protectedPaths.has(key) || removedPaths.has(key)) return;
    if (fs.existsSync(resolved)) {
      const stat = fs.lstatSync(resolved);
      if (!stat.isFile()) return;
      await removePath(resolved);
    }
    removedPaths.add(key);
    if (task.browser) {
      const parentDir = path.dirname(resolved);
      const taskUuid = String(task.taskId || '').slice(11);
      if (taskUuid && path.basename(parentDir) === taskUuid && path.basename(path.dirname(parentDir)).toLowerCase() === 'sites') {
        try {
          if (fs.existsSync(parentDir) && fs.readdirSync(parentDir).length === 0) fs.rmdirSync(parentDir);
        } catch {}
      }
    }
  }
  function save() {
    if (stateError) throw Error(stateError);
    clearTimeout(saveTimer);
    writeJsonFileSync(stateFile, [...tasks.values()]);
  }
  function update(task, change, immediate = false, explicitResume = false) {
    if (stopping || !tasks.has(task.taskId)) return;
    if (change.status === 'completed') task.archiveStamp = fileStamp(change.archivePath);
    if (!explicitResume && task.status === 'paused' && change.status === 'downloading') change = {
      ...change,
      status: 'paused'
    };
    Object.assign(task, change, {
      updatedAt: Date.now()
    });
    onProgress(view(task));
    if (immediate) save();else {
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => {
        try {
          save();
        } catch {}
      }, 500);
    }
  }
  function pump() {
    if (stopping) return;
    for (const task of tasks.values()) {
      if (running.size >= 2) return;
      if (task.browser || task.status !== 'queued' || running.has(task.taskId)) continue;
      running.add(task.taskId);
      const runPromise = Promise.resolve().then(async () => {
        if (stopping || !tasks.has(task.taskId) || task.status !== 'queued') return;
        update(task, {
          status: 'checking',
          error: ''
        }, true);
        const archivePath = await transfer(task, progress => {
          // The shared HTTP engine's final downloaded event is followed by this manager's completion.
          update(task, progress.status === 'downloaded' ? {
            ...progress,
            status: 'downloading'
          } : progress);
        });
        update(task, {
          status: 'completed',
          archivePath,
          percent: 100,
          speed: 0
        }, true);
      }).catch(error => {
        try {
          update(task, {
            status: error.code === 'DOWNLOAD_CANCELED' ? 'canceled' : 'error',
            error: error.message || i18n.t("backend.archiveDownloads.downloadFailed"),
            speed: 0
          }, true);
        } catch {}
      }).finally(() => {
        running.delete(task.taskId);
        runningPromises.delete(task.taskId);
        pump();
      });
      runningPromises.set(task.taskId, runPromise);
    }
  }
  async function download(payload = {}) {
    if (stateError) throw Error(stateError);
    const {
      source,
      post,
      filePath
    } = payload;
    if (!Object.hasOwn(services, source) || typeof filePath !== 'string') throw Error(i18n.t("backend.archiveDownloads.invalidSource"));
    // The loader picked for the later import; checked against the game's loaders when it is imported.
    const loader = typeof payload.loader === 'string' && /^[a-z0-9-]{1,32}$/.test(payload.loader) ? payload.loader : '';
    const requestKey = JSON.stringify([source, post?.service, post?.user, post?.id, post?.gameId, publicPage(post?.url, source), filePath]);
    if (pending.has(requestKey)) return pending.get(requestKey);
    const request = (async () => {
      const result = await services[source].getPost(post);
      const attachmentKey = allowedFileUrl(filePath, source) ? attachmentId({ path: filePath }) : filePath;
      const candidates = [result.post.file, ...result.post.attachments].filter(item => item && attachmentId(item) === attachmentKey);
      // Some archives repeat the exact same file as both the main file and an attachment.
      // A different signed URL sharing the same stable identity is not necessarily that file.
      if (filePath.startsWith('ambiguous:') || new Set(candidates.map(item => item.url)).size > 1) {
        throw Object.assign(Error(i18n.t("backend.archiveDownloads.attachmentUnavailable")), { code: 'AMBIGUOUS_ATTACHMENT' });
      }
      const [file] = candidates;
      if (!file || file.previewOnly || file.isImage || !allowedFileUrl(file.url, source)) throw Error(i18n.t("backend.archiveDownloads.attachmentUnavailable"));
      const sourceUrl = publicPage(result.post.url, source);
      const sameFile = [...tasks.values()].filter(task => task.download?.url === file.url ||
        (sourceUrl && task.sourceUrl === sourceUrl && task.attachmentKey === attachmentKey));
      const matches = sameFile.filter(task => task.source === source && task.ref?.id === result.post.id &&
        task.ref?.service === result.post.service && task.ref?.user === result.post.user &&
        (!task.sourceUrl || task.sourceUrl === sourceUrl) && !['error', 'canceled'].includes(task.status) &&
        (task.status !== 'completed' || currentArchive(task)));
      const existing = matches.length === 1 && matches[0];
      if (existing) {
        if ((loader && existing.loader !== loader) || (sourceUrl && !existing.sourceUrl)) update(existing, {
          ...(loader ? { loader } : {}), sourceUrl
        }, true);
        return {
          task: view(existing)
        };
      }
      const name = publicText(file.name);
      const task = {
        taskId: 'attachment:' + crypto.randomUUID(),
        source,
        gameId: result.post.gameId,
        ref: {
          service: result.post.service,
          user: result.post.user,
          id: result.post.id,
          gameId: result.post.gameId
        },
        sourceUrl,
        attachmentKey,
        name,
        download: {
          url: file.url,
          // Two posts can share one attachment URL. Keep separate resumable cache files.
          ...(sameFile.length ? { objectKey: crypto.randomUUID() } : {}),
          fileName: name,
          fileSize: file.size,
          rejectHtml: true
        },
        status: 'queued',
        percent: 0,
        createdAt: Date.now(),
        ...(loader ? {
          loader
        } : {})
      };
      tasks.set(task.taskId, task);
      try {
        save();
      } catch (error) {
        tasks.delete(task.taskId);
        throw error;
      }
      onProgress(view(task));
      pump();
      return {
        task: view(task)
      };
    })().finally(() => pending.delete(requestKey));
    pending.set(requestKey, request);
    return request;
  }
  function adoptBrowserDownload({
    source,
    gameId,
    sourceUrl,
    item
  }) {
    if (stateError) throw Error(stateError);
    if (!Object.hasOwn(SITES, source) || !siteUrl(sourceUrl, source) || !getCacheDir) return false;
    const filename = String(item.getFilename()).replace(/[<>:"/\\|?*\x00-\x1f]/g, '_').slice(-180);
    if (!/\.(zip|rar|7z|ini|pak|mp4)$/i.test(filename) || /text\/html/i.test(item.getMimeType())) return false;
    const taskId = 'attachment:' + crypto.randomUUID();
    const folder = path.join(getCacheDir(), 'sites', taskId.slice(11));
    fs.mkdirSync(folder, {
      recursive: true
    });
    const archivePath = path.join(folder, filename);
    item.setSavePath(archivePath);
    const task = {
      taskId,
      source,
      gameId,
      sourceUrl: publicPage(sourceUrl, source),
      browser: true,
      savePath: archivePath,
      name: filename,
      status: 'downloading',
      percent: 0,
      downloaded: 0,
      total: item.getTotalBytes(),
      createdAt: Date.now()
    };
    tasks.set(taskId, task);
    try {
      save();
    } catch (error) {
      tasks.delete(taskId);
      throw error;
    }
    browserItems.set(taskId, item);
    let resolveDone;
    browserDonePromises.set(taskId, new Promise(resolve => {
      resolveDone = resolve;
    }));
    onProgress(view(task));
    let previousBytes = 0,
      previousTime = Date.now();
    item.on('updated', (_event, state) => {
      const downloaded = item.getReceivedBytes(),
        total = item.getTotalBytes(),
        now = Date.now();
      const status = state === 'interrupted' ? 'error' : item.isPaused() ? 'paused' : 'downloading';
      try {
        update(task, {
          status,
          downloaded,
          total,
          percent: total > 0 ? downloaded / total * 100 : 0,
          speed: status === 'downloading' ? (downloaded - previousBytes) * 1000 / Math.max(1, now - previousTime) : 0,
          error: state === 'interrupted' ? i18n.t("backend.archiveDownloads.browserDownloadInterrupted") : ''
        });
      } catch {}
      previousBytes = downloaded;
      previousTime = now;
    });
    item.once('done', (_event, state) => {
      browserItems.delete(taskId);
      browserDonePromises.delete(taskId);
      try {
        update(task, {
          status: state === 'completed' ? 'completed' : state === 'cancelled' ? 'canceled' : 'error',
          ...(state === 'completed' ? {
            archivePath,
            percent: 100
          } : {}),
          speed: 0,
          error: state === 'completed' ? '' : i18n.t("backend.archiveDownloads.browserDownloadIncomplete")
        }, true);
      } catch {}
      resolveDone();
    });
    return true;
  }
  async function deleteTaskWithFiles(task) {
    const taskId = task.taskId;
    if (task.browser) {
      const item = browserItems.get(taskId);
      if (item) {
        const done = browserDonePromises.get(taskId);
        item.cancel();
        if (done) await done;
      }
    } else if (running.has(taskId)) {
      const pendingRun = runningPromises.get(taskId);
      controlTransfer(taskId, 'cancel', {
        keepFile: true
      });
      if (pendingRun) await pendingRun;
    }
    const protectedPaths = collectProtectedPaths(new Set([taskId]));
    await removeTaskFile(task, protectedPaths);
    browserItems.delete(taskId);
    browserDonePromises.delete(taskId);
    tasks.delete(taskId);
    save();
    return {};
  }
  function control({
    taskId,
    action,
    deleteFiles = false
  } = {}) {
    const task = tasks.get(taskId);
    if (!task) throw Error(i18n.t("backend.archiveDownloads.taskMissing"));
    if (task.browser) {
      const item = browserItems.get(taskId);
      if (action === 'delete') {
        if (deleteFiles) return deleteTaskWithFiles(task);
        if (item) item.cancel();
        browserItems.delete(taskId);
        browserDonePromises.delete(taskId);
        tasks.delete(taskId);
        save();
      } else if (action === 'pause' && item && task.status === 'downloading') {
        item.pause();
        update(task, {
          status: 'paused',
          speed: 0
        }, true);
      } else if (['resume', 'retry'].includes(action) && item && item.canResume()) {
        item.resume();
        update(task, {
          status: 'downloading',
          error: ''
        }, true, true);
      } else if (['resume', 'retry'].includes(action) && ['error', 'canceled', 'paused'].includes(task.status)) {
        if (!openSource) throw Error(i18n.t("backend.archiveDownloads.returnToSource"));
        return openSource({
          source: task.source,
          gameId: task.gameId,
          url: task.sourceUrl
        });
      } else if (action === 'cancel' && item) {
        item.cancel();
        update(task, {
          status: 'canceled',
          speed: 0
        }, true);
      } else throw Error(i18n.t("backend.archiveDownloads.browserOperationUnsupported"));
      return {};
    }
    const active = running.has(taskId);
    if (action === 'delete') {
      if (deleteFiles) return deleteTaskWithFiles(task);
      if (active) controlTransfer(taskId, 'cancel', {
        keepFile: true
      });
      tasks.delete(taskId);
      save();
      return {};
    }
    if (action === 'pause' && ['checking', 'queued', 'downloading'].includes(task.status)) {
      if (active) controlTransfer(taskId, 'pause');
      update(task, {
        status: 'paused',
        speed: 0
      }, true);
    } else if (action === 'resume' && task.status === 'paused') {
      if (active) controlTransfer(taskId, 'resume');
      update(task, {
        status: active ? 'downloading' : 'queued',
        error: ''
      }, true, true);
      pump();
    } else if (action === 'cancel' && ['checking', 'queued', 'downloading', 'paused'].includes(task.status)) {
      if (active) controlTransfer(taskId, 'cancel');
      update(task, {
        status: 'canceled',
        error: i18n.t("backend.archiveDownloads.downloadCanceled")
      }, true);
    } else if (action === 'retry' && ['error', 'canceled'].includes(task.status) && !active) {
      update(task, {
        status: 'queued',
        error: ''
      }, true);
      pump();
    } else throw Error(i18n.t("backend.archiveDownloads.operationUnavailable"));
    return {};
  }
  async function clear({
    deleteFiles = false
  } = {}) {
    if (stateError) throw Error(stateError);
    const targets = [...tasks.values()].filter(task => ENDED_STATUSES.has(task.status) && !running.has(task.taskId) && !browserItems.has(task.taskId));
    const targetIds = new Set(targets.map(task => task.taskId));
    const protectedPaths = collectProtectedPaths(targetIds);
    const removedIds = [];
    const failed = [];
    const removedPaths = new Set();
    for (const task of targets) {
      if (deleteFiles) {
        try {
          await removeTaskFile(task, protectedPaths, removedPaths);
        } catch (error) {
          failed.push({
            taskId: task.taskId,
            name: task.name,
            error: error.message || i18n.t("backend.archiveDownloads.operationFailed")
          });
          continue;
        }
      }
      tasks.delete(task.taskId);
      removedIds.push(task.taskId);
    }
    if (removedIds.length) save();
    return {
      removedIds,
      failed
    };
  }
  function importPaths({
    taskId
  } = {}) {
    const task = tasks.get(taskId);
    if (!task || task.status !== 'completed' || !view(task).canImport) throw Error(i18n.t("backend.archiveDownloads.waitForImportableDownload"));
    if (!fs.existsSync(task.archivePath)) throw Error(i18n.t("backend.archiveDownloads.downloadedFileMissing"));
    return {
      paths: [task.archivePath]
    };
  }
  function currentArchive(task) {
    if (!task.archivePath || !path.isAbsolute(task.archivePath)) return false;
    const stamp = fileStamp(task.archivePath);
    return !!stamp && (!task.archiveStamp || task.archiveStamp === stamp);
  }
  // A reused cache path is not evidence for whichever old task happens to come first.
  function sourceUrlFor(filePath) {
    if (!path.isAbsolute(filePath)) return '';
    const target = path.resolve(filePath).toLowerCase();
    const matches = [...tasks.values()].filter(item => item.status === 'completed' && item.archivePath &&
      path.resolve(item.archivePath).toLowerCase() === target && currentArchive(item));
    return matches.length === 1 ? publicPage(matches[0].sourceUrl, matches[0].source) : '';
  }
  async function open({
    taskId
  } = {}) {
    const task = tasks.get(taskId);
    if (!task?.archivePath || !fs.existsSync(task.archivePath)) throw Error(i18n.t("backend.archiveDownloads.downloadedFileNotReady"));
    await openFile(task.archivePath);
    return {};
  }
  function shutdown() {
    if (stopping) return;
    stopping = true;
    clearTimeout(saveTimer);
    for (const task of tasks.values()) if (['checking', 'queued', 'downloading'].includes(task.status)) task.status = 'paused';
    if (!stateError) {
      try {
        save();
      } catch {}
    }
  }
  return {
    download,
    adoptBrowserDownload,
    control,
    clear,
    importPaths,
    sourceUrlFor,
    open,
    shutdown,
    // For cache cleaning: the files saved tasks still name, and whether a transfer is under way.
    referencedPaths: () => {
      if (stateError) throw Error(stateError);
      return [...collectProtectedPaths(new Set())];
    },
    busy: () => running.size > 0 || browserItems.size > 0,
    list: () => {
      if (stateError) throw Error(stateError);
      return {
        tasks: [...tasks.values()].map(view)
      };
    }
  };
}
function registerArchiveDownloads({
  ipcMain,
  app,
  BrowserWindow,
  ...options
}) {
  const manager = createArchiveDownloads({
    ...options,
    onProgress: progress => {
      for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('market:download-progress', progress);
    }
  });
  for (const [channel, method] of Object.entries({
    download: 'download',
    list: 'list',
    control: 'control',
    clear: 'clear',
    open: 'open',
    importPaths: 'importPaths'
  })) {
    ipcMain.handle('attachment:' + channel, async (_event, payload) => {
      try {
        return {
          success: true,
          ...(await manager[method](payload))
        };
      } catch (error) {
        return {
          success: false,
          error: error.message || i18n.t("backend.archiveDownloads.operationFailed"),
          code: error.code,
          verifyUrl: error.verifyUrl
        };
      }
    });
  }
  app.on('before-quit', manager.shutdown);
  return manager;
}
module.exports = {
  createArchiveDownloads,
  registerArchiveDownloads
};
