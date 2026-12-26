'use strict';

const i18n = require("../../shared/i18n/core.cjs");
const path = require('node:path');
const { portableAssets, latestRelease, REPO } = require('./software-update/download.cjs');
const { createInstaller, isMainFrame } = require('./software-update/service.cjs');
const {
  readJsonFileSync,
  writeJsonFileSync
} = require("../core/json-store.cjs");
const API_URL = 'https://api.github.com/repos/Mira-Tools/Mira/releases/latest';
function versionParts(value) {
  const match = String(value || '').match(/^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  if (!match) return null;
  const parts = match.slice(1).map(Number);
  return parts.every(Number.isSafeInteger) ? parts : null;
}
function newerVersion(candidate, current) {
  const next = versionParts(candidate),
    installed = versionParts(current);
  if (!next || !installed) return false;
  for (let i = 0; i < 3; i++) if (next[i] !== installed[i]) return next[i] > installed[i];
  return false;
}
function calendarDay(time) {
  const date = new Date(time);
  return Math.floor(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86400000);
}
function normalizeRelease(value) {
  if (!value || value.draft || value.prerelease || !versionParts(value.tag_name)) throw Error(i18n.t("backend.softwareUpdates.invalidRelease"));
  const url = new URL(value.html_url);
  const version = value.tag_name.replace(/^v/, '');
  if (![REPO + 'tag/v' + version, REPO + 'tag/' + version].includes(url.href)) throw Error(i18n.t("backend.softwareUpdates.invalidReleaseUrl"));
  return {
    version,
    portable: !!portableAssets(value),
    url: url.href,
    publishedAt: value.published_at || null,
    notes: String(value.body || '').slice(0, 16000)
  };
}
function createSoftwareUpdates({
  userData,
  version,
  root,
  fetch: fetchImpl = globalThis.fetch,
  now = Date.now,
  onChange = () => {}
}) {
  const file = path.join(userData, 'software-updates.json');
  const emptyCache = {
    lastAttemptDay: null,
    lastAttemptAt: 0,
    lastCheckedAt: 0,
    release: null,
    noRelease: false,
    etag: '',
    error: '',
    retryAfter: 0,
    webAttemptAt: 0
  };
  let state = { enabled: true, intervalDays: 1, dismissedVersion: '', ...emptyCache };
  let storageError = '',
    checking = null;
  try {
    const saved = readJsonFileSync(file);
    if (typeof saved.enabled !== 'boolean' || !Number.isInteger(saved.intervalDays) || saved.intervalDays < 1 || saved.intervalDays > 365) throw Error(i18n.t("backend.softwareUpdates.invalidUpdatePreferences"));
    const cached = saved.release;
    const parts = typeof cached?.version === 'string' && versionParts(cached.version);
    // Old tags belong to this installation, but only a fresh lookup can authorize a download.
    if (parts && ['QAQ-Revival', 'Mira'].some(repo => cached.url === `https://github.com/QAQ-Revival/${repo}/releases/tag/v${parts.join('.')}`)) {
      Object.assign(saved, emptyCache);
    } else if (cached) {
      saved.release = normalizeRelease({
        tag_name: cached.version,
        html_url: cached.url,
        published_at: cached.publishedAt,
        body: cached.notes
      });
      saved.release.portable = cached.portable === true;
      if (cached.portable === undefined) saved.etag = '';
    }
    state = { ...state, ...saved };
  } catch (error) {
    if (error.code !== 'ENOENT') storageError = i18n.t("backend.softwareUpdates.settingsReadFailed");
  }
  const installer = root && createInstaller({ root, version, api: API_URL, fetch: fetchImpl, publish, lookup });
  function lookup(signal, etag) {
    return latestRelease(fetchImpl, API_URL, signal, {
      etag, skipApi: state.retryAfter > now(),
      limited(headers) {
        const seconds = Number(headers.get('retry-after'));
        const reset = Number(headers.get('x-ratelimit-reset')) * 1000;
        const retryAfter = Math.max(now() + (seconds > 0 ? seconds * 1000 : 60000), Number.isFinite(reset) ? reset : 0);
        save({ ...state, retryAfter });
      }
    });
  }
  function getState() {
    return {
      installer: installer?.state(),
      enabled: state.enabled,
      intervalDays: state.intervalDays,
      currentVersion: version,
      checking: !!checking,
      lastAttemptAt: state.lastAttemptAt,
      lastCheckedAt: state.lastCheckedAt,
      release: state.release,
      noRelease: state.noRelease,
      updateAvailable: !!state.release && newerVersion(state.release.version, version),
      dismissedVersion: state.dismissedVersion,
      error: storageError || state.error,
      retryAfter: state.retryAfter
    };
  }
  function save(next) {
    if (storageError) throw Error(storageError);
    writeJsonFileSync(file, next);
    state = next;
  }
  function publish() {
    onChange(getState());
  }
  function configure(patch = {}) {
    if (typeof patch.enabled !== 'boolean' || !Number.isInteger(patch.intervalDays) || patch.intervalDays < 1 || patch.intervalDays > 365) throw Error(i18n.t("backend.softwareUpdates.invalidCheckInterval"));
    save({
      ...state,
      enabled: patch.enabled,
      intervalDays: patch.intervalDays
    });
    publish();
    return getState();
  }
  function due() {
    if (!state.enabled || storageError) return false;
    const today = calendarDay(now());
    return state.lastAttemptDay === null || today < state.lastAttemptDay || today - state.lastAttemptDay >= state.intervalDays;
  }
  async function check({
    manual = false
  } = {}) {
    if (checking) {
      await checking;
      return getState();
    }
    if (storageError) throw Error(storageError);
    // A previous build could only save the rate limit error. Let the first
    // check after upgrading recover via the public link even on the same day.
    const recover = state.enabled && state.retryAfter && state.error && !state.webAttemptAt;
    if (!manual && !due() && !recover) return getState();
    if (state.retryAfter > now() && state.webAttemptAt && now() - state.webAttemptAt < 60000) return getState();
    // Reserve the local calendar day before the request. A failed attempt is not retried all day.
    save({
      ...state,
      lastAttemptDay: calendarDay(now()),
      lastAttemptAt: now(),
      error: ''
    });
    checking = Promise.resolve().then(async () => {
      const controller = new AbortController(),
        timeout = setTimeout(() => controller.abort(), 15000);
      try {
        const response = await lookup(controller.signal, state.etag);
        if (response.status === 304) {
          if (!state.release && !state.noRelease) {
            save({
              ...state,
              etag: ''
            });
            throw Error(i18n.t("backend.softwareUpdates.invalidUpdateCache"));
          }
          save({
            ...state,
            lastCheckedAt: now(),
            error: '',
            retryAfter: 0
          });
        } else if (response.status === 404) {
          save({
            ...state,
            release: null,
            noRelease: true,
            etag: '',
            lastCheckedAt: now(),
            error: '',
            retryAfter: 0
          });
        } else {
          if ([403, 429].includes(response.status)) throw Error(i18n.t("backend.softwareUpdates.rateLimited"));
          if (response.status !== 200) throw Error(i18n.t("backend.softwareUpdates.checkFailed", {
            status: response.status
          }));
          const release = normalizeRelease(response.data);
          if (response.web && state.release?.version === release.version) {
            release.notes = state.release.notes;
            release.publishedAt = state.release.publishedAt;
          }
          save({
            ...state,
            release,
            noRelease: false,
            lastCheckedAt: now(),
            etag: response.etag || '',
            error: '',
            webAttemptAt: response.web ? now() : 0,
            retryAfter: response.web ? state.retryAfter : 0
          });
        }
      } catch (error) {
        const message = controller.signal.aborted ? i18n.t("backend.softwareUpdates.checkTimedOut") : error.message || i18n.t("backend.softwareUpdates.connectionFailed");
        save({
          ...state,
          webAttemptAt: state.retryAfter ? now() : 0,
          error: message
        });
      } finally {
        clearTimeout(timeout);
      }
      return getState();
    }).finally(() => {
      checking = null;
      publish();
    });
    publish();
    await checking;
    return getState();
  }
  function dismiss(versionToDismiss) {
    if (versionToDismiss !== state.release?.version) throw Error(i18n.t("backend.softwareUpdates.releaseChanged"));
    save({
      ...state,
      dismissedVersion: versionToDismiss
    });
    publish();
    return getState();
  }
  return {
    async action(value, event) {
      if (!installer || !isMainFrame(event, root)) throw Error(i18n.t("backend.softwareUpdates.releaseUnavailable"));
      await installer.action(value, getState());
      return getState();
    },
    acknowledge: event => installer?.acknowledge(event),
    onQuit: () => installer?.onQuit(),
    getState,
    configure,
    check,
    dismiss,
    due
  };
}
function startUpdateChecks(service, {
  powerMonitor,
  setInterval: repeat = setInterval,
  clearInterval: clear = clearInterval
} = {}) {
  let stopped = false;
  const tick = () => {
    if (!stopped) service.check().catch(() => {});
  };
  const timer = repeat(tick, 60000);
  timer.unref?.();
  powerMonitor?.on('resume', tick);
  tick();
  return () => {
    stopped = true;
    clear(timer);
    powerMonitor?.removeListener('resume', tick);
  };
}
function registerSoftwareUpdates({
  ipcMain,
  app,
  BrowserWindow,
  powerMonitor,
  shell,
  ...options
}) {
  const service = createSoftwareUpdates({
    ...options,
    root: app.isPackaged && process.platform === 'win32' && process.arch === 'x64'
      ? path.dirname(process.execPath) : undefined,
    version: app.getVersion(),
    onChange: state => {
      for (const window of BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('software-update:changed', state);
    }
  });
  for (const [channel, invoke] of Object.entries({
    state: (_value, event) => {
      service.acknowledge(event);
      return service.getState();
    },
    action: service.action,
    configure: patch => service.configure(patch),
    check: () => service.check({
      manual: true
    }),
    dismiss: version => service.dismiss(version),
    open: async () => {
      const state = service.getState();
      if (!state.release) throw Error(i18n.t("backend.softwareUpdates.releaseUnavailable"));
      await shell.openExternal(state.release.url);
      return state;
    }
  })) {
    ipcMain.handle('software-update:' + channel, async (_event, value) => {
      try {
        return {
          success: true,
          state: await invoke(value, _event)
        };
      } catch (error) {
        return {
          success: false,
          error: error.message
        };
      }
    });
  }
  let stop;
  app.whenReady().then(() => {
    stop = startUpdateChecks(service, {
      powerMonitor
    });
  });
  app.on('before-quit', () => stop?.());
  app.once('quit', service.onQuit);
  return service;
}
module.exports = {
  createSoftwareUpdates,
  registerSoftwareUpdates,
  startUpdateChecks,
  newerVersion,
  calendarDay,
  API_URL
};
