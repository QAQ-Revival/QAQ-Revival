const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { createMiForksService } = require('../app/src/main/install/mi-forks.cjs');
const { createEfmiVulkanService, rendererArgument } = require('../app/src/main/games/endfield/vulkan.cjs');
const { releaseFiles } = require('../app/src/main/games/endfield/vulkan-packages.cjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const vulkanMark = Buffer.from('extended_rendering', 'utf16le');
const forkMark = Buffer.from('QAQ-Revival/XXMI-Libs-Package', 'utf16le');
const dll = (name, ...marks) => Buffer.concat([Buffer.from(name), ...marks]);
function nativeBuild(revision) {
  const info = Buffer.alloc(24);
  info.writeUInt32LE(0xfeef04bd);
  info.writeUInt32LE(0x10000, 4);
  info.writeUInt32LE(1, 8);
  info.writeUInt32LE(revision, 12);
  return dll('native', Buffer.from('QAQ-Revival/EF-Vulkan-Libs', 'utf16le'), info);
}
function fixture(t, { present = { vendor: 'nvidia', value: null }, argument = '-force-d3d11', native = false } = {}) {
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-efmi-vulkan-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), temporary); fs.rmSync(root, { recursive: true, force: true }); });
  const launcherRoot = path.join(root, 'launcher'), miRoot = path.join(launcherRoot, 'EFMI'), app = path.join(root, 'app');
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); return file; };
  const official = dll('official'), dx11Fork = dll('dx11 fork', forkMark);
  write(path.join(miRoot, 'd3dx.ini'), '[Constants]\n');
  write(path.join(miRoot, 'd3d11.dll'), official);
  write(path.join(miRoot, 'Mods/kept.ini'), 'keep mod');
  write(path.join(launcherRoot, 'Resources/Packages/XXMI/d3d11.dll'), official);
  write(path.join(launcherRoot, 'Resources/Packages/XXMI/Manifest.json'), JSON.stringify({ version: '1.2.2' }));
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'secp384r1' });
  const userName = 'qaqr-fixture', signature = crypto.sign('sha256', Buffer.from(userName), privateKey).toString('base64');
  const configFile = write(path.join(launcherRoot, 'XXMI Launcher Config.json'), JSON.stringify({
    Launcher: { customPreference: 'keep' },
    Importers: {
      EFMI: { Importer: { d3d11_mode_cmd_args: argument, launch_count: 7 }, Migoto: { unsafe_mode: true, unsafe_mode_signature: signature } },
      WWMI: { Importer: { d3d11_mode_cmd_args: '-dx11' } }
    }
  }));
  write(path.join(launcherRoot, 'Resources/Security/public_key.der'), publicKey.export({ type: 'spki', format: 'der' }).toString('base64'));
  const gamePath = write(path.join(root, 'game/Endfield.exe'), 'Synthetic game, never executed');
  function bundle(name, contents, extra) {
    const directory = path.join(app, 'local-components', name), files = {};
    for (const [relative, bytes] of Object.entries(contents)) { write(path.join(directory, relative), bytes); files[relative] = sha(bytes); }
    const repository = extra.backend === 'vulkan' ? 'XXMI-Libs-Vulkan' : 'XXMI-Libs-Package';
    write(path.join(directory, 'component.json'), JSON.stringify({ source: 'https://github.com/QAQ-Revival/' + repository, sourceCommit: 'a'.repeat(40), files, ...extra }));
  }
  bundle('xxmi-runtime', { 'd3d11.dll': dx11Fork }, { activityProtocol: 1, compatibleRuntimeHashes: [sha(official)] });
  const forkDll = dll('vulkan fork', vulkanMark, forkMark), upstreamDll = dll('vulkan upstream', vulkanMark);
  bundle('xxmi-runtime-vulkan', { 'd3d11.dll': forkDll, 'dxcompiler.dll': 'fork dxc', 'SPIRV-Tools-shared.dll': 'fork spirv', 'COPYING.txt': 'license' }, { backend: 'vulkan' });
  const upstreamFiles = { 'd3d11.dll': upstreamDll, 'dxcompiler.dll': 'upstream dxc', 'SPIRV-Tools-shared.dll': 'upstream spirv' };
  const info = { version: '1.2.2-nhd.27', files: Object.fromEntries(Object.entries(upstreamFiles).map(([name, bytes]) => [name, sha(bytes)])) };
  let downloads = 0, pending = null, selected = info;
  const packages = {
    selected: () => selected,
    pending: () => pending,
    ensure: async (target = selected) => { downloads++; return new Map(Object.entries(target.version === info.version ? upstreamFiles : { ...upstreamFiles, 'd3d11.dll': dll('vulkan next', vulkanMark) }).map(([name, bytes]) => [name, Buffer.from(bytes)])); },
    checkUpdates: async () => {},
    commit: next => { selected = next; pending = null; },
    state: () => ({ version: selected.version, available: pending?.version || null, updateAvailable: !!pending, error: null })
  };
  let running = false, presentState = present;
  const resolveInstallation = () => ({ launcherRoot, miRoot, gamePath });
  const nativeFile = path.join(app, 'native/d3d11.dll');
  const nativeDll = dll('native', Buffer.from('QAQ-Revival/EF-Vulkan-Libs', 'utf16le'));
  let revision = 1;
  if (native) write(nativeFile, nativeDll);
  const nativePackage = native ? {
    active: () => ({ files: { 'd3d11.dll': nativeFile }, manifest: { version: '0.1.0.' + revision,
      sourceCommit: 'd'.repeat(40), files: { 'd3d11.dll': sha(fs.readFileSync(nativeFile)) } } }),
    state: () => ({ updateAvailable: revision === 1, latest: '0.1.0.2' }),
    check: async () => {},
    update: async () => { revision++; write(nativeFile, Buffer.concat([nativeDll, Buffer.from('next')])); }
  } : null;
  const miForks = createMiForksService({ bundleRoots: [app], resolveInstallation, userName });
  const service = createEfmiVulkanService({
    resolveInstallation, packages, miForks, userName, bundleRoots: [app], nativePackage,
    readPresent: async () => presentState,
    assertStopped: async () => { if (running) throw Error('game running'); }
  });
  const runtime = () => miForks.status('endfield').components.find(item => item.id === 'runtime');
  const onDisk = () => fs.readFileSync(path.join(miRoot, 'd3d11.dll'));
  const launcher = () => JSON.parse(fs.readFileSync(configFile, 'utf8'));
  const argumentNow = () => launcher().Importers.EFMI.Importer.d3d11_mode_cmd_args;
  return { root, miRoot, launcherRoot, configFile, service, miForks, packages, write, runtime, onDisk, launcher, argumentNow, official, dx11Fork, forkDll, upstreamDll, info,
    downloads: () => downloads, setRunning: value => { running = value; }, setPresent: value => { presentState = value; }, setPending: value => { pending = value; } };
}

