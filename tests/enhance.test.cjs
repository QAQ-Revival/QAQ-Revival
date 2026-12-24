const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { createDriverProfile, gpuGeneration, driverVersion, SETTINGS } = require('../app/src/main/games/enhance/driver-profile.cjs');
const { findDlss } = require('../app/src/main/games/enhance/dlss-files.cjs');
const { createOptiScalerService, readIni, writeIni } = require('../app/src/main/games/enhance/optiscaler.cjs');
const { downloadModel } = require('../app/src/main/games/enhance/model-download.cjs');
const { createZip } = require('../tools/publish-component.cjs');
const { DLSS5_PARAMETERS, dlss5Defaults, dlss5HotkeyFromEvent, dlss5HotkeyLabel, validDlss5Hotkey } = require('../app/src/shared/dlss5.mjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const NVIDIA = { status: 'Valid', subject: 'CN=NVIDIA Corporation, OU=1, O=NVIDIA Corporation, L=Santa Clara, S=California, C=US', version: '310.8.0.0' };
const RTX50 = { series: 50, driver: '621.47' };

// The driver as the script reports it: a game profile over the global one.
// `empty` numbers the sessions that come up without their settings, as real ones now and then do.
function driver({ gpu = 'NVIDIA GeForce RTX 5080', own = {}, global = {}, refuse = [], empty = [] } = {}) {
  let session = 0, saves = 0;
  const run = async ({ ids, writes, expected }) => {
    const blank = empty.includes(++session), seen = id => blank ? null : id in own ? [0, own[id]] : id in global ? [1, global[id]] : null;
    if (writes.length && ids.some((id, i) => (seen(id)?.join() ?? '-') !== expected[i])) throw Error('incomplete settings');
    if (writes.length) saves++;
    for (const item of writes) {
      const [id, value] = item.split('=');
      if (refuse.includes(Number(id))) continue;
      if (value === '-') delete own[id]; else own[id] = Number(value);
    }
    return { vendor: 'nvidia', gpu, driver: '32.0.16.2147', values: Object.fromEntries(ids.map(id => [id, seen(id)])) };
  };
  return { own, saves: () => saves, profile: createDriverProfile({ run }) };
}

test('every driver choice reads back as itself, and following the global profile leaves nothing behind', async () => {
  const f = driver({ global: { [SETTINGS.srOverride]: 1, [SETTINGS.srPreset]: 12 } });
  const first = await f.profile.read('Endfield.exe');
  assert.deepEqual([first.driver, first.maxFrames, first.profile.model, first.profile.global.model], ['621.47', 6, 'inherit', 'L']);
  for (const change of [...['latest', 'k', 'l', 'm', 'game', 'inherit'].map(model => ({ model })),
    ...['dlaa', 'quality', 'balanced', 'performance', 'ultra', 'game', 'inherit'].map(quality => ({ quality })),
    ...['2', '3', '4', '5', '6', 'dynamic', 'game', 'inherit'].map(frames => ({ frames }))]) {
    const [[name, value]] = Object.entries(change);
    assert.equal((await f.profile.write('Endfield.exe', change)).profile[name], value);
  }
  assert.deepEqual(f.own, {});
});

test('a multiplier the card cannot do is refused, and so is a value the driver did not keep', async () => {
  assert.deepEqual([gpuGeneration('NVIDIA GeForce RTX 4070 Ti').maxFrames, gpuGeneration('NVIDIA GeForce RTX 3080').maxFrames, driverVersion('32.0.15.9186')], [2, 1, '591.86']);
  const older = driver({ gpu: 'NVIDIA GeForce RTX 4070 Ti' });
  await assert.rejects(older.profile.write('Endfield.exe', { frames: '4' }), /Unsupported/);
  assert.deepEqual(older.own, {});
  await assert.rejects(driver({ refuse: [SETTINGS.srPreset] }).profile.write('Endfield.exe', { model: 'latest' }), /kept model=/);
});

test('a driver session that comes up empty is read again and never saved', async () => {
  const global = { [SETTINGS.srOverride]: 1, [SETTINGS.srPreset]: 12 };
  assert.equal((await driver({ global, empty: [1] }).profile.read('Endfield.exe')).profile.global.model, 'L');
  // The second session is the one that would save.
  const f = driver({ global, empty: [2] });
  assert.equal((await f.profile.write('Endfield.exe', { model: 'k' })).profile.model, 'k');
  assert.equal(f.saves(), 1);
  const never = driver({ global, empty: [2, 4] });
  await assert.rejects(never.profile.write('Endfield.exe', { model: 'k' }), /incomplete settings/);
  assert.deepEqual([never.saves(), never.own], [0, {}]);
});

test('OptiScaler settings change only their own lines', () => {
  const before = '; mine\r\n[Upscalers]\r\nDx12Upscaler=auto\r\n; note\r\n\r\n[Menu]\r\nScale=1.5\r\n';
  const after = writeIni(before, { 'Upscalers.Dx12Upscaler': 'xess', 'Upscalers.VulkanUpscaler': 'xess', 'DlssNr.Enabled': 'true' });
  assert.equal(after, '; mine\r\n[Upscalers]\r\nDx12Upscaler=xess\r\n; note\r\nVulkanUpscaler=xess\r\n\r\n[Menu]\r\nScale=1.5\r\n\r\n[DlssNr]\r\nEnabled=true\r\n');
  assert.equal(writeIni(after, { 'DlssNr.Enabled': 'true' }), after);
});

function fixture(t) {
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-enhance-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), temporary); fs.rmSync(root, { recursive: true, force: true }); });
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); return file; };
  const app = path.join(root, 'package'), game = path.join(root, 'game'), data = path.join(root, 'data');
  function pack(revision) {
    const files = { 'OptiScaler.dll': 'opti ' + revision, 'nvngx.dll_dlssnr.dll': 'forwarder', 'libraries/libxess.dll': 'xess' };
    for (const [name, bytes] of Object.entries(files)) write(path.join(app, name), bytes);
    write(path.join(app, 'component.json'), JSON.stringify({ source: 'https://github.com/QAQ-Revival/OptiScaler', sourceCommit: 'a'.repeat(40), version: '10.0.0', files: Object.fromEntries(Object.entries(files).map(([name, bytes]) => [name, sha(bytes)])) }));
  }
  pack(1);
  fs.mkdirSync(game);
  const state = { running: false, ready: true, signed: NVIDIA };
  const assertStopped = async () => { if (state.running) throw Error('game running'); };
  const service = createOptiScalerService({
    root: data, packageDirectory: () => app, signature: async () => state.signed,
    hosts: {
      endfield: { kind: 'loader', reason: 'needsEfmr', ready: () => state.ready, assertStopped },
      'wuthering-waves': { kind: 'proxy', reason: 'gameMissing', ready: () => true, directory: () => game, assertStopped }
    }
  });
  const model = write(path.join(root, 'nvngx_dlssnr.dll'), 'weights DLSSNR weights');
  return { root, app, game, data, state, service, write, model, pack, placed: () => fs.readdirSync(game).sort() };
}

