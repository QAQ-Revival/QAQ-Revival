const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { createMiForksService } = require('../app/src/main/install/mi-forks.cjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const files = ['Core/EFMI/MergedSkeleton.ini', 'Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.hlsl', 'Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.cs_5_0.8000.bin'];
const crlf = index => 'official core ' + index + '\r\n';
// Enough of a DLL to carry a version resource. Never loaded.
function numbered(name, major, minor, patch) {
  const info = Buffer.alloc(16);
  info.writeUInt32LE(0xfeef04bd, 0);
  info.writeUInt32LE(major * 65536 + minor, 8);
  info.writeUInt32LE(patch * 65536, 12);
  return Buffer.concat([Buffer.from(name), info]);
}
function fixture(t) {
  const temporary = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temporary, 'qaqr-mi-forks-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), temporary); fs.rmSync(root, { recursive: true, force: true }); });
  const miRoot = path.join(root, 'EFMI'), app = path.join(root, 'app'), download = path.join(root, 'download/d3d11.dll');
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); };
  write(path.join(miRoot, 'd3dx.ini'), '[Constants]\n');
  write(path.join(miRoot, 'd3d11.dll'), 'official');
  write(path.join(miRoot, 'd3dx_user.ini'), 'persistent-state');
  write(path.join(miRoot, 'Mods/kept.ini'), 'keep mod');
  write(download, 'official');
  function bundle(name, repository, contents, extra) {
    const directory = path.join(app, 'local-components', name), hashes = {};
    for (const [relative, bytes] of Object.entries(contents)) { write(path.join(directory, relative), bytes); hashes[relative] = sha(bytes); }
    write(path.join(directory, 'component.json'), JSON.stringify({ source: 'https://github.com/QAQ-Revival/' + repository, sourceCommit: 'a'.repeat(40), files: hashes, ...extra }));
  }
  bundle('xxmi-runtime', 'XXMI-Libs-Package', { 'd3d11.dll': 'maintained runtime' }, { activityProtocol: 1, compatibleRuntimeHashes: [sha('official')] });
  const core = {}, compatibleFiles = {};
  for (const [index, relative] of files.entries()) {
    core[relative] = 'repaired core ' + index;
    compatibleFiles[relative] = [sha('earlier fix ' + index), null];
    if (index !== 2) { core['official/' + relative] = crlf(index); write(path.join(miRoot, relative), crlf(index)); }
  }
  bundle('efmi-core', 'EFMI-Package', core, { compatibleFiles, version: '1.4.8.2', official: { version: '1.4.8', commit: 'b'.repeat(40), files: files.slice(0, 2) } });
  // The official runtime QAQR has downloaded, or null.
  const official = { current: { version: '1.2.2', file: download } };
  const service = createMiForksService({ bundleRoots: [app], resolveInstallation: () => ({ miRoot }), officialRuntime: () => official.current });
  const component = (id, gameId = 'endfield') => service.status(gameId).components.find(item => item.id === id);
  return { root, app, miRoot, download, official, service, component, bundle, write };
}

test('default installation uses available fixes without enabling an inactive runtime or replacing an unknown one', t => {
  const f = fixture(t);
  assert.deepEqual(f.service.preferForks('endfield', { runtimeEnabled: false }).changed, ['core']);
  assert.equal(f.component('runtime').local.kind, 'official');
  assert.deepEqual(f.service.preferForks('endfield').changed, ['runtime']);
  assert.deepEqual(f.service.preferForks('endfield').changed, []);
  f.write(path.join(f.miRoot, 'd3d11.dll'), 'hand placed');
  const result = f.service.preferForks('endfield');
  assert.deepEqual([result.changed, result.pending.map(item => item.component)], [[], ['runtime']]);
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'd3d11.dll'), 'utf8'), 'hand placed');
});

test('the two forks switch independently, keep settings and Mods, and leave no backups behind', t => {
  const f = fixture(t);
  assert.deepEqual(f.component('runtime').local, { kind: 'official', version: '1.2.2' });
  assert.deepEqual(f.component('core').local, { kind: 'official', version: '1.4.8' });

  f.service.change('endfield', 'runtime', 'fork');
  assert.equal(f.component('runtime').local.kind, 'fork');
  assert.equal(f.component('core').local.kind, 'official');
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), crlf(0));

  f.service.change('endfield', 'core', 'fork');
  assert.equal(f.component('core').local.build, 'a'.repeat(12));
  assert.equal(f.component('core').local.version, '1.4.8.2', 'the fix is numbered upstream version plus QAQR patch');
  assert.equal(f.component('core').official.version, '1.4.8');
  for (const [index, relative] of files.entries()) assert.equal(fs.readFileSync(path.join(f.miRoot, relative), 'utf8'), 'repaired core ' + index);

  f.service.change('endfield', 'runtime', 'official');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'd3d11.dll'), 'utf8'), 'official');
  assert.equal(f.component('core').local.kind, 'fork');

  f.service.change('endfield', 'core', 'official');
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), crlf(0));
  assert.equal(fs.existsSync(path.join(f.miRoot, files[2])), false);

  assert.equal(fs.readFileSync(path.join(f.miRoot, 'd3dx_user.ini'), 'utf8'), 'persistent-state');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'Mods/kept.ini'), 'utf8'), 'keep mod');
  assert.deepEqual(fs.readdirSync(f.root).sort(), ['EFMI', 'app', 'download']);
  assert(!fs.readdirSync(f.miRoot, { recursive: true }).some(name => name.includes('.qaqr-update-')));
});