test('the native Vulkan package has its own identity, update channel and GPU check', async t => {
  const f = fixture(t, { native: true, present: { vendor: 'nvidia', value: 0 }, argument: '-force-d3d11 -popupwindow' });
  await f.service.setBackend('vulkan');
  assert.equal((await f.service.status()).backend, 'vulkan');
  f.setRunning(true);
  assert.equal((await f.service.updateNative()).applied, false);
  assert.deepEqual(f.onDisk(), f.forkDll);
  await assert.rejects(f.service.setBackend('vulkan-native'), /game running/);
  f.setRunning(false);
  f.write(path.join(f.miRoot, 'private.dll'), 'keep');
  await f.service.setBackend('vulkan-native');
  const state = await f.service.status();
  assert.equal(state.backend, 'vulkan-native');
  assert.equal(state.channel, 'native');
  assert.equal(state.ready, true);
  assert.equal(state.checks.some(check => check.id === 'present'), false);
  assert.equal(state.bridgeChecks.find(check => check.id === 'present').ok, false);
  assert.equal(state.sources.native.version, '0.1.0.2');
  assert.equal(f.runtime().local.kind, 'vulkan');
  assert.equal(f.argumentNow(), '-popupwindow');
  assert.equal(fs.existsSync(path.join(f.miRoot, 'dxcompiler.dll')), false);
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'private.dll'), 'utf8'), 'keep');
  const installed = f.onDisk();
  await assert.rejects(f.service.setChannel('fork'));
  assert.deepEqual(await f.service.prepareLaunch(), { vulkan: true });
  assert.deepEqual(f.onDisk(), installed);
  await f.service.setBackend('vulkan');
  assert.deepEqual(f.onDisk(), f.forkDll);
  await f.service.setBackend('vulkan-native');
  await f.service.setBackend('dx11');
  assert.deepEqual(f.onDisk(), f.dx11Fork);
  assert.equal(f.argumentNow(), '-force-d3d11 -popupwindow');
});

test('an unavailable native backend never substitutes the bridge, and native updates respect the game lock', async t => {
  const missing = fixture(t);
  await assert.rejects(missing.service.setBackend('vulkan-native'), /EF-Vulkan-Libs/);
  assert.deepEqual(missing.onDisk(), missing.official);
  const f = fixture(t, { native: true, present: { vendor: 'other' } });
  await assert.rejects(f.service.setBackend('vulkan-native'), /NVIDIA/);
  assert.deepEqual(f.onDisk(), f.official);
  f.setPresent({ vendor: 'nvidia', value: 0 });
  await f.service.setBackend('vulkan-native');
  const before = f.onDisk();
  f.setRunning(true);
  await assert.rejects(f.service.updateNative(), /game running/);
  f.setRunning(false);
  assert.equal((await f.service.updateNative()).applied, true);
  assert.notDeepEqual(f.onDisk(), before);
  assert.equal((await f.service.status()).nativeOutdated, false);
});

test('the native runtime inspection stays on the active importer and returns only its latest numeric summary', async t => {
  const f = fixture(t, { native: true });
  const file = path.join(f.miRoot, 'ef-vulkan.log');
  f.write(file, 'EF-Vulkan-Libs ready 0.1.0.90 2cbd8fc161c2\nprivate test data\n' +
    'UID controls requested=7 hidden=7\nUID scripts verified=1 unrecognised=0\n' +
    'scripts=7553 instructions=1 selectors=2 callbacks=3 compute_family=2 nativeEntries=26 fallbackPacks=0\n' +
    'UID controls active confirmed=1\n');
  assert.deepEqual(await f.service.runtime(), { success: false });
  f.write(path.join(f.miRoot, 'd3d11.dll'), nativeBuild(110));
  const result = await f.service.runtime();
  assert.equal(result.success, true);
  assert.equal(result.runtime.comparison, 'versionMismatch');
  assert.equal(result.runtime.uid.confirmed, 1);
  assert.equal(result.runtime.uid.hiddenReadback, null);
  assert.equal(result.runtime.scripts.nativeEntries, 26);
  assert.ok(!JSON.stringify(result).includes('private test data'));
  assert.ok(!JSON.stringify(result).includes('ef-vulkan.log'));
});

