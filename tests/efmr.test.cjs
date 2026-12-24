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
  const defaults = { glow: 'on', rain: 'on', menu: 'on', menu_only: 'off', translucency: 'on', hud_key: 'off', mods_key: 'f11', texture_max_size: 'off',
    proportions: 'on', no_fade: 'on', radial_blur: 'on', lod0: 'on', block_log_upload: 'on' };
  assert.deepEqual((await f.service.status()).options, defaults);
  for (const [key, value] of [['glow', 'hide'], ['hud_key', 'f10'], ['hud_key', 'f11'], ['unknown', 'on'], ['menu', 'F7'], ['mods_key', 'f10'],
    ['mods_key', 'on'], ['texture_max_size', '512'], ['texture_max_size', 'on'], ['texture_max_size', 1024], ['menu_only', 'f7']]) await assert.rejects(save(key, value));
  assert.equal(fs.existsSync(file), false);
  await save('hud_key', 'f7');
  // The two shortcuts never share a key, in either direction.
  await assert.rejects(save('mods_key', 'f7'));
  await save('mods_key', 'f8');
  await assert.rejects(save('hud_key', 'f8'));
  await save('texture_max_size', '2048');
  assert.match(fs.readFileSync(file, 'utf8'), /^\[native\]\r\nhud_key=f7\r\nmods_key=f8\r\ntexture_max_size=2048\r\nglow=on\r\n/);
  await save('mods_key', 'off');
  await save('hud_key', 'f8');
  const picked = { hud_key: 'f8', mods_key: 'off', texture_max_size: '2048' };
  assert.deepEqual((await save('lod0', 'off')).options, { ...defaults, ...picked, lod0: 'off' });
  assert.deepEqual((await save('block_log_upload', 'off')).options, { ...defaults, ...picked, lod0: 'off', block_log_upload: 'off' });
  assert.equal((await save('menu_only', 'on')).options.menu_only, 'on');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\nmenu_only=on\r\n/);
  const manual = '\uFEFF[native]\r\n; original setting\r\nrain = off\r\n';
  f.write(file, manual);
  await save('no_fade', 'off');
  assert.equal(fs.readFileSync(file, 'utf8'), manual + 'no_fade=off\r\n');
  await save('rain', 'on');
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('rain = off', 'rain = on') + 'no_fade=off\r\n');
  for (const invalid of [manual + 'rain=on', manual + 'extra=off', manual + 'hud_key=f10', manual + 'mods_key=f12', manual + 'texture_max_size=512',
    '[native]\n', 'x'.repeat(4097)]) {
    f.write(file, invalid);
    assert.deepEqual((await f.service.status()).options, { readOnly: true });
    await assert.rejects(save('glow', 'off'), /efmr-options\.ini/);
    assert.equal(fs.readFileSync(file, 'utf8'), invalid);
  }
  assert.equal(fs.readFileSync(user, 'utf8'), '[Constants]\n$scale=1.25\n');
});