test('newer official releases are read from disk and never keep the fix out', t => {
  const f = fixture(t);
  f.service.change('endfield', 'runtime', 'fork');
  f.service.change('endfield', 'core', 'fork');

  // A newer official runtime is downloaded, one the fix's package does not list.
  f.official.current = { version: '1.2.3', file: f.download };
  f.write(f.download, 'official next');
  assert.equal(f.component('runtime').local.kind, 'fork');
  assert.equal(f.component('runtime').official.version, '1.2.3');
  f.service.change('endfield', 'runtime', 'official');
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'd3d11.dll'), 'utf8'), 'official next');
  assert.deepEqual(f.component('runtime').local, { kind: 'official', version: '1.2.3' });
  assert.deepEqual([f.component('runtime').canUseFork, f.component('runtime').confirmReplace, f.component('runtime').reason], [true, false, null]);
  f.service.change('endfield', 'runtime', 'fork');
  assert.equal(f.component('runtime').local.kind, 'fork');

  // A new Core brings files of its own. The fix can still go over them, but they are in no version QAQR
  // holds, so nothing replaces them before the user has agreed to lose them.
  f.write(path.join(f.miRoot, files[0]), 'official next ini');
  f.write(path.join(f.miRoot, files[1]), 'official next hlsl');
  f.write(path.join(f.miRoot, 'Core/EFMI/main.ini'), '[Constants]\nglobal $version = 1.49\n');
  const core = f.component('core');
  assert.deepEqual(core.local, { kind: 'official', version: '1.4.9' });
  assert.equal(core.canUseFork, true);
  assert.equal(core.confirmReplace, true);
  assert.deepEqual(f.service.preferForks('endfield').changed, [], 'nothing unrecognized is replaced unasked');
  assert.throws(() => f.service.change('endfield', 'core', 'fork'), { code: 'confirmRequired' });
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), 'official next ini');
  f.service.change('endfield', 'core', 'fork', { confirmed: true });
  assert.equal(f.component('core').local.kind, 'fork');
});

test('a Core of another version takes the fix and only says the versions differ', t => {
  const f = fixture(t);
  // The official files the fix replaces are the same in the next version, as in EFMI 1.5.0 and 1.5.1.
  f.write(path.join(f.miRoot, 'Core/EFMI/main.ini'), '[Constants]\nglobal $version = 1.49\n');
  let core = f.component('core');
  assert.deepEqual(core.local, { kind: 'official', version: '1.4.9' });
  assert.equal(core.canUseFork, true);
  assert.equal(core.confirmReplace, false);
  assert.equal(core.reason, null);
  assert.match(core.note, /1\.4\.8.*1\.4\.9/);
  f.service.change('endfield', 'core', 'fork');
  core = f.component('core');
  assert.equal(core.local.kind, 'fork');
  assert.equal(core.local.version, '1.4.8.2', 'the fix keeps the number of the version it was built on');
  assert.equal(core.official.version, '1.4.9', 'the official line shows the Core that is installed');
  assert.equal(core.canUseOfficial, true);
  f.service.change('endfield', 'core', 'official');
  assert.deepEqual(f.component('core').local, { kind: 'official', version: '1.4.9' });
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), crlf(0));

  // The same goes for an older Core, and a matching one has nothing to say.
  f.write(path.join(f.miRoot, 'Core/EFMI/main.ini'), '[Constants]\nglobal $version = 1.47\n');
  assert.deepEqual(f.service.preferForks('endfield', { runtimeEnabled: false }).changed, ['core']);
  assert.equal(f.component('core').official.version, '1.4.7');
  f.write(path.join(f.miRoot, 'Core/EFMI/main.ini'), '[Constants]\nglobal $version = 1.48\n');
  assert.equal(f.component('core').note, null);
});

