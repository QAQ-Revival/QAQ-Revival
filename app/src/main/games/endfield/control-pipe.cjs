"use strict";

// The client side of the control pipes that Endfield's Mod runtimes serve: EFMR (native/efmr/docs/control.md) and
// EFF (native/eff/docs/control-pipe.md) share framing, reply fields, error names and security. Each batch of requests
// opens its own short connection; one request is in flight at a time and every reply is checked against the request
// it answers. A runtime is described by a spec:
//   { name, prefix, pipeName(pid), statusFile, runtimeFile, readVersion(bytes), firstVersion, long, texts, actionWords }
// with `long` the commands that wait for a reload to settle, and texts = { key, reloadReasons, remoteErrors } naming the i18n group of its messages.
const fs = require("node:fs");
const net = require("node:net");
const path = require("node:path");
const i18n = require("../../../shared/i18n/core.cjs");

const MAX_REQUEST = 1024;
const MAX_REPLY = 1 << 20;
// The runtimes answer `timeout` themselves after 10 s for a request and 120 s for a reload; ours only catch a stuck
// pipe.
const TIMEOUTS = { connect: 3000, reply: 15000, reload: 130000 };
// The runtime cannot be reached through the pipe and nothing was sent, so the caller may fall back to keys. A busy
// pipe is not among them: that runtime does serve it, and is serving another request (perhaps our own reload).
const UNREACHABLE = new Set(["notRunning", "tooOld", "unavailable", "notElevated", "foreign"]);
const WORD = /^[\x21-\x7e]+$/;
const ERROR_FILE_NOT_FOUND = 2, ERROR_ACCESS_DENIED = 5, ERROR_PIPE_BUSY = 231;

class ControlError extends Error {
  // `remote` carries the runtime's error and, for a reload, its reason and the runtime's own `detail`.
  constructor(code, { texts = null, remote = null, reason = null, detail = null } = {}) {
    super(texts ? controlMessage(texts, code, remote, reason, detail) : code);
    this.name = "ControlError";
    this.code = code;
    this.remote = remote;
    this.reason = reason;
    this.detail = detail;
    this.texts = texts;
  }
}
function controlMessage({ key, reloadReasons, remoteErrors }, code, remote, reason, detail) {
  if (code !== "remote") return i18n.t(`${key}.${code}`);
  if (remote === "reload_failed") return i18n.t(`${key}.reloadFailed.${reloadReasons.has(reason) ? reason : "other"}`, { detail: detail || "" });
  return remoteErrors.has(remote) ? i18n.t(`${key}.remote.${remote}`) : i18n.t(`${key}.remote.other`, { error: remote });
}
const isUnreachable = error => error instanceof ControlError && UNREACHABLE.has(error.code);

// Opens the pipe once to learn which process serves it. The runtime holds the only instance of its name, so the
// connection that follows reaches the same server.
let kernel;
function probeServer(name) {
  kernel ||= (() => {
    const koffi = require("koffi");
    const lib = koffi.load(path.join(process.env.SystemRoot || "C:\\Windows", "System32", "kernel32.dll"));
    return {
      open: lib.func("intptr_t __stdcall CreateFileW(str16 name, uint32_t access, uint32_t share, void *security, uint32_t disposition, uint32_t flags, void *template)"),
      serverPid: lib.func("int __stdcall GetNamedPipeServerProcessId(intptr_t pipe, _Out_ uint32_t *pid)"),
      close: lib.func("int __stdcall CloseHandle(intptr_t handle)"),
      lastError: lib.func("uint32_t __stdcall GetLastError()")
    };
  })();
  const GENERIC_READ_WRITE = 0xc0000000, OPEN_EXISTING = 3;
  const handle = kernel.open(name, GENERIC_READ_WRITE, 0, null, OPEN_EXISTING, 0, null);
  if (handle === -1 || handle === 0) return { error: kernel.lastError() };
  try {
    const pid = [0];
    return kernel.serverPid(handle, pid) ? { pid: pid[0] } : { error: kernel.lastError() };
  } finally {
    kernel.close(handle);
  }
}
const win32Code = code => code === ERROR_FILE_NOT_FOUND ? "missing" : code === ERROR_ACCESS_DENIED ? "notElevated" : code === ERROR_PIPE_BUSY ? "busy" : "unavailable";
const socketCode = code => code === "ENOENT" ? "missing" : code === "EPERM" || code === "EACCES" ? "notElevated" : "unavailable";