test('UID settings follow the deployed native DLL and save only explicit changes, including during play', async t => {
  const f = fixture(t, { native: true });
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-uid.ini');
  const defaults = { watermark: 'inherit', menu: 'inherit', card: 'inherit' };
  const set = (field, value) => f.service.setUid({ field, value });
  for (const bytes of [f.official, f.forkDll, dll('missing version', Buffer.from('QAQ-Revival/EF-Vulkan-Libs', 'utf16le')), nativeBuild(88)]) {
    f.write(runtime, bytes);
    assert.equal((await f.service.status()).uid, null);
    await assert.rejects(set('card', 'hide'), /0\.1\.0\.89/);
    assert.equal(fs.existsSync(file), false);
  }
  f.write(runtime, nativeBuild(89));
  f.setRunning(true);
  const config = fs.readFileSync(f.configFile);
  const state = await f.service.status();
  assert.equal(state.nativeVersion, '0.1.0.89');
  assert.notEqual(state.nativeVersion, state.sources.native.version);
  assert.deepEqual(state.uid, defaults);
  await set('menu', 'inherit');
  assert.equal(fs.existsSync(file), false);
  assert.deepEqual((await set('watermark', 'hide')).uid, { ...defaults, watermark: 'hide' });
  await set('menu', 'show');
  await set('card', 'hide');
  assert.equal(fs.readFileSync(file, 'utf8'), '[uid]\r\nwatermark=hide\r\nmenu=show\r\ncard=hide\r\n');
  assert.deepEqual(f.onDisk(), nativeBuild(89));
  assert.deepEqual(fs.readFileSync(f.configFile), config);
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'Mods/kept.ini'), 'utf8'), 'keep mod');
  f.write(runtime, nativeBuild(100));
  for (const key of Object.keys(defaults)) await set(key, 'inherit');
  assert.deepEqual((await f.service.status()).uid, defaults);
  assert.deepEqual(fs.readdirSync(f.miRoot).filter(name => name.includes('ef-vulkan-uid')), ['ef-vulkan-uid.ini']);
});

test('nickname controls depend on the installed runtime and preserve the three existing UID fields', async t => {
  const f = fixture(t);
  const dll = path.join(f.miRoot, 'd3d11.dll');
  const ids = f.write(path.join(f.miRoot, 'ef-vulkan-uid.ini'), '[uid]\ncard=hide\nmenu=inherit\nwatermark=show\n');
  const file = path.join(f.miRoot, 'ef-vulkan-names.ini');
  const set = (field, value) => f.service.setUid({ field, value });
  f.write(dll, nativeBuild(203));
  assert.equal((await f.service.status()).names, null);
  await assert.rejects(set('cardName', 'hide'), /0\.1\.0\.204/);
  assert.equal(fs.existsSync(file), false);
  f.write(dll, nativeBuild(204));
  assert.deepEqual((await f.service.status()).names, { card: 'inherit', menu: 'inherit' });
  assert.deepEqual((await set('menuName', 'hide')).names, { card: 'inherit', menu: 'hide' });
  assert.deepEqual((await set('cardName', 'show')).names, { card: 'show', menu: 'hide' });
  assert.equal(fs.readFileSync(ids, 'utf8'), '[uid]\ncard=hide\nmenu=inherit\nwatermark=show\n');
  const initial = '\uFEFF[names]\n# local\ncard=show\nmenu = hide\n';
  f.write(file, initial);
  await set('allNames', 'inherit');
  assert.equal(fs.readFileSync(file, 'utf8'), initial.replace('show', 'inherit').replace('hide', 'inherit'));
  f.write(file, initial + 'menu=hide\n');
  await assert.rejects(set('menuName', 'show'), /ef-vulkan-names\.ini/);
  const state = await set('menu', 'show');
  assert.equal(state.names.readOnly, true);
  assert.equal(state.uid.menu, 'show');
  assert.equal(fs.readFileSync(file, 'utf8'), initial + 'menu=hide\n');
});

