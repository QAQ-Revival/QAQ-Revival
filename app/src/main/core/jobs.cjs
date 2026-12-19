"use strict";

// One place that lists the long-running work of the manager (builds, component updates, texture conversions).
// Each module keeps running its own work and only reports here; downloads keep their own list and channel.
// The list lives in memory: every module already keeps what must survive a restart, and a job that died with
// the process cannot be resumed from here. Logs stay in memory too, capped per job.
const ENDED = new Set(["completed", "error", "canceled"]);
const MAX_LINE = 2000;

function createJobRegistry({ now = Date.now, limit = 40, logLimit = 500, throttleMs = 200, onChange = () => {}, onLog = () => {} } = {}) {
  const jobs = new Map();
  const pendingLines = new Map();
  let sequence = 0, timer = null, dirty = false;

  const summary = job => ({
    id: job.id,
    kind: job.kind,
    title: job.title,
    values: job.values,
    status: job.status,
    startedAt: job.startedAt,
    endedAt: job.endedAt,
    progress: job.progress,
    error: job.error,
    cancelable: job.status === "running" && !!job.cancel && !job.cancelRequested,
    logCount: job.log.length
  });
  const list = () => [...jobs.values()].sort((a, b) => b.startedAt - a.startedAt).map(summary);

  function flush() {
    clearTimeout(timer);
    timer = null;
    // `end` counts every line the job has written, so a reader can drop lines it already has.
    for (const [id, lines] of pendingLines) onLog(id, lines, jobs.get(id)?.written ?? 0);
    pendingLines.clear();
    if (dirty) {
      dirty = false;
      onChange(list());
    }
  }
  // Progress and log lines are sent in batches; a change of status goes out at once.
  function changed(immediate = false) {
    dirty = true;
    if (immediate || throttleMs <= 0) return flush();
    if (!timer) timer = setTimeout(flush, throttleMs);
  }
  // Running jobs always stay; of the ended ones only the newest `limit` are kept.
  function prune() {
    const ended = [...jobs.values()].filter(job => ENDED.has(job.status)).sort((a, b) => b.endedAt - a.endedAt);
    for (const job of ended.slice(limit)) jobs.delete(job.id);
  }
  function end(job, status, error = "") {
    if (job.status !== "running") return;
    job.status = job.cancelRequested && status === "error" ? "canceled" : status;
    job.error = job.status === "error" ? String(error || "") : "";
    job.endedAt = now();
    job.cancel = null;
    prune();
    changed(true);
  }

  // `title` is a translation key and `values` its parameters, so the panel follows the language in use.
  // `cancel`, when given, is called once on a request to stop; the job still ends through fail() or canceled().
  function start({ kind, title, values = {}, cancel = null } = {}) {
    const job = {
      id: `job-${now().toString(36)}-${++sequence}`,
      kind: String(kind || "task"),
      title: String(title || ""),
      values: { ...values },
      status: "running",
      startedAt: now(),
      endedAt: null,
      progress: null,
      error: "",
      cancel: typeof cancel === "function" ? cancel : null,
      cancelRequested: false,
      log: [],
      written: 0
    };
    jobs.set(job.id, job);
    changed(true);
    return {
      id: job.id,
      // Later calls replace the cancel handler, for work whose handle exists only once it has started.
      onCancel(handler) {
        if (job.status === "running") job.cancel = typeof handler === "function" ? handler : null;
        if (job.cancelRequested && job.cancel) job.cancel();
        changed();
      },
      // { phase: translation key, done, total, bytes: true when done/total count bytes }
      progress(progress) {
        if (job.status !== "running") return;
        job.progress = { ...progress };
        changed();
      },
      log(text) {
        if (job.status !== "running") return;
        const lines = String(text ?? "").split(/\r?\n/).filter(line => line.trim()).map(line => line.slice(0, MAX_LINE));
        if (!lines.length) return;
        job.log.push(...lines);
        job.written += lines.length;
        if (job.log.length > logLimit) job.log.splice(0, job.log.length - logLimit);
        if (!pendingLines.has(job.id)) pendingLines.set(job.id, []);
        pendingLines.get(job.id).push(...lines);
        changed();
      },
      succeed() { end(job, "completed"); },
      fail(error) { end(job, "error", error?.message || error); },
      canceled() { end(job, "canceled"); }
    };
  }
  // Runs `work(job)` as a job: it ends as completed or failed with the work, whose result or error passes through.
  async function track(spec, work) {
    const job = start(spec);
    try {
      const result = await work(job);
      job.succeed();
      return result;
    } catch (error) {
      if (error?.canceled) job.canceled();
      else job.fail(error);
      throw error;
    }
  }
  function cancel(id) {
    const job = jobs.get(id);
    if (!job || job.status !== "running" || !job.cancel || job.cancelRequested) return false;
    job.cancelRequested = true;
    try { job.cancel(); } catch { /* The job reports how it ended. */ }
    changed(true);
    return true;
  }
  function remove(id) {
    const job = jobs.get(id);
    if (!job || !ENDED.has(job.status)) return false;
    jobs.delete(id);
    changed(true);
    return true;
  }
  function clear() {
    let removed = 0;
    for (const job of [...jobs.values()]) if (ENDED.has(job.status)) { jobs.delete(job.id); removed++; }
    if (removed) changed(true);
    return removed;
  }
  return {
    start,
    track,
    cancel,
    remove,
    clear,
    list,
    log: id => ({ lines: [...(jobs.get(id)?.log || [])], end: jobs.get(id)?.written ?? 0 }),
    running: () => [...jobs.values()].filter(job => job.status === "running").length,
    flush
  };
}

// The registry the main process reports to. Windows hear of it once registerIpc has run.
let broadcast = () => {};
const jobs = createJobRegistry({
  onChange: list => broadcast("jobs:changed", { jobs: list }),
  onLog: (id, lines, end) => broadcast("jobs:log", { id, lines, end })
});

function registerIpc() {
  const electron = require("electron");
  broadcast = (channel, payload) => {
    for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send(channel, payload);
  };
  const handle = (channel, action) => electron.ipcMain.handle(channel, async (_event, payload = {}) => {
    try {
      return { success: true, ...action(payload || {}) };
    } catch (error) {
      return { success: false, error: error?.message || String(error) };
    }
  });
  handle("jobs:list", () => ({ jobs: jobs.list() }));
  handle("jobs:log", ({ id }) => jobs.log(String(id || "")));
  handle("jobs:cancel", ({ id }) => ({ canceled: jobs.cancel(String(id || "")) }));
  handle("jobs:remove", ({ id }) => ({ removed: jobs.remove(String(id || "")) }));
  handle("jobs:clear", () => ({ removed: jobs.clear() }));
}

module.exports = { createJobRegistry, jobs, registerIpc };
