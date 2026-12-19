const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { migrateLegacyNative } = require('../app/src/main/games/endfield/efmr-migration.cjs');
const store = require('../app/src/main/mods/store.cjs');
const legacyNative = Buffer.concat([Buffer.from('native'), Buffer.from('QAQ-Revival/EF-Vulkan-Libs', 'utf16le')]);
const silent = { info() {}, warn() {} };

function fixture(t) {
  const base = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(base, { recursive: true });
  const work = fs.mkdtempSync(path.join(base, 'efmr-migration-'));
  const override = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = path.join(work, 'data');
  t.after(() => {
    store.close();
    if (override === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = override;
    assert.equal(path.dirname(work), base);
    fs.rmSync(work, { recursive: true, force: true });
  });
  const write = (relative, value = 'x') => { const file = path.join(work, relative); fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); return file; };
  const efmiRoot = path.join(work, 'data/XXMI/EFMI'), efmiMods = path.join(efmiRoot, 'Mods'), efmrRoot = path.join(work, 'data/EFMR');
  write('data/XXMI/EFMI/d3d11.dll', legacyNative);
  write('data/XXMI/EFMI/d3dx_user.ini', 'shared');
  write('data/XXMI/EFMI/ef-vulkan-uid.ini', '[uid]\nmenu=hide\n');
  write('data/XXMI/EFMI/ef-vulkan-user.ini', '[Constants]\n$\\pack\\hair = 4\n');
  write('data/XXMI/EFMI/ef-vulkan-hdr.ini', '[hdr]\nenabled=on\n');
  write('data/EFMR/efmr-hdr.ini', '[hdr]\nenabled=off\n');
  for (const relative of ['洛茜/Pack/body.ini', '洛茜/Pack/sub/part.efvk', 'Lib/Shared/lib.ini', '洛茜/DISABLED_Old/old.ini', 'DISABLED_Char/X/x.ini',
    '.hidden/Y/y.ini', '洛茜/.staging/s.ini', '洛茜/Taken/mine.ini']) write(path.join('data/XXMI/EFMI/Mods', relative));
  write('data/XXMI/EFMI/Mods/洛茜/readme.txt');
  write('data/EFMR/Mods/洛茜/Taken/theirs.ini');
  const calls = [];
  let done = false, running = false, restoreFails = true;
  const options = (extra = {}) => ({
    efmiRoot, efmiMods, efmrRoot, log: silent,
    assertStopped: async () => { if (running) throw Error('game running'); },
    install: async () => { calls.push('install'); fs.mkdirSync(efmrRoot, { recursive: true }); fs.writeFileSync(path.join(efmrRoot, 'efmr.dll'), 'efmr'); },
    restoreDx11: async () => {
      calls.push('dx11');
      if (restoreFails) throw Error('XXMI is not set up');
      fs.writeFileSync(path.join(efmiRoot, 'd3d11.dll'), 'DX11');
    },
    isDone: () => done,
    finish: () => { calls.push('current'); done = true; },
    ...extra
  });
  return { work, efmiRoot, efmiMods, efmrRoot, write, calls, options, setRunning: value => { running = value; }, setRestoreFails: value => { restoreFails = value; } };
}
const exists = (root, relative) => fs.existsSync(path.join(root, relative));