test('native feature options follow the active DLL and preserve unrelated keys and comments', async t => {
  const f = fixture(t);
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-options.ini');
  const save = (field, value) => f.service.setOption({ field, value });
  f.write(runtime, nativeBuild(205));
  assert.equal((await f.service.status()).options, null);
  await assert.rejects(save('menu', 'off'), /0\.1\.0\.206/);
  f.write(runtime, nativeBuild(206));
  const defaults = { glow: 'on', rain: 'on', menu: 'on', translucency: 'on', hud_key: 'off' };
  assert.deepEqual((await f.service.status()).options, defaults);
  for (const [key, value] of [['glow','hide'],['hud_key','f10'],['unknown','on'],['menu','F7']]) {
    await assert.rejects(save(key, value));
  }
  assert.equal(fs.existsSync(file), false);
  await save('hud_key', 'f7');
  assert.deepEqual((await save('glow', 'off')).options, { ...defaults, glow: 'off', hud_key: 'f7' });
  const manual = '\uFEFF[native]\r\n; original setting\r\nrain = off\r\n';
  f.write(file, manual);
  await save('menu', 'off');
  assert.equal(fs.readFileSync(file,'utf8'), manual + 'menu=off\r\n');
  await save('rain', 'on');
  assert.equal(fs.readFileSync(file,'utf8'), manual.replace('rain = off', 'rain = on') + 'menu=off\r\n');
  for (const invalid of [manual + 'rain=on',manual + 'extra=off',manual + 'hud_key=f10','[native]\n','x'.repeat(4097)]) {
    f.write(file, invalid);
    assert.deepEqual((await f.service.status()).options, { readOnly: true });
    await assert.rejects(save('glow','off'), /ef-vulkan-options\.ini/);
    assert.equal(fs.readFileSync(file,'utf8'), invalid);
  }
});

test('character proportion controls require the active .209 runtime and never edit saved variables', async t => {
  const f = fixture(t);
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-options.ini');
  const user = f.write(path.join(f.miRoot, 'ef-vulkan-user.ini'), '[Constants]\n$scale=1.25\n');
  const change = value => f.service.setOption({ field: 'proportions', value });
  f.write(runtime, nativeBuild(208));
  assert.equal((await f.service.status()).options.proportions, undefined);
  await assert.rejects(change('off'));
  f.write(runtime, nativeBuild(209));
  assert.equal((await f.service.status()).options.proportions, 'on');
  await f.service.setOption({ field: 'rain', value: 'off' });
  const original = fs.readFileSync(file, 'utf8');
  assert.doesNotMatch(original, /proportions/);
  assert.equal((await change('off')).options.rain, 'off');
  assert.equal(fs.readFileSync(file, 'utf8'), original + 'proportions=off\r\n');
  assert.equal((await change('on')).options.proportions, 'on');
  assert.equal(fs.readFileSync(user, 'utf8'), '[Constants]\n$scale=1.25\n');
});

test('the close-up fade switch needs the active .212 runtime and is written only when turned off', async t => {
  const f = fixture(t);
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-options.ini');
  const change = value => f.service.setOption({ field: 'no_fade', value });
  f.write(runtime, nativeBuild(211));
  const earlier = (await f.service.status()).options;
  assert.equal(earlier.no_fade, undefined);
  assert.equal(earlier.proportions, 'on');
  await assert.rejects(change('off'));
  f.write(file, '[native]\r\nno_fade=off\r\n');
  assert.deepEqual((await f.service.status()).options, { readOnly: true });
  fs.rmSync(file);
  f.write(runtime, nativeBuild(212));
  assert.equal((await f.service.status()).options.no_fade, 'on');
  await f.service.setOption({ field: 'glow', value: 'off' });
  const original = fs.readFileSync(file, 'utf8');
  assert.doesNotMatch(original, /no_fade|proportions/);
  assert.equal((await change('off')).options.glow, 'off');
  assert.equal(fs.readFileSync(file, 'utf8'), original + 'no_fade=off\r\n');
  assert.equal((await change('on')).options.no_fade, 'on');
  assert.equal((await f.service.setOption({ field: 'proportions', value: 'off' })).options.no_fade, 'on');
});

test('the radial blur and LOD0 switches follow the runtime version that reads them', async t => {
  const f = fixture(t);
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-options.ini');
  f.write(runtime, nativeBuild(215));
  let options = (await f.service.status()).options;
  assert.equal(options.radial_blur, undefined);
  assert.equal(options.lod0, undefined);
  await assert.rejects(f.service.setOption({ field: 'radial_blur', value: 'off' }));
  f.write(runtime, nativeBuild(216));
  options = (await f.service.status()).options;
  assert.equal(options.radial_blur, 'on');
  assert.equal(options.lod0, undefined);
  // .217 to .219 only rerouted lower-LOD draws; the game-side lock reads lod0 from .220.
  f.write(runtime, nativeBuild(219));
  assert.equal((await f.service.status()).options.lod0, undefined);
  f.write(runtime, nativeBuild(220));
  assert.equal((await f.service.setOption({ field: 'lod0', value: 'off' })).options.lod0, 'off');
  assert.match(fs.readFileSync(file, 'utf8'), /lod0=off/);
  assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /radial_blur|no_fade/);
});

