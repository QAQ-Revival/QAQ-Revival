const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { createEfmrService, gameArguments } = require('../app/src/main/games/endfield/efmr.cjs');
const { createComponentPackages } = require('../app/src/main/install/component-packages.cjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const mark = Buffer.from('QAQ-Revival/EFMR', 'utf16le');
function runtime(revision, extra = '') {
  const info = Buffer.alloc(24);
  info.writeUInt32LE(0xfeef04bd);
  info.writeUInt32LE(0x10000, 4);
  info.writeUInt32LE(0x10001, 8);
  info.writeUInt32LE(revision, 12);
  return Buffer.concat([Buffer.from('efmr ' + extra), mark, info]);
}

// An EFMR package in the installation, a data folder and a game, all synthetic. The loader is a stand-in that
// answers through loader-status.json as EFMRLoader does.
function fixture(t, { present = { vendor: 'nvidia', gpu: 'NVIDIA RTX' }, answer = request => ({ request, state: 'loaded', pid: 42, error: 0 }) } = {}) {
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-efmr-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), temporary); fs.rmSync(root, { recursive: true, force: true }); });
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); return file; };
  const app = path.join(root, 'app'), efmrRoot = path.join(root, 'data/EFMR');
  const contents = { 'efmr.dll': runtime(5), 'EFMRLoader.exe': 'loader', 'd3dx.ini': '[Include]\n', 'Core/EFMI/main.ini': 'core', LICENSE: 'MIT' };
  function pack(files, commit = 'c'.repeat(40)) {
    const directory = path.join(app, 'local-components/efmr');
    fs.rmSync(directory, { recursive: true, force: true });
    for (const [relative, bytes] of Object.entries(files)) write(path.join(directory, relative), bytes);
    write(path.join(directory, 'component.json'), JSON.stringify({ source: 'https://github.com/QAQ-Revival/EFMR', sourceCommit: commit, sourceDirty: false,
      version: '1.1.0.5', backend: 'vulkan-native', vendor: 'nvidia', activityProtocol: 1, runtime: 'efmr.dll', loader: 'EFMRLoader.exe',
      files: Object.fromEntries(Object.entries(files).map(([relative, bytes]) => [relative, sha(Buffer.from(bytes))])) }));
  }
  pack(contents);
  const gamePath = write(path.join(root, 'game/Endfield.exe'), 'Synthetic game, never executed');
  const componentPackage = createComponentPackages({ roots: [app], storeRoot: path.join(root, 'data/Components'), fetch: async () => Response.json([]) })('efmr');
  const started = [];
  let running = false, clock = 0;
  const service = createEfmrService({
    root: efmrRoot, componentPackage,
    resolveGame: () => ({ gamePath }),
    readPresent: async () => present,
    assertStopped: async () => { if (running) throw Error('game running'); },
    startLoader: async (executable, cwd, args) => {
      started.push({ executable, cwd, args });
      const request = args[args.indexOf('--request') + 1], state = answer(request);
      if (state?.start) return state.start;
      if (state) write(path.join(efmrRoot, 'loader-status.json'), JSON.stringify(state));
      return { success: true };
    },
    sleep: async ms => { clock += ms; },
    now: () => clock
  });
  return { root, efmrRoot, gamePath, contents, pack, service, write, started, setRunning: value => { running = value; } };
}