test('the squad outline options show and write only for runtimes that read them, as the runtime parses them', t => {
  const { nativeOptions, setNativeOption } = require('../app/src/main/games/endfield/native-settings.cjs');
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-outline-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  const outline = { outline: 'off', outline_key: 'off', outline_color: 'FFFFFF', outline_width: '0.06' };
  // A runtime before 1.1.0.256 sees none of them, gets none of them written, and a fresh file holds none of them.
  assert.equal(nativeOptions(root, '1.1.0.255').outline, undefined);
  assert.throws(() => setNativeOption(root, { field: 'outline', value: 'on' }, '1.1.0.255'));
  setNativeOption(root, { field: 'glow', value: 'off' }, '1.1.0.255');
  assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /outline/);
  assert.deepEqual(Object.fromEntries(Object.entries(nativeOptions(root, '1.1.0.256')).filter(([key]) => key.startsWith('outline'))), outline);
  for (const [field, value] of [['outline', 'yes'], ['outline_key', 'f11'], ['outline_key', 'f10'], ['outline_color', 'FFF'], ['outline_color', '#FFFFFF'],
    ['outline_color', 'GGGGGG'], ['outline_width', '0'], ['outline_width', '1.01'], ['outline_width', '-0.5'], ['outline_width', 0.1]]) {
    assert.throws(() => setNativeOption(root, { field, value }, '1.1.0.256'), `${field}=${value}`);
  }
  for (const [field, value] of [['outline', 'on'], ['outline_color', 'ff8800'], ['outline_width', '1'], ['outline_width', '0.125']]) {
    setNativeOption(root, { field, value }, '1.1.0.256');
  }
  assert.match(fs.readFileSync(file, 'utf8'), /\r\noutline=on\r\noutline_color=ff8800\r\noutline_width=0\.125\r\n$/);
  assert.deepEqual([nativeOptions(root, '1.1.0.300').outline_color, nativeOptions(root, '1.1.0.300').outline_width], ['ff8800', '0.125']);
  // The runtime itself saves the switch from 1.1.0.278. That is a trait of the runtime, not an option to write.
  assert.deepEqual([nativeOptions(root, '1.1.0.277').outline_saved, nativeOptions(root, '1.1.0.278').outline_saved], [undefined, true]);
  assert.throws(() => setNativeOption(root, { field: 'outline_saved', value: 'on' }, '1.1.0.278'));
  // An older runtime keeps the keys already in the file untouched while other options change.
  setNativeOption(root, { field: 'rain', value: 'off' }, '1.1.0.255');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\nrain=off\r\n[^]*\r\noutline=on\r\noutline_color=ff8800\r\noutline_width=0\.125\r\n$/);
  // The three shortcuts never share a key, whichever is set last.
  setNativeOption(root, { field: 'hud_key', value: 'f7' }, '1.1.0.256');
  setNativeOption(root, { field: 'mods_key', value: 'f8' }, '1.1.0.256');
  for (const value of ['f7', 'f8']) assert.throws(() => setNativeOption(root, { field: 'outline_key', value }, '1.1.0.256'), /另一个快捷键/);
  setNativeOption(root, { field: 'outline_key', value: 'f9' }, '1.1.0.256');
  assert.throws(() => setNativeOption(root, { field: 'hud_key', value: 'f9' }, '1.1.0.256'));
  assert.throws(() => setNativeOption(root, { field: 'mods_key', value: 'f9' }, '1.1.0.256'));
  // Without the outline in view the old pair still guards only itself.
  setNativeOption(root, { field: 'mods_key', value: 'f9' }, '1.1.0.255');
  for (const text of ['[native]\noutline_width=0\n', '[native]\noutline_color=FFFFF\n', '[native]\noutline_key=f11\n']) {
    fs.writeFileSync(file, text);
    assert.deepEqual(nativeOptions(root, '1.1.0.256'), { readOnly: true }, text);
  }
});

test('squad wetness takes off or a strength from 0 to 1, and shows and writes only for runtimes that read it', t => {
  const { nativeOptions, setNativeOption } = require('../app/src/main/games/endfield/native-settings.cjs');
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-wetness-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  const pick = values => Object.fromEntries(Object.entries(values).filter(([key]) => key.startsWith('squad_')));
  // 1.1.0.256 has the outline but not the wetness.
  assert.deepEqual(pick(nativeOptions(root, '1.1.0.256')), {});
  assert.equal(nativeOptions(root, '1.1.0.256').outline, 'off');
  assert.throws(() => setNativeOption(root, { field: 'squad_wet', value: '1' }, '1.1.0.256'));
  setNativeOption(root, { field: 'outline', value: 'on' }, '1.1.0.256');
  assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /squad_/);
  assert.deepEqual(pick(nativeOptions(root, '1.1.0.257')), { squad_wet: 'off', squad_rain: 'off', squad_snow: 'off' });
  for (const value of ['-0.1', '1.01', '2', 'on', 'auto', '', '0,5']) {
    assert.throws(() => setNativeOption(root, { field: 'squad_rain', value }, '1.1.0.257'), value);
  }
  assert.throws(() => setNativeOption(root, { field: 'squad_rain', value: 0.5 }, '1.1.0.257'));
  // 0 forces the squad dry and is kept apart from off, which leaves it to the game.
  setNativeOption(root, { field: 'squad_wet', value: '0' }, '1.1.0.257');
  setNativeOption(root, { field: 'squad_rain', value: '1' }, '1.1.0.257');
  setNativeOption(root, { field: 'squad_snow', value: '0.35' }, '1.1.0.257');
  assert.deepEqual(pick(nativeOptions(root, '1.1.0.257')), { squad_wet: '0', squad_rain: '1', squad_snow: '0.35' });
  setNativeOption(root, { field: 'squad_wet', value: 'off' }, '1.1.0.257');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\nsquad_wet=off\r\nsquad_rain=1\r\nsquad_snow=0\.35\r\n$/);
  // An older runtime leaves the strengths in the file as they are.
  setNativeOption(root, { field: 'glow', value: 'off' }, '1.1.0.256');
  assert.match(fs.readFileSync(file, 'utf8'), /squad_rain=1\r\nsquad_snow=0\.35\r\n$/);
  assert.equal(nativeOptions(root, '1.1.0.256').squad_rain, undefined);
  for (const text of ['[native]\nsquad_wet=1.5\n', '[native]\nsquad_snow=-1\n', '[native]\nsquad_rain=on\n']) {
    fs.writeFileSync(file, text);
    assert.deepEqual(nativeOptions(root, '1.1.0.257'), { readOnly: true }, text);
  }
});