test('UID edits preserve other fields and refuse unknown, malformed or externally changed files', async t => {
  const f = fixture(t);
  const runtime = path.join(f.miRoot, 'd3d11.dll');
  const file = path.join(f.miRoot, 'ef-vulkan-uid.ini');
  const edit = () => f.service.setUid({ field: 'menu', value: 'hide' });
  f.write(runtime, nativeBuild(89));
  for (const change of [undefined, { field: 'name', value: 'hide' }, { field: 'menu', value: 'yes' }]) {
    await assert.rejects(f.service.setUid(change));
  }
  assert.equal(fs.existsSync(file), false);
  const manual = '\uFEFF[uid]\n; preserved\ncard = show\nmenu = inherit\nwatermark = hide\n';
  f.write(file, manual);
  assert.deepEqual((await f.service.status()).uid, { card: 'show', menu: 'inherit', watermark: 'hide' });
  f.write(file, manual.replace('card = show', 'card = hide'));
  await edit();
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('card = show', 'card = hide').replace('menu = inherit', 'menu = hide'));
  for (const source of [
    '', manual + 'unknown=inherit\n', manual + '[other]\n', manual + 'card=show\n',
    manual.replace('menu = inherit', ''), manual.replace('inherit', 'unknown'),
    Buffer.from(manual, 'utf16le'), Buffer.concat([Buffer.from(manual + ';'), Buffer.from([0xff])])
  ]) {
    f.write(file, source);
    assert.deepEqual((await f.service.status()).uid, { readOnly: true });
    await assert.rejects(edit(), /ef-vulkan-uid\.ini/);
    assert.deepEqual(fs.readFileSync(file), Buffer.from(source));
  }
  f.write(file, manual);
  await f.service.status();
  f.write(runtime, f.forkDll);
  await assert.rejects(edit(), /0\.1\.0\.89/);
  assert.equal(fs.readFileSync(file, 'utf8'), manual);
});

test('UID inherit-all uses one atomic replacement and honours file and parameter safeguards', async t => {
  const f = fixture(t);
  const file = path.join(f.miRoot, 'ef-vulkan-uid.ini');
  f.write(path.join(f.miRoot, 'd3d11.dll'), nativeBuild(89));
  const reset = () => f.service.setUid({ field: 'all', value: 'inherit' });
  const writes = [], rename = fs.renameSync;
  t.mock.method(fs, 'renameSync', (from, to) => {
    if (to === file) writes.push(fs.readFileSync(from, 'utf8'));
    return rename(from, to);
  });
  await reset();
  assert.equal(fs.existsSync(file), false);
  const manual = '\uFEFF[uid]\r\n# keep hide and show\r\ncard = show\nmenu=hide\n; keep\nwatermark = hide';
  f.write(file, manual);
  for (const change of [{ field: 'all', value: 'show' }, { field: 'all', value: 'hide' },
    { field: 'all', value: 'inherit', extra: true }]) await assert.rejects(f.service.setUid(change));
  assert.deepEqual((await reset()).uid, { watermark: 'inherit', menu: 'inherit', card: 'inherit' });
  const expected = '\uFEFF[uid]\r\n# keep hide and show\r\ncard = inherit\nmenu=inherit\n; keep\nwatermark = inherit';
  assert.equal(fs.readFileSync(file, 'utf8'), expected);
  await reset();
  for (const source of [manual + '\nother=show', manual + '\n;' + 'x'.repeat(4096 - Buffer.byteLength(manual) - 2)]) {
    f.write(file, source);
    await assert.rejects(reset(), /ef-vulkan-uid\.ini/);
    assert.equal(fs.readFileSync(file, 'utf8'), source);
  }
  assert.deepEqual(writes, [expected]);
});

test('the UID limit counts UTF-8 bytes including the BOM and protects files that would grow past 4096', async t => {
  const f = fixture(t);
  const file = path.join(f.miRoot, 'ef-vulkan-uid.ini');
  f.write(path.join(f.miRoot, 'd3d11.dll'), nativeBuild(89));
  const prefix = '\uFEFF[uid]\r\nwatermark=inherit\r\nmenu=hide\r\ncard=show\r\n# 保留注释\r\n;';
  const sized = size => prefix + 'x'.repeat(size - Buffer.byteLength(prefix));
  const grow = () => f.service.setUid({ field: 'menu', value: 'inherit' });

  f.write(file, sized(4093));
  assert.equal((await grow()).uid.menu, 'inherit');
  assert.equal(fs.statSync(file).size, 4096);
  assert.equal(fs.readFileSync(file, 'utf8'), sized(4093).replace('menu=hide', 'menu=inherit'));

  f.write(file, sized(4094));
  await assert.rejects(grow(), /4096/);
  assert.equal(fs.readFileSync(file, 'utf8'), sized(4094));

  f.write(file, sized(4097));
  assert.deepEqual((await f.service.status()).uid, { readOnly: true });
  await assert.rejects(f.service.setUid({ field: 'watermark', value: 'hide' }), /4096/);
  assert.equal(fs.readFileSync(file, 'utf8'), sized(4097));
});

test('the renderer argument moves alone and keeps whatever else the field holds', () => {
  assert.equal(rendererArgument('-force-d3d11', true), '');
  assert.equal(rendererArgument('', false), '-force-d3d11');
  assert.equal(rendererArgument('-force-d3d11 -popupwindow', true), '-popupwindow');
  assert.equal(rendererArgument('-popupwindow', false), '-force-d3d11 -popupwindow');
  assert.equal(rendererArgument(undefined, false), '-force-d3d11');
});