test('installing copies the package, keeps the root configuration QAQR has added to, and tells when the files fall behind', async t => {
  const f = fixture(t);
  let state = await f.service.status();
  assert.deepEqual([state.installed, state.version, state.build, state.ready, state.uid], [false, null, null, false, null]);
  assert.deepEqual(state.checks.map(check => [check.id, check.ok]), [['game', true], ['gpu', true], ['files', false]]);
  assert.deepEqual(state.sources.native, { version: '1.1.0.5', build: 'c'.repeat(12) });
  assert.deepEqual(state.paths, { root: f.efmrRoot, mods: path.join(f.efmrRoot, 'Mods'), game: f.gamePath });
  f.setRunning(true);
  await assert.rejects(f.service.install(), /game running/);
  assert.equal(fs.existsSync(path.join(f.efmrRoot, 'efmr.dll')), false);
  f.setRunning(false);
  state = await f.service.install();
  assert.deepEqual([state.installed, state.version, state.build, state.outdated, state.ready], [true, '1.1.0.5', 'c'.repeat(12), false, true]);
  for (const [relative, bytes] of Object.entries(f.contents)) assert.deepEqual(fs.readFileSync(path.join(f.efmrRoot, relative)), Buffer.from(bytes), relative);
  assert.ok(fs.statSync(path.join(f.efmrRoot, 'Mods')).isDirectory());
  assert.deepEqual(state.options.glow, 'on');

  // QAQR's bridges add include lines to d3dx.ini; a newer package never takes them away.
  const included = '[Include]\ninclude = qaqm\\qaqm_includer.ini\n';
  f.write(path.join(f.efmrRoot, 'd3dx.ini'), included);
  f.pack({ ...f.contents, 'efmr.dll': runtime(6, 'next'), 'd3dx.ini': '[Include]\n; new default\n' }, 'd'.repeat(40));
  state = await f.service.status();
  assert.deepEqual([state.outdated, state.build, state.version], [true, null, '1.1.0.5']);
  assert.equal(state.checks.find(check => check.id === 'files').ok, false);
  await f.service.prepareLaunch();
  assert.deepEqual(fs.readFileSync(path.join(f.efmrRoot, 'efmr.dll')), runtime(6, 'next'));
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'd3dx.ini'), 'utf8'), included);
  assert.equal((await f.service.status()).build, 'd'.repeat(12));

  // Nothing to bring up to date: the game may even be running.
  f.setRunning(true);
  await f.service.prepareLaunch();
  fs.rmSync(path.join(f.efmrRoot, 'd3dx.ini'));
  f.write(path.join(f.efmrRoot, 'EFMRLoader.exe'), 'changed');
  await assert.rejects(f.service.prepareLaunch(), /game running/);
  f.setRunning(false);
  await f.service.prepareLaunch();
  assert.equal(fs.readFileSync(path.join(f.efmrRoot, 'd3dx.ini'), 'utf8'), '[Include]\n; new default\n');
});

test('EFMR runs on NVIDIA only, and an unknown GPU is reported as not confirmed', async t => {
  for (const [present, ok] of [[{ vendor: 'other', gpu: 'Radeon' }, false], [{ vendor: 'unknown' }, false], [{ vendor: 'nvidia' }, true]]) {
    const f = fixture(t, { present });
    assert.equal((await f.service.status()).checks.find(check => check.id === 'gpu').ok, ok, present.vendor);
  }
});

test('a launch hands the game, the runtime, a request and the game\'s own words to the loader and waits for it', async t => {
  const f = fixture(t);
  await f.service.install();
  const launchParent = f.write(path.join(f.root, 'launcher/Games.exe'), 'parent');
  assert.deepEqual(await f.service.launch({ gamePath: f.gamePath, launchParent, args: ['-force-d3d11', '-popupwindow', 'a b'] }), { success: true, pid: 42 });
  const [{ executable, cwd, args }] = f.started;
  assert.equal(executable, path.join(f.efmrRoot, 'EFMRLoader.exe'));
  assert.equal(cwd, f.efmrRoot);
  const request = args[args.indexOf('--request') + 1];
  assert.match(request, /^[0-9a-f-]{1,64}$/);
  assert.deepEqual(args, ['--game', f.gamePath, '--dll', path.join(f.efmrRoot, 'efmr.dll'), '--request', request, '--launch', launchParent,
    '--arg', '-popupwindow', '--arg', 'a b']);
  await f.service.launch({ gamePath: f.gamePath });
  assert.equal(f.started[1].args.includes('--launch'), false, 'the Steam build starts directly');
  assert.deepEqual(gameArguments(['-FORCE-VULKAN', '-force-d3d12', '-x']), ['-x']);
});