test('all supported MI games expose official runtime and Core updates', t => {
  const f = fixture(t);
  for (const [game, importer] of [['endfield', 'EFMI'], ['wuthering-waves', 'WWMI'], ['genshin-impact', 'GIMI'], ['zzz', 'ZZMI'], ['honkai-star-rail', 'SRMI']]) {
    f.write(path.join(f.miRoot, 'Core', importer, importer === 'WWMI' ? 'WuWa-Model-Importer.ini' : 'main.ini'), `global $${importer === 'WWMI' ? 'wwmi_' : ''}version = 1.48\n`);
    const state = f.service.status(game);
    assert.equal(state.components.length, 2);
    assert.equal(state.components.every(item => item.canUpdateOfficial), true);
    assert.equal(state.components[1].local.version, '1.4.8');
    if (importer !== 'EFMI') {
      assert.equal(state.components[1].switchable, false);
      assert.throws(() => f.service.change(game, 'core', 'fork'), { code: 'unsupported' });
    }
  }
});

test('older fixes can move either way, and unknown files are only replaced after confirmation', t => {
  const f = fixture(t);
  f.write(path.join(f.miRoot, files[0]), 'earlier fix 0');
  f.write(path.join(f.miRoot, files[1]), 'earlier fix 1');
  assert.equal(f.component('core').local.kind, 'outdated');
  assert.equal(f.component('core').canUseFork, true);
  assert.equal(f.component('core').canUseOfficial, true);
  f.service.change('endfield', 'core', 'fork');
  assert.equal(f.component('core').local.kind, 'fork');

  f.write(path.join(f.miRoot, files[0]), 'hand edit');
  assert.equal(f.component('core').local.kind, 'other');
  assert.throws(() => f.service.change('endfield', 'core', 'fork'), { code: 'unknownCore' });
  assert.throws(() => f.service.change('endfield', 'core', 'official'), { code: 'confirmRequired' });
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), 'hand edit');
  f.service.change('endfield', 'core', 'official', { confirmed: true });
  assert.equal(f.component('core').local.kind, 'official');

  f.write(path.join(f.miRoot, 'd3d11.dll'), 'unknown runtime');
  assert.equal(f.component('runtime').local.kind, 'other');
  for (const target of ['fork', 'official']) assert.throws(() => f.service.change('endfield', 'runtime', target), { code: 'confirmRequired' });
  assert.equal(fs.readFileSync(path.join(f.miRoot, 'd3d11.dll'), 'utf8'), 'unknown runtime');
  f.service.change('endfield', 'runtime', 'fork', { confirmed: true });
  assert.equal(f.component('runtime').local.kind, 'fork');
});

test('without a download an official runtime is known from the fix\'s package, and the way back asks for one', t => {
  const f = fixture(t), dll = numbered('official', 1, 4, 6);
  f.official.current = null;
  f.bundle('xxmi-runtime', 'XXMI-Libs-Package', { 'd3d11.dll': 'maintained runtime' }, { activityProtocol: 1, compatibleRuntimeHashes: [sha(dll)] });
  f.write(path.join(f.miRoot, 'd3d11.dll'), dll);
  assert.deepEqual([f.component('runtime').local, f.component('runtime').official, f.component('runtime').confirmReplace], [{ kind: 'official', version: '1.4.6' }, null, false]);
  f.service.change('endfield', 'runtime', 'fork');
  assert.equal(f.component('runtime').canUseOfficial, true, 'the switch stays open: it downloads the official build first');
  assert.throws(() => f.service.change('endfield', 'runtime', 'official'), { code: 'officialMissing' });
  assert.equal(f.component('runtime').local.kind, 'fork');

  // Leaving Vulkan takes the build of the channel, or whichever there is.
  assert.equal(f.service.dx11Runtime('endfield', 'official').channel, 'fork');
  f.official.current = { version: '1.2.2', file: f.download };
  assert.deepEqual(f.service.dx11Runtime('endfield', 'official'), { channel: 'official', bytes: Buffer.from('official') });
  fs.rmSync(path.join(f.app, 'local-components/xxmi-runtime'), { recursive: true });
  assert.equal(f.service.dx11Runtime('endfield', 'fork').channel, 'official');
  f.official.current = null;
  assert.throws(() => f.service.dx11Runtime('endfield', 'fork'), { code: 'officialMissing' });
});

test('a failed switch rolls back the files it already wrote', t => {
  const f = fixture(t), originalRename = fs.renameSync;
  let failed = false;
  fs.renameSync = (from, to) => {
    if (!failed && to === path.join(f.miRoot, files[1])) { failed = true; throw Object.assign(Error('test sharing violation'), { code: 'EBUSY' }); }
    return originalRename(from, to);
  };
  try { assert.throws(() => f.service.change('endfield', 'core', 'fork'), { code: 'writeFailed' }); }
  finally { fs.renameSync = originalRename; }
  assert.equal(fs.readFileSync(path.join(f.miRoot, files[0]), 'utf8'), crlf(0));
  assert.equal(f.component('core').local.kind, 'official');
});
