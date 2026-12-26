"use strict";

const path = require("node:path");
const { spawn } = require("node:child_process");
const { StringDecoder } = require("node:string_decoder");
const i18n = require("../../../shared/i18n/core.cjs");

// One long-lived worker (ArknightsTools --serve) answers the previews, so a click does not pay for
// starting Python and importing UnityPy. It is separate from the workers that build and deploy, which
// keep their one-request processes. Requests run one at a time: what the user asked for first, then
// what the window prepares ahead, then card pictures. An idle worker exits; one that fails or hangs
// is stopped and the next request starts another.
const PRIORITY = { user: 0, prefetch: 1, background: 2 };
const IDLE = 90 * 1000;
const TIMEOUT = 3 * 60 * 1000;

function createPreviewWorker({ executable, spawnProcess = spawn, idle = IDLE, timeout = TIMEOUT }) {
  const queue = [];
  let child = null, current = null, pending = "", idleTimer = null, sequence = 0;
  function stop() {
    clearTimeout(idleTimer);
    if (child) { child.kill(); child = null; }
  }
  function settle(error, result) {
    const request = current;
    if (!request) return;
    current = null;
    clearTimeout(request.timer);
    if (error) request.reject(error);
    else request.resolve(result);
    pump();
  }
  function start() {
    const file = executable();
    const worker = spawnProcess(file, ["--serve"], { windowsHide: true, shell: false, cwd: path.dirname(file), stdio: ["pipe", "pipe", "pipe"] });
    child = worker;
    pending = "";
    const decoder = new StringDecoder("utf8");
    worker.stdout.on("data", chunk => {
      // A timed-out worker may still flush bytes after the next one starts.
      if (worker !== child) return;
      pending += decoder.write(chunk);
      let end;
      while ((end = pending.indexOf("\n")) >= 0) {
        const line = pending.slice(0, end);
        pending = pending.slice(end + 1);
        if (!line.trim()) continue;
        try {
          const message = JSON.parse(line);
          if (current && message.id === current.id) {
            if (message.result?.success) settle(null, message.result);
            else settle(Error(message.result?.error || i18n.t("arknights.errors.workerFailed")));
          }
        } catch (error) { settle(error); }
      }
    });
    worker.stderr.on("data", () => {});
    worker.stdin.on("error", () => {});
    const gone = code => {
      if (child === worker) child = null;
      // Only the request this worker was answering fails; a stopped worker's exit arrives later.
      if (current?.worker === worker) settle(Error(i18n.t("arknights.errors.workerExited", { code: code ?? "?" })));
    };
    worker.on("error", gone);
    worker.on("exit", gone);
  }
  function pump() {
    if (current || !queue.length) {
      if (!current && !queue.length && child) {
        clearTimeout(idleTimer);
        idleTimer = setTimeout(stop, idle);
        idleTimer.unref?.();
      }
      return;
    }
    clearTimeout(idleTimer);
    current = queue.shift();
    current.id = ++sequence;
    current.timer = setTimeout(() => { stop(); settle(Error(i18n.t("arknights.errors.timeout"))); }, timeout);
    try {
      if (!child) start();
      current.worker = child;
      child.stdin.write(JSON.stringify({ id: current.id, request: current.payload }) + "\n");
    } catch (error) { settle(error); }
  }
  // `priority`: "user" for what is on screen, "prefetch" for what the window prepares, "background".
  function request(payload, priority = "user") {
    return new Promise((resolve, reject) => {
      const entry = { payload, rank: PRIORITY[priority] ?? PRIORITY.user, resolve, reject };
      const at = queue.findIndex(other => other.rank > entry.rank);
      if (at < 0) queue.push(entry);
      else queue.splice(at, 0, entry);
      pump();
    });
  }
  return { request, stop() {
    const error = Error(i18n.t("arknights.errors.workerFailed"));
    for (const entry of queue.splice(0)) entry.reject(error);
    stop();
    if (current) settle(error);
  } };
}

module.exports = { createPreviewWorker };