test('EFMR .263 adds a fourth independent squad weather setting without rewriting existing effects', t => {
  const { nativeOptions, setNativeOption } = require('../app/src/main/games/endfield/native-settings.cjs');
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-squad-weather-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  const fields = ['squad_rain', 'squad_wet', 'squad_wet_global', 'squad_snow'];
  const version = '1.1.0.263';
  const read = () => fs.readFileSync(file, 'utf8');
  const values = () => fields.map(name => nativeOptions(root, version)[name]);
  const save = (field, value, v = version) => setNativeOption(root, { field, value }, v);
  for (const older of ['1.1.0.257', '1.1.0.262']) {
    assert.deepEqual(fields.map(name => nativeOptions(root, older)[name]), ['off', 'off', undefined, 'off']);
    assert.throws(() => save('squad_wet_global', '0.5', older));
  }
  assert.throws(() => save('squad_wet_global', '0.5', 'unknown'));
  assert.deepEqual(values(), ['off', 'off', 'off', 'off']);
  save('squad_wet_global', 'off');
  assert.equal(fs.existsSync(file), false);
  const previous = '\uFEFF[native]\r\n; preserve\r\nsquad_wet = 0.375\r\nsquad_rain=0\r\nsquad_snow=1\r\nrain=off\r\n';
  fs.writeFileSync(file, previous);
  assert.deepEqual(values(), ['0', '0.375', 'off', '1']);
  assert.equal(read(), previous);
  for (const value of ['1', '0.625', '0', 'off']) {
    save('squad_wet_global', value);
    assert.deepEqual(values(), ['0', '0.375', value, '1']);
    assert.equal(read(), previous + 'squad_wet_global=' + value + '\r\n');
  }
  save('squad_wet_global', '0.625');
  save('squad_rain', 'off', '1.1.0.262');
  assert.equal(nativeOptions(root, '1.1.0.262').squad_wet_global, undefined);
  assert.deepEqual(values(), ['off', '0.375', '0.625', '1']);
  const before = read();
  for (const bad of ['-0.1', '1.001', 'inherit', 'on', 'NaN', 0.1]) assert.throws(() => save('squad_wet_global', bad));
  assert.equal(read(), before);
  for (const bad of ['squad_wet_global=2', 'squad_wet_global=off\nsquad_wet_global=1']) {
    const manual = previous + bad;
    fs.writeFileSync(file, manual);
    assert.deepEqual(nativeOptions(root, version), { readOnly: true });
    assert.throws(() => save('squad_wet', '0'), /efmr-options/);
    assert.equal(read(), manual);
  }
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

test('squad weather turns looks into channels and back, and several options are written together or not at all', async t => {
  const { waterState, waterValues, snowState, snowValues } = await import('../app/src/shared/efmr-weather.mjs');
  const { nativeOptions, setNativeOption } = require('../app/src/main/games/endfield/native-settings.cjs');
  const version = '1.1.0.281', start = { squad_rain: 'off', squad_wet: 'off', squad_wet_global: 'off', squad_snow: 'off' };
  for (const [mode, strength] of [['game', 1], ['dry', 1], ['still', 0.375], ['running', 0.5]])
    assert.deepEqual(waterState({ ...start, ...waterValues(start, mode, strength) }), { mode, strength });
  for (const [mode, strength] of [['game', 1], ['none', 1], ['snow', 0.25]])
    assert.deepEqual(snowState({ ...start, ...snowValues(mode, strength) }), { mode, strength });
  // Files written channel by channel show what is seen on screen: any rain makes the drops run.
  assert.deepEqual(waterState({ ...start, squad_rain: '1', squad_wet_global: '1' }), { mode: 'running', strength: 1 });
  assert.deepEqual(waterState({ ...start, squad_wet: '0.5', squad_wet_global: '0.25' }), { mode: 'still', strength: 0.5 });
  // Before 1.1.0.263 there is only one wetness channel.
  const { squad_wet_global: _, ...older } = start;
  assert.deepEqual(waterValues(older, 'still', 0.5), { squad_rain: '0', squad_wet: '0.5' });

  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-squad-look-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  fs.writeFileSync(file, '[native]\r\n; keep\r\nsquad_rain = 1\r\noutline_key=f9\r\n');
  setNativeOption(root, { values: waterValues(start, 'still', 0.5) }, version);
  const text = '[native]\r\n; keep\r\nsquad_rain = 0\r\noutline_key=f9\r\nsquad_wet=off\r\nsquad_wet_global=0.5\r\n';
  assert.equal(fs.readFileSync(file, 'utf8'), text);
  assert.equal(waterState(nativeOptions(root, version)).mode, 'still');
  for (const change of [{ values: {} }, { values: { squad_rain: '1', squad_snow: '2' } }, { values: { squad_rain: '1', nothing: 'on' } },
    { values: { outline_key: 'f8' } }, { values: { squad_rain: '1' }, field: 'glow' }])
    assert.throws(() => setNativeOption(root, change, version));
  assert.throws(() => setNativeOption(root, { values: { squad_rain: '1', squad_wet_global: '1' } }, '1.1.0.262'));
  assert.equal(fs.readFileSync(file, 'utf8'), text);
});

test('EFMR .262 squad slots inherit colour and width separately and earlier versions preserve existing overrides', t => {
  const { nativeOptions, setNativeOption } = require('../app/src/main/games/endfield/native-settings.cjs');
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-efmr-slots-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  const current = '1.1.0.262', previous = '1.1.0.261';
  const save = (field, value, version = current) => setNativeOption(root, { field, value }, version);
  const read = () => fs.readFileSync(file, 'utf8');
  const initial = nativeOptions(root, current);
  for (const slot of [1, 2, 3, 4]) {
    for (const base of ['outline_color', 'outline_width']) {
      const key = base + '_' + slot;
      assert.equal(initial[key], 'inherit');
      assert.equal(nativeOptions(root, previous)[key], undefined);
      assert.throws(() => save(key, 'inherit', previous));
      assert.throws(() => save(key, 'inherit', 'unknown'));
      save(key, 'inherit');
    }
  }
  assert.equal(fs.existsSync(file), false);
  save('outline', 'on');
  assert.doesNotMatch(read(), /outline_(?:width|color)_\d/);
  const text = '\uFEFF[native]\r\n; keep\r\noutline=on\r\noutline_color_1 = 00FF00 \r\noutline_width_4=0.125\r\nsquad_wet=0.5\r\n';
  fs.writeFileSync(file, text);
  save('outline_color', 'ff8000');
  save('outline_width', '0.15');
  save('outline_color_2', '000000');
  save('outline_width_3', '1');
  save('outline', 'off');
  save('outline', 'on');
  const actual = nativeOptions(root, current);
  assert.deepEqual([1, 2, 3, 4].map(i => [actual['outline_color_' + i], actual['outline_width_' + i]]),
    [['00FF00', 'inherit'], ['000000', 'inherit'], ['inherit', '1'], ['inherit', '0.125']]);
  assert.ok(read().startsWith(text));
  save('outline_color_1', 'inherit');
  save('outline_width_4', 'inherit');
  save('glow', 'off', previous);
  assert.ok(read().startsWith(text.replace('00FF00', 'inherit').replace('0.125', 'inherit')));
  assert.equal(nativeOptions(root, current).outline_color_2, '000000');
  const saved = read();
  for (const [key, value] of [['outline_color_0', '112233'], ['outline_color_5', 'inherit'], ['outline_color_1', '#ff5500'],
    ['outline_color_2', 'fffffg'], ['outline_width_2', '0'], ['outline_width_3', '1.01'], ['outline_width_4', 'off'],
    ['outline_color', 'inherit'], ['outline_width', 'inherit']]) assert.throws(() => save(key, value));
  assert.equal(read(), saved);
  for (const bad of ['outline_width_4=0', 'outline_color_2=fff', 'outline_color_1=abcdef', 'outline_width_5=inherit']) {
    const original = text + bad + '\r\n';
    fs.writeFileSync(file, original);
    assert.deepEqual(nativeOptions(root, current), { readOnly: true });
    assert.throws(() => save('rain', 'off'), /efmr-options/);
    assert.equal(read(), original);
  }
});

test('DLLs of other tools go along with the runtime, and one that stays out is told', async t => {
  let error = 0;
  const f = fixture(t, { answer: request => ({ request, state: 'loaded', pid: 7, error }) });
  await f.service.install();
  const dll = path.join(f.root, 'data/OptiScaler/OptiScaler.dll'), launch = () => f.service.launch({ gamePath: f.gamePath, libraries: [dll] });
  // A loader from before the argument would refuse to start the game.
  assert.deepEqual(await launch(), { success: true, pid: 7, skipped: 'EFMRLoader' });
  assert.ok(!f.started.at(-1).args.includes('--with'));
  f.write(path.join(f.efmrRoot, 'EFMRLoader.exe'), Buffer.from('loader --with', 'utf16le'));
  assert.deepEqual(await launch(), { success: true, pid: 7 });
  const { args } = f.started.at(-1);
  assert.equal(args[args.indexOf('--with') + 1], dll);
  error = 126;
  assert.equal((await launch()).skipped, 126);
});