test('turning Vulkan on and off follows the channel, touches only its files, and keeps settings and Mods', async t => {
  const f = fixture(t);
  assert.equal((await f.service.status()).enabled, false);
  assert.equal(f.downloads(), 0, 'reading the state never downloads');

  await f.service.setEnabled(true);
  assert.deepEqual(f.onDisk(), f.forkDll, 'enabling Vulkan prefers the available QAQR build');
  assert.equal(f.argumentNow(), '');
  let state = await f.service.status();
  assert.equal(state.enabled, true); assert.equal(state.channel, 'fork');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'dxcompiler.dll'), 'utf8'), 'fork dxc');
  assert.equal(f.launcher().Launcher.customPreference, 'keep');
  assert.equal(f.launcher().Importers.EFMI.Importer.launch_count, 7);
  assert.equal(f.launcher().Importers.WWMI.Importer.d3d11_mode_cmd_args, '-dx11');

  await f.service.setChannel('official');
  assert.deepEqual(f.onDisk(), f.upstreamDll, 'an explicit official selection remains available');
  await f.service.setChannel('fork');
  assert.deepEqual(f.onDisk(), f.forkDll);
  assert.equal((await f.service.status()).channel, 'fork');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'dxcompiler.dll'), 'utf8'), 'fork dxc');
  assert.equal(fs.existsSync(path.join(f.miRoot, 'COPYING.txt')), false, 'licenses stay with the bundle');

  await f.service.setEnabled(false);
  assert.deepEqual(f.onDisk(), f.dx11Fork, 'the fixed channel survives the backend change');
  assert.equal(f.argumentNow(), '-force-d3d11');
  assert.equal(fs.existsSync(path.join(f.miRoot, 'dxcompiler.dll')), false);
  assert.equal(fs.existsSync(path.join(f.miRoot, 'SPIRV-Tools-shared.dll')), false);
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'Mods/kept.ini'), 'utf8'), 'keep mod');
  assert.equal(f.runtime().local.kind, 'fork');

  await f.service.setEnabled(true);
  assert.deepEqual(f.onDisk(), f.forkDll, 'and the way back too');
  assert.deepEqual(fs.readdirSync(f.root).sort(), ['app', 'game', 'launcher']);
  assert(!fs.readdirSync(f.miRoot, { recursive: true }).some(name => name.includes('.qaqr-update-')));
  assert(!fs.readdirSync(f.launcherRoot).some(name => name.includes('.qaqr-update-')));
});

test('the DX11 switch hands over to the Vulkan switch instead of leaving the argument behind', async t => {
  const f = fixture(t);
  await f.service.setEnabled(true);
  assert.equal(f.runtime().local.kind, 'vulkan');
  assert.equal(f.runtime().canUseOfficial, false);
  assert.equal(f.runtime().canUseFork, false);
  assert.throws(() => f.miForks.change('endfield', 'runtime', 'official'), { code: 'vulkanActive' });
  assert.deepEqual(f.onDisk(), f.forkDll);
});

test('Unsafe Mode, a running game and an unknown DLL all stop the switch before anything changes', async t => {
  const f = fixture(t);
  f.setRunning(true);
  await assert.rejects(f.service.setEnabled(true), /game running/);
  assert.deepEqual(f.onDisk(), f.official); assert.equal(f.argumentNow(), '-force-d3d11');
  f.setRunning(false);

  const custom = f.write(path.join(f.miRoot, 'd3d11.dll'), dll('hand placed'));
  assert.equal((await f.service.status()).confirmReplace, true);
  await assert.rejects(f.service.setEnabled(true));
  assert.equal(fs.readFileSync(custom, 'utf8'), 'hand placed');
  await f.service.setEnabled(true, { confirmed: true });
  assert.deepEqual(f.onDisk(), f.forkDll);
  await f.service.setEnabled(false);

  const config = f.launcher();
  config.Importers.EFMI.Migoto.unsafe_mode = false;
  f.write(f.configFile, JSON.stringify(config));
  await assert.rejects(f.service.setEnabled(true), /Unsafe Mode/);
  assert.deepEqual(f.onDisk(), f.dx11Fork);
  assert.equal((await f.service.status()).checks.find(item => item.id === 'approval').ok, false);
});

test('a launch corrects the renderer from the DLL on disk, and refuses Vulkan without consent', async t => {
  const f = fixture(t);
  f.write(f.configFile, JSON.stringify({ ...f.launcher(), Importers: { ...f.launcher().Importers, EFMI: { ...f.launcher().Importers.EFMI, Importer: { d3d11_mode_cmd_args: '' } } } }));
  assert.deepEqual(await f.service.prepareLaunch(), { vulkan: false });
  assert.equal(f.argumentNow(), '-force-d3d11', 'a DX11 DLL must not run under the game default renderer');

  await f.service.setEnabled(true);
  const config = f.launcher();
  config.Importers.EFMI.Importer.d3d11_mode_cmd_args = '-force-d3d11';
  f.write(f.configFile, JSON.stringify(config));
  assert.deepEqual(await f.service.prepareLaunch(), { vulkan: true });
  assert.equal(f.argumentNow(), '');

  const revoked = f.launcher();
  revoked.Importers.EFMI.Migoto.unsafe_mode = false;
  f.write(f.configFile, JSON.stringify(revoked));
  await assert.rejects(f.service.prepareLaunch(), /Unsafe Mode/);
});

test('the driver check explains itself and never blocks the switch', async t => {
  const f = fixture(t, { present: { vendor: 'nvidia', value: 0 } });
  let state = await f.service.status();
  assert.equal(state.checks.find(item => item.id === 'present').ok, false);
  assert.equal(state.ready, false);
  await f.service.setEnabled(true);
  assert.equal((await f.service.status()).enabled, true);
  for (const [present, ok] of [[{ vendor: 'nvidia', value: 1 }, true], [{ vendor: 'nvidia', value: 2 }, true], [{ vendor: 'nvidia', value: null }, true], [{ vendor: 'other' }, false], [{ vendor: 'unknown' }, false]]) {
    f.setPresent(present);
    assert.equal((await f.service.status()).checks.find(item => item.id === 'present').ok, ok, JSON.stringify(present));
  }
});