test('a user of the native runtime in EFMI moves to EFMR with the enabled Mods, the settings and what QAQR keeps per Mod', async t => {
  const f = fixture(t);
  store.set(store.owner(path.join(f.efmiMods, '洛茜/Pack')), 'selection', 'cover.png');
  const result = await migrateLegacyNative(f.options());
  assert.deepEqual([result.migrated, result.restored, result.mods.sort()], [true, false, ['Lib/Shared', '洛茜/Pack']]);
  assert.deepEqual(f.calls, ['install', 'current', 'dx11'], 'EFMR becomes current even while EFMI keeps the old DLL');
  for (const relative of ['Mods/洛茜/Pack/body.ini', 'Mods/洛茜/Pack/sub/part.efvk', 'Mods/Lib/Shared/lib.ini', 'Mods/洛茜/Taken/theirs.ini']) assert.ok(exists(f.efmrRoot, relative), relative);
  for (const relative of ['Mods/洛茜/DISABLED_Old/old.ini', 'Mods/DISABLED_Char/X/x.ini', 'Mods/.hidden/Y/y.ini', 'Mods/洛茜/.staging/s.ini',
    'Mods/洛茜/Taken/mine.ini', 'Mods/洛茜/readme.txt', 'd3dx_user.ini']) assert.ok(exists(f.efmiRoot, relative), relative);
  assert.ok(!exists(f.efmiRoot, 'Mods/洛茜/Pack'));
  assert.equal(store.get(store.owner(path.join(f.efmrRoot, 'Mods/洛茜/Pack')), 'selection'), 'cover.png');
  // Settings move under EFMR's names; one EFMR already has stays.
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'efmr-uid.ini'), 'utf8'), '[uid]\nmenu=hide\n');
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'efmr-user.ini'), 'utf8'), '[Constants]\n$\\pack\\hair = 4\n');
  assert.ok(!exists(f.efmiRoot, 'ef-vulkan-uid.ini') && !exists(f.efmiRoot, 'ef-vulkan-user.ini'));
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'efmr-hdr.ini'), 'utf8'), '[hdr]\nenabled=off\n');
  assert.ok(exists(f.efmiRoot, 'ef-vulkan-hdr.ini'));
  // The values EFMI saved are the base the runtime's own file overlays, so EFMR keeps a copy of them.
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'd3dx_user.ini'), 'utf8'), 'shared');

  // The next start only retries what is left: the DX11 runtime.
  f.calls.length = 0;
  f.write('data/XXMI/EFMI/Mods/洛茜/Later/later.ini');
  f.setRestoreFails(false);
  assert.deepEqual(await migrateLegacyNative(f.options()), { migrated: true, mods: [], restored: true });
  assert.deepEqual(f.calls, ['dx11']);
  assert.ok(exists(f.efmiRoot, 'Mods/洛茜/Later'), 'a Mod added after the move is EFMI\'s');
  f.calls.length = 0;
  assert.deepEqual(await migrateLegacyNative(f.options()), { migrated: false });
  assert.deepEqual(f.calls, []);
});

test('a running game leaves everything for the next start, and a Mod whose saves cannot move stays in EFMI', async t => {
  const f = fixture(t);
  f.setRunning(true);
  await assert.rejects(migrateLegacyNative(f.options()), /game running/);
  assert.deepEqual(f.calls, []);
  assert.ok(exists(f.efmiRoot, 'Mods/洛茜/Pack/body.ini') && exists(f.efmiRoot, 'ef-vulkan-uid.ini'));
  f.setRunning(false);
  const result = await migrateLegacyNative(f.options({
    relocate: ({ fromDir }) => { if (fromDir.endsWith('Pack')) throw Error('database locked'); }
  }));
  assert.deepEqual(result.mods, ['Lib/Shared']);
  assert.ok(exists(f.efmiRoot, 'Mods/洛茜/Pack/body.ini'));
  assert.ok(!exists(f.efmrRoot, 'Mods/洛茜/Pack'));
});

test('EFMR as a default nobody picked gives way to EFMI on a GPU that is known not to be NVIDIA', () => {
  const { fallsBackToEfmi } = require('../app/src/main/games/endfield/efmr-migration.cjs');
  assert.equal(fallsBackToEfmi({ current: 'efmr', vendor: 'other' }), true);
  assert.equal(fallsBackToEfmi({ current: 'efmr', vendor: 'nvidia' }), false);
  assert.equal(fallsBackToEfmi({ current: 'efmr', vendor: 'unknown' }), false);
  assert.equal(fallsBackToEfmi({ current: 'efmr', picked: true, vendor: 'other' }), false);
  assert.equal(fallsBackToEfmi({ current: 'efmi', vendor: 'other' }), false);
});
