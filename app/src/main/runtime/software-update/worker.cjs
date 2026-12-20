'use strict';

// Also runs as a private Electron-in-Node-mode copy, outside the payload being replaced.
const fs = require('node:fs');
const path = require('node:path');
const { spawn, execFile } = require('node:child_process');
const { promisify } = require('node:util');
const { setTimeout: delay } = require('node:timers/promises');
const { EXE, inspect, fail, checkSpace, digest } = require('./payload.cjs');
const { HOME, slotPath, readState, begin, apply, restore, failure, writeRecord } = require('./transaction.cjs');
const RUNTIME = [EXE, 'ffmpeg.dll', 'icudtl.dat', 'v8_context_snapshot.bin', 'snapshot_blob.bin'];
const SCRIPTS = ['worker.cjs', 'transaction.cjs', 'payload.cjs', 'receipt.cjs'];
const SWITCH = '--qaqr-update=';

function alive(pid) {
  if (!Number.isSafeInteger(pid) || pid <= 0) return false;
  try { process.kill(pid, 0); return true; }
  catch (error) { return error.code !== 'ESRCH'; }
}
async function managerRunning(root) {
  // The launcher can hand off to a randomly named child. Check this installation only.
  const script = [
    "$ErrorActionPreference = 'Stop'",
    "$paths = Get-Process | Where-Object { $_.ProcessName -match '^(QAQ-Revival|[a-z][a-f0-9]{8,24})$' }",
    "foreach ($p in $paths) { if ($p.Path -and [IO.Path]::GetDirectoryName($p.Path) -eq $env:QAQR_UPDATE_ROOT) { 'busy'; break } }"
  ].join('\n');
  const { stdout } = await promisify(execFile)(
    path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', script],
    { windowsHide: true, timeout: 15000, env: { ...process.env, QAQR_UPDATE_ROOT: root } });
  return stdout.trim() !== '';
}
async function prepareWorker(root, job, backupBytes = 0, currentFiles) {
  const dir = slotPath(root, job);
  checkSpace(root, RUNTIME.reduce((size, name) => size + (inspect(root, name)?.size || 0), backupBytes));
  const engine = path.join(dir, 'engine');
  fs.mkdirSync(engine);
  const owned = {};
  for (const name of [...RUNTIME, ...SCRIPTS]) {
    const source = SCRIPTS.includes(name) ? 'resources/app/out/main/runtime/software-update/' + name : name;
    if (!inspect(root, source)) fail('badManifest', source);
    await fs.promises.copyFile(path.join(root, source), path.join(engine, name), fs.constants.COPYFILE_EXCL);
    const hash = await digest(engine, name);
    if (hash !== currentFiles.get(source)?.sha256) fail('modifiedFile', source);
    owned['engine/' + name] = hash;
  }
  // This entry point survives an interrupted replacement, including a damaged app entry point.
  fs.writeFileSync(path.join(dir, 'Recover.cmd'), [
    '@echo off', 'setlocal', 'set "ELECTRON_RUN_AS_NODE=1"', 'set "NODE_OPTIONS="',
    '"%~dp0engine\\QAQ-Revival.exe" "%~dp0engine\\worker.cjs" recover', 'if errorlevel 1 pause', ''
  ].join('\r\n'), { flag: 'wx' });
  owned['Recover.cmd'] = await digest(dir, 'Recover.cmd');
  writeRecord(path.join(dir, 'engine.json'), owned);
}
function launchWorker(root, job, mode) {
  const cwd = path.join(slotPath(root, job), 'engine');
  const child = spawn(path.join(cwd, EXE), [path.join(cwd, 'worker.cjs'), mode, String(process.pid),
    job.from, job.to, job.pin, job.review || ''], {
    cwd, detached: true, stdio: 'ignore', windowsHide: true,
    env: { ...process.env, ELECTRON_RUN_AS_NODE: '1', NODE_OPTIONS: '' }
  });
  child.on('error', () => failure(root, 'worker'));
  child.unref();
}
async function launchApp(root, job) {
  const env = { ...process.env };
  delete env.ELECTRON_RUN_AS_NODE;
  delete env.NODE_OPTIONS;
  const child = spawn(path.join(root, EXE), [SWITCH + job.slot], { env, cwd: root, detached: true, stdio: 'ignore' });
  await new Promise((resolve, reject) => child.once('spawn', resolve).once('error', reject));
  child.unref();
}
async function waitForStartup(root, job, running) {
  // An app that is slow or stuck must be allowed to exit normally before undoing anything.
  const deadline = Date.now() + 90000;
  while (readState(root).pending?.slot === job.slot) {
    if (Date.now() >= deadline && !await running(root)) return false;
    await delay(Date.now() < deadline ? 500 : 5000);
  }
  return readState(root).last?.slot === job.slot;
}
async function execute(root, job, mode, { running = managerRunning, launch = launchApp, started = waitForStartup } = {}) {
  if (await running(root)) fail('busy');
  const state = readState(root);
  if (mode === 'recover' || mode === 'restore') {
    if (state.pending && alive(state.pending.worker)) fail('busy');
    if (!await restore(root, job.slot, 'rolledBack')) fail('interrupted');
    return;
  }
  if (mode !== 'install' || state.pending) fail('interrupted');
  if (state.last?.slot === job.slot) return;
  await begin(root, job);
  try {
    if (await running(root)) fail('busy');
    await apply(root, job);
    await launch(root, job);
    if (!await started(root, job, running)) fail('startup');
  } catch (error) {
    // The app may have confirmed just as the watchdog timed out.
    if (readState(root).pending?.slot !== job.slot) return;
    if (await running(root)) fail('busy');
    await restore(root, job.slot, 'rolledBack');
  }
}
async function main() {
  process.noAsar = true;
  const dir = path.dirname(__dirname), root = path.dirname(path.dirname(dir));
  const [mode, pid, from, to, pin, review] = process.argv.slice(2);
  if (path.basename(path.dirname(dir)) !== HOME || path.basename(__dirname) !== 'engine') fail('unsafePath');
  const slot = path.basename(dir);
  while (alive(Number(pid))) await delay(300);
  try {
    await execute(root, { slot, from, to, pin, review: review || undefined }, mode);
  } catch (error) {
    failure(root, error.code || 'worker');
    throw error;
  }
}
if (require.main === module) main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
module.exports = { SWITCH, alive, prepareWorker, launchWorker, execute, RUNTIME, SCRIPTS };
