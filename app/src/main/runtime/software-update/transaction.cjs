'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { randomUUID } = require('node:crypto');
const { RECEIPT } = require('./receipt.cjs');
const { RELEASE, INSTALLED, HASH, fail, checkName, validVersion, validateApp, inspect, readJson, digest, planUpdate } = require('./payload.cjs');

const HOME = '.qaqr-update';
const FORMAT = 'QAQ-Revival/RollbackSlot/1';
function writeRecord(file, value) {
  const tmp = file + '.' + randomUUID();
  fs.writeFileSync(tmp, JSON.stringify(value), { flag: 'wx', flush: true });
  fs.renameSync(tmp, file);
}
function slotPath(root, job) {
  if (!/^RollbackSlot-[AB]-[a-f0-9-]{36}$/.test(job?.slot) || !validVersion(job.from) || !validVersion(job.to)
    || typeof job.pin !== 'string' || !HASH.test(job.pin)
    || (job.review !== undefined && (typeof job.review !== 'string' || !HASH.test(job.review)))) fail('badManifest');
  return path.join(root, HOME, job.slot);
}
function readState(root) {
  if (!inspect(root, HOME, true)) return { format: FORMAT };
  const state = readJson(root, HOME + '/state.json');
  if (state?.format !== FORMAT) fail('collision', HOME);
  for (const job of [state.pending, state.last, state.prior]) {
    if (!job) continue;
    slotPath(root, job);
    if (!inspect(root, HOME + '/' + job.slot, true)) fail('badManifest');
  }
  return state;
}
function save(root, state) {
  writeRecord(path.join(root, HOME, 'state.json'), state);
}
function newSlot(root, from, to) {
  const state = readState(root);
  if (state.pending) fail('interrupted');
  if (!inspect(root, HOME, true)) {
    fs.mkdirSync(path.join(root, HOME));
    save(root, state);
  }
  const letter = state.last?.slot.startsWith('RollbackSlot-A-') ? 'B' : 'A';
  const slot = 'RollbackSlot-' + letter + '-' + randomUUID();
  fs.mkdirSync(path.join(root, HOME, slot));
  return { from, to, slot };
}
function journal(root, job) {
  const dir = slotPath(root, job);
  const data = readJson(dir, 'changes.json');
  if (data?.slot !== job.slot || data.from !== job.from || data.to !== job.to || data.pin !== job.pin
    || data.review !== job.review || !Array.isArray(data.changes) || !inspect(dir, 'backup', true)) fail('badManifest');
  const seen = new Set();
  for (const { name, before, after } of data.changes) {
    if (name === RECEIPT) {
      if (!job.review || !before || after !== null) fail('badManifest');
    } else if (name !== INSTALLED) checkName(name);
    if (seen.has(name.toLowerCase()) || (!before && !after)
      || ![before, after].every(h => h === null || (typeof h === 'string' && HASH.test(h)))) fail('badManifest');
    seen.add(name.toLowerCase());
  }
  return data.changes;
}
function assertPending(state, job) {
  if (!job || state.pending?.slot !== job.slot) fail('interrupted');
}
async function dryRun(root, job, signal) {
  const dir = slotPath(root, job);
  if (!inspect(root, HOME + '/' + job.slot + '/payload', true)) fail('badManifest');
  return planUpdate(root, path.join(dir, 'payload'), job, signal);
}