test('an upstream update replaces the runtime only on the upstream channel', async t => {
  const f = fixture(t);
  await f.service.setEnabled(true);
  await f.service.setChannel('fork');
  const next = { version: '1.2.2-nhd.28', files: { ...f.info.files, 'd3d11.dll': sha(dll('vulkan next', vulkanMark)) } };
  f.setPending(next);
  await f.service.update();
  assert.deepEqual(f.onDisk(), f.forkDll);
  assert.equal(f.packages.selected().version, '1.2.2-nhd.28');
  await f.service.setChannel('official');
  assert.deepEqual(f.onDisk(), dll('vulkan next', vulkanMark));
  assert.equal((await f.service.status()).channel, 'official');
});

test('a release is read per the runtime dependency contract', () => {
  const digest = '1'.repeat(64);
  const assets = ['d3d11.dll', 'dxcompiler.dll', 'dxil.dll', 'SPIRV-Tools-shared.dll', 'unrelated.zip'].map(name => ({ name, size: 10, digest: 'sha256:' + digest }));
  const release = { tag_name: 'v1.2.2-nhd.28', assets };
  const manifest = { schema: 1, files: [{ name: 'SPIRV-Tools-shared.dll' }] };
  assert.deepEqual(Object.keys(releaseFiles(release, manifest).files), ['d3d11.dll', 'SPIRV-Tools-shared.dll']);
  assert.deepEqual(Object.keys(releaseFiles(release, {}).files), ['d3d11.dll', 'dxcompiler.dll', 'dxil.dll'], 'without a manifest the older contract applies');
  assert.equal(releaseFiles({ ...release, prerelease: true }, manifest).version, '1.2.2-nhd.28', 'a pre-release counts as the latest');
  assert.throws(() => releaseFiles({ ...release, draft: true }, manifest));
  assert.throws(() => releaseFiles({ ...release, tag_name: 'latest' }, manifest));
  assert.throws(() => releaseFiles(release, { schema: 1, files: [{ name: 'missing.dll' }] }));
  assert.throws(() => releaseFiles(release, { schema: 1, files: [{ name: '..\\evil.dll' }] }));
  // From 2.0.0 a release is tagged with its own number and also carries the loader and the compiler,
  // which stay the Launcher's: they are not installed, and a manifest that lists one is refused.
  const whole = { tag_name: 'v2.0.0', assets: [...assets, ...['3dmloader.dll', 'd3dcompiler_47.dll', 'd3dx.ini'].map(name => ({ name, size: 10, digest: 'sha256:' + digest }))] };
  assert.deepEqual(releaseFiles(whole, manifest), { version: '2.0.0', files: { 'd3d11.dll': digest, 'SPIRV-Tools-shared.dll': digest } });
  for (const name of ['3dmloader.dll', 'd3dcompiler_47.dll', 'D3DCompiler_47.dll']) assert.throws(() => releaseFiles({ ...whole, assets: [...whole.assets, { name, size: 10, digest: 'sha256:' + digest }] }, { schema: 1, files: [{ name }] }), name);
  assert.throws(() => releaseFiles({ ...whole, tag_name: 'v2.0.0-rc.1' }, manifest));
});

test('a release numbered on its own is newer than every release numbered after the project it built on', async t => {
  const { createEfmiVulkanPackages, PINNED } = require('../app/src/main/games/endfield/vulkan-packages.cjs');
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-vulkan-packages-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), temporary); fs.rmSync(root, { recursive: true, force: true }); });
  const asset = name => ({ name, size: 10, digest: 'sha256:' + '2'.repeat(64) });
  let releases;
  const fetch = async url => String(url).startsWith('https://api.github.com/') ? Response.json(releases) : new Response('', { status: 404 });
  const create = () => createEfmiVulkanPackages({ bundledDir: path.join(root, 'bundled'), cacheDir: path.join(root, 'cache'), fetch });
  const packages = create();
  releases = [{ tag_name: 'v1.3.4-nhd.44', assets: ['d3d11.dll', 'dxcompiler.dll', 'dxil.dll'].map(asset) }];
  assert.deepEqual([(await packages.checkUpdates()).available, packages.state().updateAvailable], ['1.3.4-nhd.44', true]);
  packages.commit(packages.pending());
  assert.equal(packages.state().updateAvailable, false);
  releases = [{ tag_name: 'v2.0.0', assets: ['d3d11.dll', '3dmloader.dll', 'd3dcompiler_47.dll', 'dxcompiler.dll', 'dxil.dll'].map(asset) }, ...releases];
  assert.deepEqual([(await packages.checkUpdates()).available, packages.state().updateAvailable], ['2.0.0', true]);
  assert.deepEqual(Object.keys(packages.pending().files), ['d3d11.dll', 'dxcompiler.dll', 'dxil.dll']);
  packages.commit(packages.pending());
  // What was chosen is read back from disk the next time the manager starts.
  assert.deepEqual([create().selected().version, create().state().updateAvailable, PINNED.version], ['2.0.0', false, '1.2.2-nhd.27']);
});