test('the loader takes OptiScaler from the data folder while XeSS or DLSS 5 needs it, and nothing otherwise', async t => {
  const f = fixture(t), ini = path.join(f.data, 'games/endfield/OptiScaler.ini');
  const status = () => f.service.status('endfield', RTX50);
  assert.deepEqual(f.service.prepareLaunch('endfield'), []);
  // A strength is kept for later without loading anything.
  await f.service.setOptions('endfield', { strength: 0.5 });
  assert.deepEqual([status().enabled, status().settings.strength, f.service.prepareLaunch('endfield')], [false, 0.5, []]);
  await f.service.setOptions('endfield', { upscaler: 'xess' });
  assert.equal(status().enabled, true);
  const [dll] = f.service.prepareLaunch('endfield');
  assert.equal(dll, path.join(f.data, 'games/endfield/OptiScaler.dll'));
  const written = readIni(fs.readFileSync(ini, 'utf8'));
  assert.deepEqual([written['Upscalers.VulkanUpscaler'], written['Menu.OverlayMenu'], written['Libraries.OptiDllPath']], ['xess', 'false', path.join(f.data, 'libraries')]);
  assert.equal(fs.readFileSync(path.join(f.data, 'libraries/libxess.dll'), 'utf8'), 'xess');
  assert.deepEqual(f.placed(), []);
  f.pack(2);
  f.service.prepareLaunch('endfield');
  assert.equal(fs.readFileSync(dll, 'utf8'), 'opti 2');
  // Another loader keeps it out of the game, and leaving XeSS still works then.
  f.state.ready = false;
  await f.service.setOptions('endfield', { upscaler: 'dlss' });
  assert.deepEqual([status().enabled, status().settings.upscaler, f.service.prepareLaunch('endfield')], [false, 'dlss', []]);
  await assert.rejects(f.service.setOptions('endfield', { upscaler: 'xess' }));
  assert.deepEqual([status().enabled, status().settings.upscaler], [false, 'dlss']);
  // The first version had a switch of its own. On without a use for it means off, and choices made while it was off never counted.
  f.state.ready = true;
  const record = path.join(f.data, 'games/endfield/state.json');
  f.write(record, '{"enabled":true}');
  assert.deepEqual([f.service.prepareLaunch('endfield'), status().enabled], [[], false]);
  fs.writeFileSync(ini, writeIni(fs.readFileSync(ini, 'utf8'), { 'Upscalers.Dx12Upscaler': 'xess', 'DlssNr.Enabled': 'true' }));
  assert.deepEqual([status().settings.upscaler, status().settings.neural], ['dlss', false]);
});