test('a loader that fails, lacks rights, answers for another request or never answers fails the launch', async t => {
  const answers = [
    [request => ({ request, state: 'error', pid: 0, error: 740 }), /管理员|administrator/i],
    [request => ({ request, state: 'error', pid: 0, error: 87 }), /87/],
    [() => ({ request: 'other', state: 'loaded', pid: 1, error: 0 }), /timeout/],
    [request => ({ request, state: 'starting', pid: 9, error: 0 }), /timeout/],
    [() => ({ start: { success: false, error: 'cancelled' } }), /cancelled/]
  ];
  for (const [answer, expected] of answers) {
    const f = fixture(t, { answer });
    await f.service.install();
    await assert.rejects(f.service.launch({ gamePath: f.gamePath }), expected);
  }
  const f = fixture(t);
  await f.service.install();
  await assert.rejects(f.service.launch({ gamePath: path.join(f.root, 'missing.exe') }));
  assert.equal(f.started.length, 0);
});

// The runtime's own settings files, as the native runtime read them in EFMI's folder before.
test('UID settings save only explicit changes, including during play, and need EFMR installed', async t => {
  const f = fixture(t);
  const file = path.join(f.efmrRoot, 'efmr-uid.ini');
  const defaults = { watermark: 'inherit', menu: 'inherit', card: 'inherit' };
  const set = (field, value) => f.service.setUid({ field, value });
  assert.equal((await f.service.status()).uid, null);
  await assert.rejects(set('card', 'hide'));
  await f.service.install();
  f.setRunning(true);
  assert.deepEqual((await f.service.status()).uid, defaults);
  await set('menu', 'inherit');
  assert.equal(fs.existsSync(file), false);
  assert.deepEqual((await set('watermark', 'hide')).uid, { ...defaults, watermark: 'hide' });
  await set('menu', 'show');
  await set('card', 'hide');
  assert.equal(fs.readFileSync(file, 'utf8'), '[uid]\r\nwatermark=hide\r\nmenu=show\r\ncard=hide\r\n');
  for (const key of Object.keys(defaults)) await set(key, 'inherit');
  assert.deepEqual((await f.service.status()).uid, defaults);
});

test('nickname controls preserve the three UID fields and refuse a file they cannot read back', async t => {
  const f = fixture(t);
  await f.service.install();
  const ids = f.write(path.join(f.efmrRoot, 'efmr-uid.ini'), '[uid]\ncard=hide\nmenu=inherit\nwatermark=show\n');
  const file = path.join(f.efmrRoot, 'efmr-names.ini');
  const set = (field, value) => f.service.setUid({ field, value });
  assert.deepEqual((await f.service.status()).names, { card: 'inherit', menu: 'inherit' });
  assert.deepEqual((await set('menuName', 'hide')).names, { card: 'inherit', menu: 'hide' });
  assert.deepEqual((await set('cardName', 'show')).names, { card: 'show', menu: 'hide' });
  assert.equal(fs.readFileSync(ids, 'utf8'), '[uid]\ncard=hide\nmenu=inherit\nwatermark=show\n');
  const initial = '\uFEFF[names]\n# local\ncard=show\nmenu = hide\n';
  f.write(file, initial);
  await set('allNames', 'inherit');
  assert.equal(fs.readFileSync(file, 'utf8'), initial.replace('show', 'inherit').replace('hide', 'inherit'));
  f.write(file, initial + 'menu=hide\n');
  await assert.rejects(set('menuName', 'show'), /efmr-names\.ini/);
  const state = await set('menu', 'show');
  assert.equal(state.names.readOnly, true);
  assert.equal(state.uid.menu, 'show');
});