// Collects one reply from a byte stream: a single JSON object, possibly split across chunks.
function createReplyReader(limit = MAX_REPLY) {
  let chunks = [], size = 0, depth = 0, started = false, quoted = false, escaped = false;
  const fail = () => { throw new ControlError("protocol"); };
  function push(chunk) {
    let end = -1;
    for (let i = 0; i < chunk.length && end < 0; i++) {
      const c = chunk[i];
      if (!started) {
        if (c === 0x20 || c === 0x0a || c === 0x0d || c === 0x09) continue;
        if (c !== 0x7b) fail();
        started = true;
        depth = 1;
      } else if (quoted) {
        if (escaped) escaped = false;
        else if (c === 0x5c) escaped = true;
        else if (c === 0x22) quoted = false;
      } else if (c === 0x22) quoted = true;
      else if (c === 0x7b || c === 0x5b) depth++;
      else if ((c === 0x7d || c === 0x5d) && --depth === 0) end = i + 1;
    }
    const used = end < 0 ? chunk : chunk.subarray(0, end);
    size += used.length;
    if (size > limit) fail();
    chunks.push(used);
    if (end < 0) return null;
    // Nothing may follow: requests go one at a time.
    if (chunk.subarray(end).some(c => c !== 0x20 && c !== 0x0a && c !== 0x0d && c !== 0x09)) fail();
    const reply = Buffer.concat(chunks);
    chunks = []; size = 0; started = false;
    return reply;
  }
  return { push };
}

function checkReply(value, id) {
  return value && typeof value === "object" && !Array.isArray(value) && value.protocol === 1 &&
    typeof value.ok === "boolean" && (value.ok || typeof value.error === "string") &&
    // An unreadable request is answered with an empty identifier.
    (value.id === id || (value.id === "" && !value.ok));
}

let sequence = 0;
// Connects to spec's pipe of `pid` (or `name`), runs `work(request)` and closes. request(command, ...args) resolves
// with the reply, including replies with ok=false; failures of the pipe itself reject with a ControlError.
async function withPipe({ spec, pid, name = spec.pipeName(pid), verifyServer = probeServer, connect = net.connect, timeouts = TIMEOUTS, sleep = ms => new Promise(resolve => setTimeout(resolve, ms)) }, work) {
  const error = code => new ControlError(code, { texts: spec.texts });
  const deadline = Date.now() + timeouts.connect;
  for (;;) {
    const probe = verifyServer(name);
    if (probe.pid !== undefined) {
      if (probe.pid !== pid) throw error("foreign");
      break;
    }
    // Another client holds the pipe; it serves one at a time.
    if (probe.error === ERROR_PIPE_BUSY && Date.now() < deadline) {
      await sleep(50);
      continue;
    }
    throw error(win32Code(probe.error));
  }
  const socket = await new Promise((resolve, reject) => {
    const socket = connect(name);
    const timer = setTimeout(() => { socket.destroy(); reject(error("busy")); }, Math.max(0, deadline - Date.now()));
    socket.once("connect", () => { clearTimeout(timer); resolve(socket); });
    socket.once("error", failure => { clearTimeout(timer); reject(error(socketCode(failure.code))); });
  });
  const reader = createReplyReader();
  let pending = null, failure = null;
  function settle(problem, reply) {
    const current = pending;
    pending = null;
    if (!current) return;
    clearTimeout(current.timer);
    if (problem) current.reject(problem);
    else current.resolve(reply);
  }
  function broken(problem) {
    failure ||= problem;
    socket.destroy();
    settle(failure);
  }
  socket.on("data", chunk => {
    try {
      if (!pending) return broken(error("protocol"));
      const bytes = reader.push(chunk);
      if (!bytes) return;
      const reply = JSON.parse(bytes.toString("utf8"));
      if (!checkReply(reply, pending.id)) return broken(error("protocol"));
      settle(null, reply);
    } catch {
      broken(error("protocol"));
    }
  });
  socket.on("error", () => broken(error("disconnected")));
  socket.on("close", () => broken(error("disconnected")));
  function request(command, ...args) {
    if (failure) return Promise.reject(failure);
    if (pending) throw Error(`${spec.name} control requests go one at a time`);
    const id = `q${process.pid.toString(36)}.${(++sequence).toString(36)}`;
    const words = [spec.prefix, id, command, ...args.map(String)];
    if (!words.every(word => WORD.test(word)) || words.join(" ").length > MAX_REQUEST) throw Error(`Invalid ${spec.name} control request`);
    return new Promise((resolve, reject) => {
      pending = { id, resolve, reject, timer: setTimeout(() => broken(error("timeout")), spec.long.has(command) ? timeouts.reload : timeouts.reply) };
      socket.write(words.join(" "));
    });
  }
  try {
    return await work(request);
  } finally {
    failure ||= error("disconnected");
    socket.destroy();
  }
}

// Replies with ok=false become errors.
function expectOk(reply, texts) {
  if (!reply.ok) {
    throw new ControlError("remote", {
      texts,
      remote: reply.error,
      reason: typeof reply.reason === "string" ? reply.reason : null,
      detail: typeof reply.message === "string" ? reply.message : null
    });
  }
  return reply;
}