test('DLSS 5 needs an RTX 50 card, a recent driver and a model NVIDIA signed', async t => {
  const f = fixture(t), blocked = gpu => f.service.status('endfield', gpu).neuralBlocked;
  assert.deepEqual([blocked({ series: 40, driver: '621.47' }), blocked({ series: 50, driver: '610.10' }), blocked(RTX50)], ['card', 'driver', 'model']);
  await assert.rejects(f.service.setOptions('endfield', { neural: true }, RTX50));
  f.state.signed = { status: 'NotSigned', subject: '' };
  await assert.rejects(f.service.importModel(f.model));
  f.state.signed = { status: 'Valid', subject: 'CN=Someone, O=Not NVIDIA Corporation' };
  await assert.rejects(f.service.importModel(f.model));
  f.state.signed = NVIDIA;
  await assert.rejects(f.service.importModel(f.write(path.join(f.root, 'other.dll'), 'something else')));
  assert.equal(f.service.status('endfield', RTX50).model, null);
  await f.service.importModel(f.model);
  assert.equal(f.service.status('endfield', RTX50).model.version, '310.8.0.0');
  await f.service.setOptions('endfield', { neural: true, scale: 0.75 }, RTX50);
  assert.deepEqual(f.service.status('endfield', RTX50).settings, { upscaler: 'dlss', neural: true, ...dlss5Defaults, scale: 0.75 });
  assert.ok(fs.existsSync(path.join(f.data, 'games/endfield/nvngx_dlssnr.dll')));
  for (const change of [{ scale: 2 }, { strength: '1' }, { strength: 9 }, { skin: -0.5 }, { style: 3 }, { autoMask: 1 }, { upscaler: 'fsr' }, { other: 1 }]) await assert.rejects(f.service.setOptions('endfield', change, RTX50));
});