test('feature options offer every switch and preserve unrelated keys, comments and saved variables', async t => {
  const f = fixture(t);
  await f.service.install();
  const file = path.join(f.efmrRoot, 'efmr-options.ini');
  const user = f.write(path.join(f.efmrRoot, 'efmr-user.ini'), '[Constants]\n$scale=1.25\n');
  const save = (field, value) => f.service.setOption({ field, value });
  const defaults = { glow: 'on', rain: 'on', menu: 'on', translucency: 'on', hud_key: 'off', proportions: 'on', no_fade: 'on', radial_blur: 'on', lod0: 'on', block_log_upload: 'on' };
  assert.deepEqual((await f.service.status()).options, defaults);
  for (const [key, value] of [['glow', 'hide'], ['hud_key', 'f10'], ['unknown', 'on'], ['menu', 'F7']]) await assert.rejects(save(key, value));
  assert.equal(fs.existsSync(file), false);
  await save('hud_key', 'f7');
  assert.deepEqual((await save('lod0', 'off')).options, { ...defaults, lod0: 'off', hud_key: 'f7' });
  assert.deepEqual((await save('block_log_upload', 'off')).options, { ...defaults, lod0: 'off', block_log_upload: 'off', hud_key: 'f7' });
  const manual = '\uFEFF[native]\r\n; original setting\r\nrain = off\r\n';
  f.write(file, manual);
  await save('no_fade', 'off');
  assert.equal(fs.readFileSync(file, 'utf8'), manual + 'no_fade=off\r\n');
  await save('rain', 'on');
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('rain = off', 'rain = on') + 'no_fade=off\r\n');
  for (const invalid of [manual + 'rain=on', manual + 'extra=off', manual + 'hud_key=f10', '[native]\n', 'x'.repeat(4097)]) {
    f.write(file, invalid);
    assert.deepEqual((await f.service.status()).options, { readOnly: true });
    await assert.rejects(save('glow', 'off'), /efmr-options\.ini/);
    assert.equal(fs.readFileSync(file, 'utf8'), invalid);
  }
  assert.equal(fs.readFileSync(user, 'utf8'), '[Constants]\n$scale=1.25\n');
});

test('UID edits refuse unknown, malformed or oversized files and reset all fields in one replacement', async t => {
  const f = fixture(t);
  await f.service.install();
  const file = path.join(f.efmrRoot, 'efmr-uid.ini');
  const edit = () => f.service.setUid({ field: 'menu', value: 'hide' });
  for (const change of [undefined, { field: 'name', value: 'hide' }, { field: 'menu', value: 'yes' }, { field: 'all', value: 'show' }]) {
    await assert.rejects(f.service.setUid(change));
  }
  const manual = '\uFEFF[uid]\n; preserved\ncard = show\nmenu = inherit\nwatermark = hide\n';
  for (const source of ['', manual + 'unknown=inherit\n', manual + 'card=show\n', Buffer.from(manual, 'utf16le')]) {
    f.write(file, source);
    assert.deepEqual((await f.service.status()).uid, { readOnly: true });
    await assert.rejects(edit(), /efmr-uid\.ini/);
    assert.deepEqual(fs.readFileSync(file), Buffer.from(source));
  }
  f.write(file, manual);
  assert.deepEqual((await f.service.setUid({ field: 'all', value: 'inherit' })).uid, { watermark: 'inherit', menu: 'inherit', card: 'inherit' });
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('card = show', 'card = inherit').replace('watermark = hide', 'watermark = inherit'));
  const prefix = '\uFEFF[uid]\r\nwatermark=inherit\r\nmenu=hide\r\ncard=show\r\n# 保留注释\r\n;';
  const sized = size => prefix + 'x'.repeat(size - Buffer.byteLength(prefix));
  f.write(file, sized(4093));
  assert.equal((await f.service.setUid({ field: 'menu', value: 'inherit' })).uid.menu, 'inherit');
  assert.equal(fs.statSync(file).size, 4096);
  f.write(file, sized(4094));
  await assert.rejects(f.service.setUid({ field: 'menu', value: 'inherit' }), /4096/);
  assert.equal(fs.readFileSync(file, 'utf8'), sized(4094));
});

test('the runtime summary reads EFMR\'s own log and compares it with the installed build', async t => {
  const f = fixture(t);
  assert.deepEqual(await f.service.runtime(), { success: false });
  await f.service.install();
  f.write(path.join(f.efmrRoot, 'efmr.log'), 'EFMR ready 1.1.0.5 cccccccccccc\nprivate test data\n' +
    'scripts=7553 instructions=1 selectors=2 callbacks=3 compute_family=2 nativeEntries=26 fallbackPacks=0\n' +
    'HDR output off layer=device: disabled in efmr-hdr.ini\n');
  const result = await f.service.runtime();
  assert.equal(result.success, true);
  assert.equal(result.runtime.comparison, 'match');
  assert.equal(result.runtime.scripts.nativeEntries, 26);
  assert.deepEqual(result.runtime.hdr, { state: 'off', reason: 'disabled' });
  assert.ok(!JSON.stringify(result).includes('private test data'));
});
