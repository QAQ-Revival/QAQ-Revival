const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { createDriverProfile, gpuGeneration, driverVersion, SETTINGS } = require('../app/src/main/games/enhance/driver-profile.cjs');
const { findDlss } = require('../app/src/main/games/enhance/dlss-files.cjs');
const { createOptiScalerService, readIni, writeIni } = require('../app/src/main/games/enhance/optiscaler.cjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const NVIDIA = { status: 'Valid', subject: 'CN=NVIDIA Corporation, OU=1, O=NVIDIA Corporation, L=Santa Clara, S=California, C=US', version: '310.8.0.0' };
const RTX50 = { series: 50, driver: '621.47' };

// The driver as the script reports it: a game profile over the global one.
function driver({ gpu = 'NVIDIA GeForce RTX 5080', own = {}, global = {}, refuse = [] } = {}) {
  const run = async ({ ids, writes }) => {
    for (const item of writes) {
      const [id, value] = item.split('=');
      if (refuse.includes(Number(id))) continue;
      if (value === '-') delete own[id]; else own[id] = Number(value);
    }
    return { vendor: 'nvidia', gpu, driver: '32.0.16.2147', values: Object.fromEntries(ids.map(id => [id, id in own ? [0, own[id]] : id in global ? [1, global[id]] : null])) };
  };
  return { own, profile: createDriverProfile({ run }) };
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
    write(path.join(app, 'component.json'), JSON.stringify({ source: 'https://github.com/Dagherbou/OptiScaler_DLSSNR', sourceCommit: 'a'.repeat(40), version: '10.0.0', files: Object.fromEntries(Object.entries(files).map(([name, bytes]) => [name, sha(bytes)])) }));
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
  assert.deepEqual(f.service.status('endfield', RTX50).settings, { upscaler: 'dlss', neural: true, strength: 1, colour: 1, scale: 0.75 });
  assert.ok(fs.existsSync(path.join(f.data, 'games/endfield/nvngx_dlssnr.dll')));
  for (const change of [{ scale: 2 }, { strength: '1' }, { upscaler: 'fsr' }, { other: 1 }]) await assert.rejects(f.service.setOptions('endfield', change, RTX50));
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