test('files beside the game are placed once, never over another tool, and taken back whole', async t => {
  const f = fixture(t), at = name => path.join(f.game, name);
  f.write(at('winmm.dll'), 'another tool');
  await assert.rejects(f.service.setOptions('wuthering-waves', { upscaler: 'xess' }));
  assert.deepEqual([f.placed(), fs.readFileSync(at('winmm.dll'), 'utf8'), f.service.status('wuthering-waves', RTX50).enabled], [['winmm.dll'], 'another tool', false]);
  fs.rmSync(at('winmm.dll'));
  f.write(at('Client.exe'), 'game');
  await f.service.importModel(f.model);
  f.state.running = true;
  await assert.rejects(f.service.setOptions('wuthering-waves', { neural: true }, RTX50), /running/);
  f.state.running = false;
  await f.service.setOptions('wuthering-waves', { neural: true }, RTX50);
  assert.deepEqual(f.placed(), ['Client.exe', 'OptiScaler.ini', 'nvngx.dll_dlssnr.dll', 'nvngx_dlssnr.dll', 'winmm.dll']);
  // Saved by OptiScaler itself while the game ran: read from there, and kept once the files leave.
  fs.writeFileSync(at('OptiScaler.ini'), writeIni(fs.readFileSync(at('OptiScaler.ini'), 'utf8'), { 'DlssNr.TransferStrength': '0.6', 'Sharpness.Sharpness': '0.4' }));
  assert.equal(f.service.status('wuthering-waves', RTX50).settings.strength, 0.6);
  f.pack(2);
  assert.deepEqual(f.service.prepareLaunch('wuthering-waves'), []);
  assert.equal(fs.readFileSync(at('winmm.dll'), 'utf8'), 'opti 2');
  // DLSS 5 gives way to XeSS without a gap, and the files leave with the last of the two.
  await f.service.setOptions('wuthering-waves', { upscaler: 'xess', neural: false });
  assert.ok(f.placed().includes('winmm.dll'));
  f.state.running = true;
  await assert.rejects(f.service.setOptions('wuthering-waves', { upscaler: 'dlss' }), /running/);
  f.state.running = false;
  await f.service.setOptions('wuthering-waves', { upscaler: 'dlss' });
  assert.deepEqual(f.placed(), ['Client.exe']);
  assert.equal(f.service.status('wuthering-waves', RTX50).settings.strength, 0.6);
  assert.match(fs.readFileSync(path.join(f.data, 'games/wuthering-waves/OptiScaler.ini'), 'utf8'), /Sharpness=0\.4/);
  assert.ok(fs.existsSync(f.service.model));
  // A file someone replaced after it was placed stays.
  await f.service.setOptions('wuthering-waves', { upscaler: 'xess' });
  fs.rmSync(at('winmm.dll'));
  f.write(at('winmm.dll'), 'replaced later');
  assert.throws(() => f.service.prepareLaunch('wuthering-waves'));
  assert.equal(fs.readFileSync(at('winmm.dll'), 'utf8'), 'replaced later');
  await f.service.setOptions('wuthering-waves', { upscaler: 'dlss' });
  assert.deepEqual(f.placed(), ['Client.exe', 'winmm.dll']);
});

test('DLSS is found in an engine plug-in folder, not in game content', t => {
  const f = fixture(t);
  f.write(path.join(f.game, 'Engine/Plugins/Runtime/Nvidia/DLSS/Binaries/ThirdParty/Win64/nvngx_dlss.dll'), 'sr');
  f.write(path.join(f.game, 'Client/Content/nvngx_dlssg.dll'), 'fg');
  assert.deepEqual(Object.keys(findDlss(f.game)), ['upscaling']);
  assert.deepEqual(findDlss(''), {});
});

test('a running game takes the switch, the values and the key at once, and a switch made in the game survives them', async t => {
  const f = fixture(t), home = path.join(f.data, 'games/endfield'), id = 'endfield';
  const sent = () => Object.fromEntries(fs.readFileSync(path.join(home, 'dlss5-live.ini'), 'utf8').trim().split('\n').map(line => line.split('=')).map(([name, value]) => [name, Number(value)]));
  const answer = (enabled, age = 0) => {
    const file = f.write(path.join(home, 'dlss5-status.json'), JSON.stringify({ pid: 1, enabled, running: enabled, cost: 2.5, reason: '' }));
    const time = new Date(Date.now() - age);
    fs.utimesSync(file, time, time);
  };
  await f.service.importModel(f.model);
  await f.service.setOptions(id, { neural: true }, RTX50);
  f.service.prepareLaunch(id);
  const first = sent();
  assert.deepEqual([first.enabled, first.key, first.modifiers, first.end], [1, 0x75, 1, 1]);
  for (const [name, item] of Object.entries(DLSS5_PARAMETERS)) assert.equal(first[item.ini], Number(dlss5Defaults[name]), name);
  assert.equal(readIni(fs.readFileSync(path.join(home, 'OptiScaler.ini'), 'utf8'))['DlssNr.LiveFile'], path.join(home, 'dlss5-live.ini'));
  await assert.rejects(f.service.setLive(id, false), undefined, 'nothing to switch without a game');
  // From here the game runs, and its files cannot be replaced.
  f.state.running = true;
  answer(true);
  await f.service.setOptions(id, { strength: 0.6, autoMask: false, skin: 0.5 });
  let now = sent();
  assert.deepEqual([now.revision, now.TransferStrength, now.AutoMask, now.SkinStructure], [first.revision, 0.6, 0, 0.5], 'a value alone leaves the switch');
  await f.service.setLive(id, false);
  now = sent();
  assert.deepEqual([now.revision, now.enabled], [first.revision + 1, 0]);
  assert.equal(f.service.status(id, RTX50).settings.neural, true, 'the switch in the game is for this run only');
  answer(false);
  await f.service.setHotkey({ key: 0x47, modifiers: 2 });
  assert.deepEqual([sent().key, sent().modifiers, sent().revision, sent().enabled], [0x47, 2, now.revision, 0]);
  await assert.rejects(f.service.setHotkey({ key: 0x47, modifiers: 0 }), undefined, 'a bare letter would fire while typing');
  // Off for good: the game obeys now, and the next launch goes without the DLL.
  await f.service.setOptions(id, { neural: false });
  assert.equal(sent().enabled, 0);
  assert.ok(f.service.panel(id).available);
  // Another upscaler waits for the next launch and leaves the running game as it is.
  now = sent();
  await f.service.setOptions(id, { upscaler: 'xess' });
  assert.deepEqual([sent().revision, f.service.status(id, RTX50).settings.upscaler], [now.revision, 'xess']);
  // Without either, OptiScaler has to come out, which a running game does not allow.
  await assert.rejects(f.service.setOptions(id, { upscaler: 'dlss' }), /running/);
  await assert.rejects(f.service.importModel(f.model));
  answer(false, 60000);
  assert.equal(f.service.panel(id).live, null, 'a status nobody renews belongs to a game that ended');
  f.state.running = false;
  await f.service.setOptions(id, { upscaler: 'dlss' });
  assert.deepEqual(f.service.prepareLaunch(id), []);
  await f.service.setOptions(id, { neural: true }, RTX50);
  assert.equal(f.service.status(id, RTX50).settings.strength, 0.6, 'values outlive the switch');
  assert.ok(sent().revision > now.revision && sent().enabled === 1);
});