// Backup and journal must both be complete before the first live file changes. An interrupted
// rename leaves each file in exactly its old or its new state, so undo can safely run again.
async function begin(root, job) {
  const state = readState(root);
  if (state.pending || job.slot === state.last?.slot || job.slot === state.prior?.slot) fail('interrupted');
  const { changes, unchanged, review } = await dryRun(root, job);
  if (job.review !== review) fail('previewChanged');
  const dir = slotPath(root, job), backup = path.join(dir, 'backup');
  fs.mkdirSync(backup);
  for (const { name, before } of changes) {
    if (!before) continue;
    const target = path.join(backup, name);
    inspect(root, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.copyFileSync(path.join(root, name), target, fs.constants.COPYFILE_EXCL);
    if (await digest(backup, name) !== before) fail('collision', name);
  }
  fs.copyFileSync(path.join(dir, 'payload', RELEASE), path.join(dir, 'payload', INSTALLED), fs.constants.COPYFILE_EXCL);
  // The preview verified these files. They won't be moved and aren't part of the backup.
  for (const name of unchanged) fs.unlinkSync(path.join(dir, 'payload', name));
  writeRecord(path.join(dir, 'changes.json'), { ...job, changes });
  save(root, { ...state, pending: { ...job, phase: 'applying', worker: process.pid } });
}
async function replace(root, source, { name, before, after }, undo) {
  const expected = undo ? after : before, wanted = undo ? before : after;
  const current = await digest(root, name);
  if (undo && current === wanted) return;
  if (current !== expected) fail('collision', name);
  if (current === wanted) return;
  const target = path.join(root, name);
  if (!wanted) {
    fs.unlinkSync(target);
    return;
  }
  if (await digest(source, name) !== wanted) fail('checksum', name);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  if (!expected && inspect(root, name)) fail('collision', name);
  fs.renameSync(path.join(source, name), target);
}
async function apply(root, job) {
  const state = readState(root);
  assertPending(state, job);
  if (state.pending.phase !== 'applying') fail('interrupted');
  const dir = slotPath(root, job);
  const source = path.join(dir, 'payload');
  for (const change of journal(root, job)) await replace(root, source, change, false);
  validateApp(root, job.to);
  removeEmptyFolders(source);
  state.pending.phase = 'starting';
  save(root, state);
}
function confirm(root, job) {
  const state = readState(root);
  if (!state.pending && state.last?.slot === job.slot) return;
  assertPending(state, job);
  if (state.pending.phase !== 'starting') fail('interrupted');
  validateApp(root, job.to);
  save(root, {
    format: FORMAT, prior: state.last, last: { slot: job.slot, from: job.from, to: job.to, pin: job.pin, review: job.review },
    result: { status: 'installed', version: job.to }
  });
  return state.prior;
}
async function checkRestore(root, job, signal) {
  const dir = slotPath(root, job);
  const changes = journal(root, job);
  for (const { name, before, after } of changes) {
    signal?.throwIfAborted();
    const current = await digest(root, name, signal);
    if (current === before) continue;
    if (current !== after) fail('collision', name);
    if (before && await digest(path.join(dir, 'backup'), name, signal) !== before) fail('checksum', name);
  }
  return changes;
}
async function restore(root, slot, reason = 'restored') {
  const state = readState(root);
  const job = state.pending || state.last;
  if (!job || job.slot !== slot) return false;
  const manual = !state.pending || job.phase === 'restoring';
  if (!state.pending) validateApp(root, job.to);
  const changes = await checkRestore(root, job);
  state.pending = { ...job, phase: manual ? 'restoring' : 'reverting', worker: process.pid };
  save(root, state);
  const backup = path.join(slotPath(root, job), 'backup');
  for (const change of changes.reverse()) await replace(root, backup, change, true);
  validateApp(root, job.from);
  save(root, {
    format: FORMAT, last: manual ? state.prior : state.last, prior: manual ? null : state.prior,
    retired: job,
    result: { status: manual ? 'restored' : reason, version: job.from }
  });
  return true;
}
function failure(root, code) {
  const state = readState(root);
  save(root, { ...state, result: { status: 'failed', code } });
}

function removeEmptyFolders(dir) {
  try {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.isDirectory() && !entry.isSymbolicLink()) removeEmptyFolders(path.join(dir, entry.name));
    }
    fs.rmdirSync(dir);
  } catch { /* Leave non-empty or locked directories alone. */ }
}
// Retiring a slot must never recursively erase unrecognized files placed beside backups.
async function retire(root, job) {
  if (!job) return;
  const state = readState(root);
  if ([state.pending, state.last, state.prior].some(active => active?.slot === job.slot)) return;
  const dir = slotPath(root, job);
  if (!inspect(root, HOME + '/' + job.slot, true)) return;
  const owned = readJson(dir, 'engine.json');
  const files = new Map();
  for (const [name, hash] of Object.entries(owned)) {
    if (!/^(?:Recover\.cmd|engine\/[\w.-]+\.(?:exe|cjs|dll|bin|dat))$/.test(name) || !HASH.test(hash)) fail('badManifest');
    files.set(name, hash);
  }
  if (inspect(dir, 'changes.json')) {
    for (const { name, before, after } of journal(root, job)) {
      if (before) files.set('backup/' + name, before);
      if (after) files.set('payload/' + name, after);
    }
  }
  for (const [name, hash] of files) {
    if (await digest(dir, name) === hash) fs.unlinkSync(path.join(dir, name));
  }
  for (const name of ['engine.json', 'changes.json']) if (inspect(dir, name)) fs.unlinkSync(path.join(dir, name));
  for (const name of ['backup', 'payload', 'engine']) if (inspect(dir, name, true)) removeEmptyFolders(path.join(dir, name));
  try { fs.rmdirSync(dir); } catch { /* Keep any unrelated files. */ }
}

module.exports = { HOME, readState, writeRecord, newSlot, slotPath, dryRun, begin, apply, confirm, checkRestore, restore, failure, retire };
