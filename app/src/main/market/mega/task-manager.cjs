'use strict';

const i18n = require("../../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const { mainDir } = require('../../runtime/paths.cjs');
const crypto = require('node:crypto');
const { publicPage } = require('../../mods/source-links.cjs');
const { publicText } = require('../post-links.cjs');
const {
  spawn: nativeSpawn
} = require('node:child_process');
const {
  parseMegaLink,
  unlockMegaLink
} = require("./links.cjs");
const {
  readJsonFileSync,
  writeJsonFileSync
} = require("../../core/json-store.cjs");
const ENDED_STATUSES = new Set(['completed', 'error', 'canceled']);
function createMegaTaskManager({
  userData,
  getCacheDir,
  resolvePostLink = () => null,
  onProgress = () => {},
  openDirectory = async () => '',
  removePath = async target => {
    if (fs.existsSync(target)) fs.rmSync(target, {
      recursive: true,
      force: true
    });
  },
  spawn = nativeSpawn,
  onPersistenceError = error => console.error('MEGA 下载记录保存失败：', error.code || error.name),
  executable = path.resolve(mainDir, '../../resources/mega-worker/QAQRMegaWorker.exe')
}) {
  const statePath = path.join(userData, 'mega-downloads.json');
  const tasks = new Map();
  const workers = new Map();
  const removing = new Map();
  let stopping = false;
  let saveTimer;
  let stateError = '';
  try {
    const saved = readJsonFileSync(statePath);
    if (!Array.isArray(saved)) throw new Error(i18n.t("backend.megaTaskManager.invalidTaskState"));
    for (const task of saved) {
      if (!task.taskId?.startsWith('mega:') || typeof task.url !== 'string' || !path.isAbsolute(task.directory || '')) continue;
      if (['queued', 'checking', 'downloading'].includes(task.status)) task.status = 'paused';
      tasks.set(task.taskId, task);
    }
  } catch (error) {
    if (error.code !== 'ENOENT') stateError = i18n.t("backend.megaTaskManager.storageReadFailed", { path: statePath });
  }
  const displayFields = ['taskId', 'name', 'status', 'downloaded', 'total', 'percent', 'speed',
    'currentFile', 'filesCompleted', 'filesTotal', 'filesScanned', 'error', 'code', 'createdAt', 'updatedAt'];
  const view = task => ({
    ...Object.fromEntries(displayFields.filter(field => task[field] !== undefined).map(field => [field, publicText(task[field])])),
    provider: 'mega',
    archivePath: task.directory,
    retryPayload: {
      provider: 'mega'
    }
  });
  function save() {
    if (stateError) throw new Error(stateError);
    clearTimeout(saveTimer);
    writeJsonFileSync(statePath, [...tasks.values()]);
  }
  function saveInBackground() {
    try {
      save();
    } catch (error) {
      onPersistenceError(error);
    }
  }
  function update(task, data, immediate = false) {
    if (!tasks.has(task.taskId) || removing.has(task.taskId)) return;
    Object.assign(task, data, {
      updatedAt: Date.now()
    });
    onProgress(view(task));
    if (immediate) save();else {
      clearTimeout(saveTimer);
      saveTimer = setTimeout(saveInBackground, 1000);
    }
  }
  function updateFromWorker(task, data, immediate = false) {
    try {
      update(task, data, immediate);
    } catch (error) {
      onPersistenceError(error);
    }
  }
  function pump() {
    if (stopping) return;
    for (const task of tasks.values()) {
      if (workers.size >= 2) return;
      if (task.status === 'queued' && !workers.has(task.taskId)) startWorker(task);
    }
  }
  function startWorker(task) {
    let child;
    try {
      fs.mkdirSync(task.directory, {
        recursive: true
      });
      child = spawn(executable, [], {
        cwd: path.dirname(executable),
        windowsHide: true,
        shell: false,
        stdio: ['pipe', 'pipe', 'pipe']
      });
    } catch (error) {
      updateFromWorker(task, {
        status: 'error',
        error: error.message
      }, true);
      return;
    }
    workers.set(task.taskId, child);
    let resolveClosed;
    child.closed = new Promise(resolve => {
      resolveClosed = resolve;
    });
    let buffer = '',
      ended = false,
      watchdog,
      cancelTimer;
    const resetWatchdog = () => {
      clearTimeout(watchdog);
      if (stopping || task.status === 'paused') return;
      watchdog = setTimeout(() => {
        updateFromWorker(task, {
          status: 'error',
          error: i18n.t("backend.megaTaskManager.workerUnresponsive")
        }, true);
        child.kill();
      }, 180000);
    };
    const finish = error => {
      if (ended) return;
      ended = true;
      clearTimeout(watchdog);
      clearTimeout(cancelTimer);
      workers.delete(task.taskId);
      if (stopping) {
        resolveClosed();
        return;
      }
      if (removing.has(task.taskId)) {
        const entry = removing.get(task.taskId);
        if (!entry?.deleteFiles) {
          tasks.delete(task.taskId);
          removing.delete(task.taskId);
          saveInBackground();
        }
      } else if (error || ['checking', 'downloading', 'queued'].includes(task.status)) updateFromWorker(task, {
        status: 'error',
        error: error?.message || i18n.t("backend.megaTaskManager.workerExitedEarly")
      }, true);
      resolveClosed();
      pump();
    };
    child.on('error', finish);
    child.on('close', () => finish());
    child.stdin.on('error', () => {});
    child.stderr.on('data', () => {}); // Do not expose full public-link keys through logs.
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', chunk => {
      if (stopping) return;
      buffer += chunk;
      if (buffer.length > 1024 * 1024) {
        finish(new Error(i18n.t("backend.megaTaskManager.invalidWorkerResponse")));
        child.kill();
        return;
      }
      let newline;
      while ((newline = buffer.indexOf('\n')) >= 0) {
        const line = buffer.slice(0, newline).replace(/^\uFEFF/, '').trim();
        buffer = buffer.slice(newline + 1);
        if (!line) continue;
        try {
          const data = JSON.parse(line);
          if (!['checking', 'downloading', 'paused', 'canceled', 'error', 'completed'].includes(data.status)) continue;
          if (task.status === 'canceled') continue;
          const safe = {};
          for (const key of ['status', 'downloaded', 'total', 'percent', 'speed', 'currentFile', 'filesCompleted', 'filesTotal', 'filesScanned', 'error', 'code']) if (data[key] !== undefined) safe[key] = data[key];
          if (safe.status === 'downloading' && task.status === 'paused') safe.status = 'paused';
          updateFromWorker(task, safe, ['completed', 'error', 'paused', 'canceled'].includes(safe.status));
          resetWatchdog();
        } catch {/* Ignore non-protocol output; unexpected termination remains an error. */}
      }
    });
    child.once('spawn', () => {
      if (stopping || task.status === 'canceled' || removing.has(task.taskId)) {
        child.kill();
        return;
      }
      const paused = task.status === 'paused';
      updateFromWorker(task, {
        status: paused ? 'paused' : 'checking',
        error: '',
        code: ''
      }, true);
      child.stdin.write(JSON.stringify({
        url: task.url,
        directory: task.directory
      }) + '\n');
      resetWatchdog();
      if (paused) child.sendControl('pause');
    });
    child.sendControl = action => {
      if (!child.stdin.destroyed) child.stdin.write(JSON.stringify({
        action
      }) + '\n');
      clearTimeout(cancelTimer);
      if (stopping) {
        clearTimeout(watchdog);
        return;
      }
      if (action === 'cancel') cancelTimer = setTimeout(() => child.kill(), 15000);
      resetWatchdog();
    };
  }
  async function download({
    links,
    name = ''
  } = {}) {
    if (stateError) throw new Error(stateError);
    if (!fs.existsSync(executable)) throw new Error(i18n.t("backend.megaTaskManager.downloadCoreMissing"));
    if (!Array.isArray(links) || !links.length || links.length > 50) throw new Error(i18n.t("backend.megaTaskManager.invalidLinkCount"));
    const resolvedUrls = new Map();
    for (const item of links) {
      const context = item?.token && resolvePostLink(item.token);
      if (item?.token && !context) throw Error(i18n.t("backend.megaRevival.invalidLink"));
      const input = context ? context.url : typeof item === 'string' ? item : item?.url;
      let link = parseMegaLink(input, item?.key || '');
      if (link.needsPassword) link = await unlockMegaLink(link.url, item?.password);
      if (link.needsKey) throw new Error(i18n.t("backend.megaTaskManager.decryptionKeyMissing"));
      if (link.type === 'encrypted' && /^mega:\/\/elc/i.test(link.url)) throw new Error(i18n.t("backend.megaTaskManager.containerUnsupported"));
      const page = publicPage(context?.sourceUrl);
      resolvedUrls.set(link.url, resolvedUrls.has(link.url) && resolvedUrls.get(link.url) !== page ? '' : page);
    }
    const base = path.resolve(getCacheDir(), 'MEGA');
    fs.mkdirSync(base, {
      recursive: true
    });
    const queued = [];
    for (const [url, sourceUrl] of resolvedUrls) {
      const existing = [...tasks.values()].find(task => task.url === url && publicPage(task.sourceUrl) === sourceUrl &&
        ['queued', 'checking', 'downloading', 'paused'].includes(task.status));
      if (existing) {
        queued.push(view(existing));
        continue;
      }
      const id = crypto.randomUUID();
      const task = {
        taskId: 'mega:' + id,
        url,
        ...(sourceUrl ? { sourceUrl } : {}),
        name: publicText(String(name || i18n.t("backend.megaTaskManager.downloadTaskName"))).slice(0, 300),
        provider: 'mega',
        directory: path.join(base, id),
        status: 'queued',
        percent: 0,
        downloaded: 0,
        total: 0,
        speed: 0,
        createdAt: Date.now()
      };
      tasks.set(task.taskId, task);
      queued.push(view(task));
    }
    save();
    queued.forEach(onProgress);
    pump();
    return {
      count: queued.length,
      tasks: queued
    };
  }
  function isSafeMegaTaskDir(task) {
    if (!task?.directory || !path.isAbsolute(task.directory)) return false;
    const id = String(task.taskId || '').slice(5);
    return Boolean(id) && path.basename(task.directory) === id && path.basename(path.dirname(task.directory)).toLowerCase() === 'mega';
  }
  // A batch scan can return the whole task folder, an archive, or a nested loose Mod.
  // Only an unambiguous, completed task owns those paths. Never compare basenames.
  function sourceUrlFor(filePath) {
    if (!path.isAbsolute(filePath)) return '';
    const target = path.resolve(filePath);
    const matches = [...tasks.values()].filter(task => {
      const relative = path.relative(task.directory, target);
      return !path.isAbsolute(relative) && relative !== '..' && !relative.startsWith('..' + path.sep);
    });
    const [task] = matches;
    if (matches.length !== 1 || task.status !== 'completed' || !isSafeMegaTaskDir(task) || removing.has(task.taskId)) return '';
    const page = publicPage(task.sourceUrl);
    if (!page) return '';
    let current = task.directory;
    try {
      if (!fs.lstatSync(current).isDirectory()) return '';
      for (const part of path.relative(current, target).split(path.sep).filter(Boolean)) {
        if (/^\.resume-|\.(part|tmp)$/i.test(part)) return '';
        current = path.join(current, part);
        if (fs.lstatSync(current).isSymbolicLink()) return '';
      }
    } catch { return ''; }
    return page;
  }
  function collectProtectedDirs(excludedIds) {
    const dirs = new Set();
    for (const [id, item] of tasks.entries()) {
      if (excludedIds.has(id) || !item.directory) continue;
      dirs.add(path.resolve(item.directory).toLowerCase());
    }
    return dirs;
  }
  async function deleteTaskWithFiles(task) {
    const taskId = task.taskId;
    const child = workers.get(taskId);
    if (child) {
      removing.set(taskId, {
        deleteFiles: true
      });
      child.sendControl('cancel');
      await child.closed;
    }
    const protectedDirs = collectProtectedDirs(new Set([taskId]));
    try {
      if (isSafeMegaTaskDir(task)) {
        const resolved = path.resolve(task.directory);
        if (!protectedDirs.has(resolved.toLowerCase()) && fs.existsSync(resolved)) await removePath(resolved);
      }
    } catch (error) {
      removing.delete(taskId);
      if (tasks.has(taskId) && ['queued', 'checking', 'downloading'].includes(task.status)) {
        update(task, {
          status: 'canceled',
          speed: 0,
          error: ''
        }, true);
      }
      throw error;
    }
    removing.delete(taskId);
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
    if (!task) throw new Error(i18n.t("backend.megaTaskManager.taskMissing"));
    const child = workers.get(taskId);
    if (action === 'pause' && ['queued', 'checking', 'downloading'].includes(task.status)) {
      update(task, {
        status: 'paused',
        speed: 0
      }, true);
      child?.sendControl('pause');
    } else if (action === 'resume' && task.status === 'paused') {
      update(task, {
        status: child ? 'downloading' : 'queued',
        error: ''
      }, true);
      child?.sendControl('resume');
      pump();
    } else if (action === 'cancel') {
      update(task, {
        status: 'canceled',
        speed: 0,
        error: i18n.t("backend.megaTaskManager.canceledWithResume")
      }, true);
      child?.sendControl('cancel');
    } else if (action === 'retry' && ['error', 'canceled'].includes(task.status)) {
      if (child) throw new Error(i18n.t("backend.megaTaskManager.workerStopping"));
      update(task, {
        status: 'queued',
        error: '',
        code: ''
      }, true);
      pump();
    } else if (action === 'delete') {
      if (deleteFiles) return deleteTaskWithFiles(task);
      if (child) {
        removing.set(taskId, {
          deleteFiles: false
        });
        child.sendControl('cancel');
      } else {
        tasks.delete(taskId);
        save();
      }
    } else throw new Error(i18n.t("backend.archiveDownloads.operationUnavailable"));
    return {};
  }
  async function clear({
    deleteFiles = false
  } = {}) {
    if (stateError) throw new Error(stateError);
    const targets = [...tasks.values()].filter(task => ENDED_STATUSES.has(task.status) && !workers.has(task.taskId) && !removing.has(task.taskId));
    const targetIds = new Set(targets.map(task => task.taskId));
    const protectedDirs = collectProtectedDirs(targetIds);
    const removedIds = [];
    const failed = [];
    const removedDirs = new Set();
    for (const task of targets) {
      if (deleteFiles && isSafeMegaTaskDir(task)) {
        const resolved = path.resolve(task.directory);
        const key = resolved.toLowerCase();
        if (!protectedDirs.has(key) && !removedDirs.has(key) && fs.existsSync(resolved)) {
          try {
            await removePath(resolved);
            removedDirs.add(key);
          } catch (error) {
            failed.push({
              taskId: task.taskId,
              name: task.name,
              error: error.message
            });
            continue;
          }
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
  async function open({
    taskId
  } = {}) {
    const task = tasks.get(taskId);
    if (!task || !fs.existsSync(task.directory)) throw new Error(i18n.t("backend.megaTaskManager.downloadDirectoryMissing"));
    const error = await openDirectory(task.directory);
    if (error) throw new Error(error);
    return {};
  }
  function importPaths({
    taskId
  } = {}) {
    const task = tasks.get(taskId);
    if (!task || task.status !== 'completed') throw new Error(i18n.t("backend.megaTaskManager.waitForDownload"));
    if (!fs.existsSync(task.directory)) throw new Error(i18n.t("backend.archiveDownloads.downloadedFileMissing"));
    let count = 0;
    function checkEntry(target, depth = 0) {
      if (depth > 40 || ++count > 20000) throw new Error(i18n.t("backend.megaTaskManager.downloadDirectoryTooLarge"));
      const stat = fs.lstatSync(target);
      if (stat.isSymbolicLink()) throw new Error(i18n.t("backend.megaTaskManager.downloadDirectoryLinked"));
      if (stat.isDirectory()) for (const entry of fs.readdirSync(target)) checkEntry(path.join(target, entry), depth + 1);
    }
    checkEntry(task.directory);
    const paths = fs.readdirSync(task.directory, {
      withFileTypes: true
    }).filter(entry => (entry.isDirectory() || entry.isFile()) && !/^\.resume-/.test(entry.name) && !/\.(part|tmp)$/i.test(entry.name)).map(entry => path.join(task.directory, entry.name));
    if (!paths.length) throw new Error(i18n.t("backend.megaTaskManager.importableFilesMissing"));
    // Passing a loose Mod root intact keeps its INI, textures and buffers together.
    return {
      paths: paths.some(file => /\.(ini|buf|ib|vb|dds)$/i.test(file)) ? [task.directory] : paths
    };
  }
  function shutdown() {
    if (stopping) return;
    stopping = true;
    clearTimeout(saveTimer);
    for (const [id, entry] of removing.entries()) {
      if (!entry?.deleteFiles) tasks.delete(id);
    }
    removing.clear();
    for (const task of tasks.values()) {
      if (['queued', 'checking', 'downloading'].includes(task.status)) Object.assign(task, {
        status: 'paused',
        speed: 0
      });
    }
    for (const child of workers.values()) {
      try {
        child.sendControl('cancel');
      } catch {/* A worker may already have closed its input. */}
    }
    if (!stateError) saveInBackground();
  }
  return {
    download,
    control,
    clear,
    open,
    importPaths,
    sourceUrlFor,
    list: () => {
      if (stateError) throw new Error(stateError);
      return {
        tasks: [...tasks.values()].map(view)
      };
    },
    // For cache cleaning: the folders saved tasks still name, and whether a worker is running.
    referencedPaths: () => {
      if (stateError) throw new Error(stateError);
      return [...tasks.values()].map(task => task.directory);
    },
    busy: () => workers.size > 0 || removing.size > 0,
    shutdown
  };
}
function registerRevivalIpc({
  ipcMain,
  app,
  BrowserWindow,
  shell,
  userData,
  getCacheDir,
  ...options
}) {
  const manager = createMegaTaskManager({
    userData,
    getCacheDir,
    ...options,
    openDirectory: folder => shell.openPath(folder),
    onProgress: task => {
      for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('market:download-progress', task);
    }
  });
  for (const method of ['download', 'control', 'clear', 'open', 'list', 'importPaths']) ipcMain.handle('mega:revival-' + method, async (_, payload) => {
    try {
      return {
        success: true,
        ...(await manager[method](payload))
      };
    } catch (error) {
      return {
        success: false,
        error: error.message
      };
    }
  });
  app.on('before-quit', () => manager.shutdown());
  return manager;
}
module.exports = {
  createMegaTaskManager,
  registerRevivalIpc
};
