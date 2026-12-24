const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const Module = require('node:module');
const test = require('node:test');
const shelves = require('../app/src/main/characters/shelves.cjs');

test('the external script never judges a library it does not know, and gets the folder of the loader in use', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-devkit-')), script = path.join(root, 'batch_cloud_ops.py');
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.writeFileSync(script, '');
  const mods = path.join(root, 'EFMR/Mods'), handlers = new Map(), started = [], status = { batchScriptPath: script, config: {} };
  fs.mkdirSync(mods, { recursive: true });
  const stubs = {
    electron: { ipcMain: { handle: (name, action) => handlers.set(name, action) } },
    child_process: { spawn: (_python, args) => { started.push(args); return { pid: 1, stdout: { on() {} }, stderr: { on() {} }, on() {} }; } },
    '../games/settings.cjs': { getModsPath: id => id === 'endfield' ? mods : '' },
    './access.cjs': { requireDevKitUnlocked: () => ({ success: true, status }) }
  };
  const load = Module._load, file = require.resolve('../app/src/main/developer/cloud.cjs');
  Module._load = function (name, parent, ...rest) {
    return parent?.filename === file && Object.hasOwn(stubs, name) ? stubs[name] : parent?.filename === file && /^\.\.?\//.test(name) && !/i18n|shelves/.test(name) ? {} : load.call(this, name, parent, ...rest);
  };
  t.after(() => { Module._load = load; delete require.cache[file]; });
  require(file).registerIpc();
  const run = mode => handlers.get('dev:batch-cloud-op')({ sender: { send() {} } }, { mode, gameId: 'endfield' });
  const log = console.log;
  console.log = () => {};
  t.after(() => { console.log = log; });

  assert.equal((await run('detect-ghosts')).success, true);
  assert.equal(started[0][started[0].indexOf('--mods-dir') + 1], mods);
  shelves.writeMarker(mods);
  assert.equal((await run('detect-ghosts')).success, false);
  assert.equal(started.length, 1);
  assert.equal((await run('check-links')).success, true);
  status.config.libraryLayout = shelves.LAYOUT;
  assert.equal((await run('detect-ghosts')).success, true);
  // Cut off while folders were on their way: even a script that knows the layout would miss some.
  fs.mkdirSync(path.join(mods, shelves.SORTING));
  assert.equal((await run('detect-ghosts')).success, false);
});