// The process that the loader reported loading the runtime into, if it is still running.
function gameProcessId(statusFile) {
  let state;
  try {
    state = JSON.parse(fs.readFileSync(statusFile, "utf8"));
  } catch {
    return null;
  }
  if (state?.state !== "loaded" || !Number.isSafeInteger(state.pid) || state.pid <= 0) return null;
  try {
    process.kill(state.pid, 0);
    return state.pid;
  } catch (error) {
    // The game runs as administrator; a process that exists but cannot be opened is still running.
    return error.code === "EPERM" ? state.pid : null;
  }
}

function olderThan(version, first) {
  const parts = String(version || "").split(".").map(Number);
  if (parts.length !== 4 || parts.some(part => !Number.isInteger(part))) return false;
  for (let i = 0; i < 4; i++) if (parts[i] !== first[i]) return parts[i] < first[i];
  return false;
}

function targetNumber(spec, value) {
  if (!Number.isInteger(value) || value < 0 || value > 0xffffffff) throw Error(`Invalid ${spec.name} control target`);
  return String(value);
}
function decimal(spec, value) {
  const text = String(value);
  if (typeof value !== "number" || !Number.isFinite(value) || text.length > 32) throw Error(`Invalid ${spec.name} slider value`);
  return text;
}

// A pipe serves one client at a time and a reload holds it until it has settled, so the sessions of this process take
// turns per runtime folder instead of finding it busy.
const turns = new Map();
function inTurn(root, work) {
  const result = (turns.get(root) || Promise.resolve()).then(work);
  const settled = result.catch(() => {});
  turns.set(root, settled);
  settled.then(() => { if (turns.get(root) === settled) turns.delete(root); });
  return result;
}
// Reloads still waiting for their turn, by root: one asked for meanwhile is that same reload.
const waitingReloads = new Map();

// root: the runtime's folder, where spec.statusFile and spec.runtimeFile are.
function createControl(spec, { root, gameProcess = folder => gameProcessId(path.join(folder, spec.statusFile)), version, ...options }) {
  const readVersion = version || (folder => {
    try {
      return spec.readVersion(fs.readFileSync(path.join(folder, spec.runtimeFile)));
    } catch {
      return null;
    }
  });
  const texts = spec.texts;
  const session = work => inTurn(root, async () => {
    const pid = gameProcess(root);
    if (!pid) throw new ControlError("notRunning", { texts });
    try {
      return await withPipe({ spec, pid, ...options }, work);
    } catch (error) {
      // No pipe of that name: a runtime from before the pipe, or one that could not create it (see its log).
      if (error?.code === "missing") throw new ControlError(olderThan(readVersion(root), spec.firstVersion) ? "tooOld" : "unavailable", { texts });
      throw error;
    }
  });
  const ok = reply => expectOk(reply, texts);
  const call = (...words) => session(async request => ok(await request(...words)));
  function reload() {
    const waiting = waitingReloads.get(root);
    if (waiting) return waiting;
    const mine = session(async request => {
      waitingReloads.delete(root);
      return ok(await request("reload"));
    });
    waitingReloads.set(root, mine);
    // One that failed before it was sent never cleared itself.
    mine.catch(() => {}).then(() => { if (waitingReloads.get(root) === mine) waitingReloads.delete(root); });
    return mine;
  }
  return {
    root,
    spec,
    session,
    status: () => call("status"),
    reload,
    setHidden: hidden => call("mods", hidden ? "hide" : "show"),
    // Flips the real state; returns the mods reply ({ hidden, changed }).
    toggleHidden: () => session(async request => {
      const status = ok(await request("status"));
      return ok(await request("mods", status.hidden ? "show" : "hide"));
    }),
    list: () => session(async request => {
      const status = ok(await request("status"));
      return { status, list: ok(await request("list")) };
    }),
    // Uses one control of the generation `list` gave, then lists again for the new values. The reply of the action
    // is returned as it came, ok or not.
    use: (generation, action) => session(async request => {
      const reply = await request(...spec.actionWords(generation, action));
      const status = ok(await request("status"));
      return { reply, status, list: ok(await request("list")) };
    })
  };
}

// Runs `viaChannel`; only when the pipe could not be reached, `viaKeys(error)` instead.
async function preferChannel(viaChannel, viaKeys) {
  try {
    return await viaChannel();
  } catch (error) {
    if (!isUnreachable(error)) throw error;
    return viaKeys(error);
  }
}

module.exports = {
  ControlError, createReplyReader, withPipe, expectOk, gameProcessId, olderThan, targetNumber, decimal, createControl,
  preferChannel, isUnreachable, probeServer, TIMEOUTS, MAX_REPLY
};