test('a rate-limited API falls back to the release page for the same assets and digests', async () => {
  const { releasePage } = require('../app/src/main/games/endfield/vulkan-packages.cjs');
  const repository = 'myparsleycat/XXMI-Libs-Package-Forked', tag = 'v1.2.2-nhd.31';
  const row = (name, digest) => `<li class="Box-row"><a href="/${repository}/releases/download/${tag}/${name}">${name}</a><span>sha256:${digest}</span></li>`;
  const pages = {
    [`https://github.com/${repository}/releases`]: `<include-fragment src="https://github.com/${repository}/releases/expanded_assets/${tag}"></include-fragment><include-fragment src="https://github.com/${repository}/releases/expanded_assets/v1.2.2-nhd.30"></include-fragment>`,
    [`https://github.com/${repository}/releases/expanded_assets/${tag}`]: row('d3d11.dll', 'a'.repeat(64)) + row('dxcompiler.dll', 'b'.repeat(64)) + row('dxil.dll', 'c'.repeat(64))
      + `<li class="Box-row"><a href="/someone/else/releases/download/${tag}/d3d11.dll">d3d11.dll</a><span>sha256:${'f'.repeat(64)}</span></li>`
  };
  const release = await releasePage(async url => pages[url] ? new Response(pages[url]) : new Response('', { status: 404 }));
  assert.deepEqual(releaseFiles(release, {}), { version: '1.2.2-nhd.31', files: { 'd3d11.dll': 'a'.repeat(64), 'dxcompiler.dll': 'b'.repeat(64), 'dxil.dll': 'c'.repeat(64) } });
  await assert.rejects(releasePage(async () => new Response('', { status: 503 })));
});

// A fix the fork released after this manager was built, and the service reading its package through it.
function withRelease(t) {
  const f = fixture(t), { loadBundleAt } = require('../app/src/main/install/mi-forks.cjs');
  const version = '1.3.3-nhd.33.18', released = path.join(f.root, 'released'), bundled = path.join(f.root, 'app/local-components/xxmi-runtime-vulkan');
  const contents = { 'd3d11.dll': dll('vulkan fork next', vulkanMark, forkMark), 'dxcompiler.dll': Buffer.from('next dxc'), 'SPIRV-Tools-shared.dll': Buffer.from('fork spirv') };
  for (const [name, bytes] of Object.entries(contents)) f.write(path.join(released, name), bytes);
  f.write(path.join(released, 'component.json'), JSON.stringify({ source: 'https://github.com/QAQ-Revival/XXMI-Libs-Vulkan', sourceCommit: 'b'.repeat(40), version, backend: 'vulkan',
    files: Object.fromEntries(Object.entries(contents).map(([name, bytes]) => [name, sha(bytes)])) }));
  const state = { directory: bundled, downloads: 0, running: false };
  const forkPackage = {
    active: () => loadBundleAt(state.directory, 'XXMI-Libs-Vulkan'), check: async () => {},
    state: () => ({ latest: version, updateAvailable: state.directory === bundled, error: null }),
    update: async () => { state.downloads++; state.directory = released; return { version, sourceCommit: 'b'.repeat(40) }; }
  };
  const service = createEfmiVulkanService({
    resolveInstallation: () => ({ launcherRoot: f.launcherRoot, miRoot: f.miRoot, gamePath: path.join(f.root, 'game/Endfield.exe') }),
    packages: f.packages, miForks: f.miForks, userName: 'qaqr-fixture', forkPackage,
    readPresent: async () => ({ vendor: 'nvidia', value: null }), assertStopped: async () => { if (state.running) throw Error('game running'); }
  });
  return { f, service, state, version, next: contents['d3d11.dll'] };
}

test('a released Vulkan fix is only kept ready while the game runs on another runtime', async t => {
  const { f, service, state, version } = withRelease(t);
  assert.equal((await service.status()).forkUpdates.updateAvailable, true);
  state.running = true;
  const result = await service.updateFork();
  assert.deepEqual([result.updated, result.applied, result.restartRequired, state.downloads], [version, false, false, 1]);
  assert.deepEqual(f.onDisk(), f.official);
  assert.equal(f.argumentNow(), '-force-d3d11');
  assert.deepEqual([result.sources.fork.version, result.forkUpdates.updateAvailable], [version, false]);
});

test('a released Vulkan fix replaces the one in use, and nothing is downloaded while the game is running', async t => {
  const { f, service, state, version, next } = withRelease(t);
  await service.setEnabled(true);
  assert.deepEqual(f.onDisk(), f.forkDll);
  state.running = true;
  await assert.rejects(service.updateFork(), /game running/);
  assert.equal(state.downloads, 0);
  assert.deepEqual(f.onDisk(), f.forkDll);
  state.running = false;
  const result = await service.updateFork();
  assert.deepEqual([result.updated, result.applied, result.restartRequired, result.channel], [version, true, true, 'fork']);
  assert.deepEqual(f.onDisk(), next);
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'dxcompiler.dll'), 'utf8'), 'next dxc');
  assert.equal(f.argumentNow(), '');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'Mods/kept.ini'), 'utf8'), 'keep mod');
});