test('shortcuts for the game name a real key', () => {
  const press = (code, held = {}) => dlss5HotkeyFromEvent({ code, ...held });
  assert.equal(dlss5HotkeyLabel(press('F6', { ctrlKey: true })), 'Ctrl + F6');
  assert.equal(dlss5HotkeyLabel(press('KeyG', { altKey: true, shiftKey: true })), 'Alt + Shift + G');
  assert.equal(dlss5HotkeyLabel(press('Numpad5')), 'Num 5');
  for (const code of ['KeyG', 'Escape', 'ControlLeft', 'Enter']) assert.equal(press(code), null, code);
  assert.ok(validDlss5Hotkey({ key: 0, modifiers: 0 }) && !validDlss5Hotkey({ key: 0x1b, modifiers: 1 }) && !validDlss5Hotkey(null));
});

test('the model download takes only the pinned archive with the pinned library, and can be stopped', async t => {
  const f = fixture(t), library = Buffer.from('DLSSNR weights'), zip = createZip([{ name: 'nvngx_dlssnr.dll', bytes: library }]);
  const model = { url: 'https://example.test/model.zip', archive: sha(zip), library: sha(library), libraryBytes: library.length };
  const directory = path.join(f.root, 'incoming'), seen = [];
  const get = (extra = {}, fetch = async () => new Response(zip, { headers: { 'content-length': String(zip.length) } })) => downloadModel({ fetch, directory, model: { ...model, ...extra }, onBytes: (...at) => seen.push(at) });
  assert.deepEqual(fs.readFileSync(await get()), library);
  assert.deepEqual(seen.at(-1), [zip.length, zip.length]);
  fs.rmSync(directory, { recursive: true });
  for (const extra of [{ archive: sha('other') }, { library: sha('other') }, { libraryBytes: 1 }]) await assert.rejects(get(extra));
  await assert.rejects(get({}, async () => new Response('gone', { status: 404 })), /404/);
  assert.ok(!fs.existsSync(directory), 'nothing unchecked reaches the disk');
  const standing = async (_, { signal }) => new Response(new ReadableStream({ start(stream) { stream.enqueue(new Uint8Array(4)); signal.addEventListener('abort', () => stream.error(Error('aborted'))); } }));
  const controller = new AbortController();
  const stopped = downloadModel({ fetch: standing, directory, model, signal: controller.signal });
  setTimeout(() => controller.abort(), 20);
  await assert.rejects(stopped, error => error.canceled === true);
  await assert.rejects(downloadModel({ fetch: standing, directory, model, stall: 30 }), error => !error.canceled);
});
