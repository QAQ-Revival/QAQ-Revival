'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const AdmZip = require('../app/node_modules/adm-zip');
const { createRedactor, sanitizeConfig, readTail, buildDiagnosticPackage } = require('../app/src/main/system/diagnostics.cjs');
const buckets = require('../app/src/main/system/cache-buckets.cjs');

const results = path.resolve(__dirname, '../test-results');
function scratch(t, name) {
  fs.mkdirSync(results, { recursive: true });
  const root = fs.mkdtempSync(path.join(results, name));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  return root;
}
function write(file, text = 'x', time) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
  if (time) fs.utimesSync(file, time / 1000, time / 1000);
  return file;
}

const redact = createRedactor({
  home: 'C:\\Users\\Alice Wong',
  users: ['Alice Wong', 'alicew'],
  hosts: ['DESKTOP-7F3K2Q'],
  secrets: ['6c1d0f4e-9a2b-4c3d-8e7f-001122334455']
});

test('diagnostic text loses profile paths, names, contacts, secrets and player ids but keeps loader counters', () => {
  const input = [
    'Loading C:\\Users\\Alice Wong\\AppData\\Roaming\\QAQ-Revival\\config.json and c:/users/alice wong/Desktop/mod.zip',
    '{"modsPath": "C:\\\\Users\\\\Alice Wong\\\\Mods", "other": "D:\\\\Users\\\\bob\\\\x"}',
    'machine DESKTOP-7F3K2Q user alicew mail alice.wong@example.com',
    'GET https://qaqm.top/api/startup-notice?client=6c1d0f4e-9a2b-4c3d-8e7f-001122334455&lang=zh',
    'proxy http://bob:hunter2@10.0.0.2:8080/ and https://mega.nz/file/AbCd#k3yMaterial',
    'Authorization: Bearer abcdefghijklmnop',
    'Cookie: session=abc; cf_clearance=xyz',
    'token=15 async=1 request=00000 token=ghp_0123456789abcdefghijABCDEFGHIJ',
    'api_key = "sk-live-0123456789abcdef" "password":"p@ss word" uid=1234567890 UID controls requested=31',
    'clientId 6c1d0f4e-9a2b-4c3d-8e7f-001122334455'
  ].join('\n');
  const output = redact(input);
  for (const secret of ['Alice', 'alice', 'bob', 'DESKTOP-7F3K2Q', 'example.com', 'hunter2', 'k3yMaterial', 'abcdefghijklmnop', 'cf_clearance=xyz', 'ghp_', 'sk-live', 'p@ss', '1234567890', '6c1d0f4e', 'lang=zh']) {
    assert(!output.includes(secret), `${secret} survived:\n${output}`);
  }
  assert.match(output, /%USERPROFILE%\\AppData\\Roaming\\QAQ-Revival\\config\.json/);
  assert.match(output, /D:\\\\Users\\\\<user>\\\\x/);
  assert.match(output, /machine <host> user <user> mail <email>/);
  assert.match(output, /token=15 async=1 request=00000/, 'counters in EFF logs stay readable');
  assert.match(output, /UID controls requested=31/);
  assert.match(output, /https:\/\/qaqm\.top\/api\/startup-notice\?client=<redacted>/);
});

test('the configuration keeps the settings a diagnosis needs and drops or counts the rest', () => {
  const config = {
    language: 'zh-CN', activeGameId: 'endfield', clientId: 'secret-client', serverUrl: 'https://user:pw@example.com',
    overlayAutoReloadCommand: 'C:\\Users\\Alice Wong\\helper.exe', newSecretSetting: 'abc',
    modsPath: 'C:\\Users\\Alice Wong\\Mods',
    games: [{ id: 'endfield', gamePath: 'C:\\Users\\Alice Wong\\Games\\Endfield.exe', primaryLoader: 'efmr', launchArgs: '-force-d3d11 -token abcdef --popupwindow', futureField: 'x' }],
    characterUsage: { a: 1, b: 2 },
    modAddedAt: { 'game:endfield': { 'x/y': 1, 'x/z': 2 } },
    persistBridgeTracking: { 'c:\\users\\alice wong\\efmi': { enabledStateFiles: ['a', 'b'], recentStateFiles: ['a'] } }
  };
  const result = sanitizeConfig(config, redact);
  const text = JSON.stringify(result);
  assert.equal(result.activeGameId, 'endfield');
  assert.equal(result.modsPath, '%USERPROFILE%\\Mods');
  assert.deepEqual(result.games[0].launchSwitches, ['-force-d3d11', '-token', '--popupwindow']);
  assert.deepEqual(result.games[0].omittedFields, ['futureField']);
  assert.equal(result.games[0].primaryLoader, 'efmr');
  assert.deepEqual(result.counts.characterUsage, 2);
  assert.deepEqual(result.counts.modAddedAt, { 'game:endfield': 2 });
  assert.deepEqual(Object.values(result.counts.persistBridgeTracking), [{ enabledStateFiles: 2, recentStateFiles: 1 }]);
  assert.deepEqual(result.omittedFields.sort(), ['clientId', 'newSecretSetting', 'overlayAutoReloadCommand', 'serverUrl']);
  for (const secret of ['secret-client', 'pw@', 'abcdef', 'Alice', 'alice', 'x/y']) assert(!text.includes(secret), `${secret} survived`);
});

test('a large log contributes only its last whole lines, UTF-16 logs included', t => {
  const root = scratch(t, 'diagnostic-tail-');
  const lines = Array.from({ length: 4000 }, (_, index) => `line ${index} 日志`);
  const file = write(path.join(root, 'big.log'), lines.join('\n') + '\n');
  const tail = readTail(file, 4096);
  assert.equal(tail.truncated, true);
  assert.equal(tail.size, fs.statSync(file).size);
  assert(Buffer.byteLength(tail.text) <= 4096);
  assert.match(tail.text, /^line \d+ 日志\n/, 'starts at a whole line');
  assert.match(tail.text, /line 3999 日志\n$/);
  const wide = path.join(root, 'wide.log');
  fs.writeFileSync(wide, Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(lines.join('\r\n'), 'utf16le')]));
  const wideTail = readTail(wide, 1001);
  assert.equal(wideTail.truncated, true);
  assert.match(wideTail.text, /^line \d+ 日志\r\n/);
  assert.match(wideTail.text, /line 3999 日志$/);
  assert.equal(readTail(write(path.join(root, 'small.log'), '\uFEFFwhole\n')).text, 'whole\n');
});

test('the package holds redacted copies, notes truncation and lists files it could not find', t => {
  const root = scratch(t, 'diagnostic-package-');
  const log = write(path.join(root, 'efmr.log'), 'EFMR ready\n' + 'x'.repeat(200) + '\nopened C:\\Users\\Alice Wong\\efmr.log\n');
  const built = buildDiagnosticPackage({
    redact, limit: 64,
    summary: { app: { version: '1.3.0' }, paths: { userData: 'C:\\Users\\Alice Wong\\AppData\\Roaming\\QAQ-Revival' } },
    sources: [
      { name: 'loaders/EFMR/efmr.log', file: log },
      { name: 'loaders/EFF/eff_log.txt', file: path.join(root, 'missing.txt') },
      { name: 'manager/config.json', json: { modsPath: 'C:\\Users\\Alice Wong\\Mods' } }
    ]
  });
  assert.deepEqual(built.missing, ['loaders/EFF/eff_log.txt']);
  const zip = new AdmZip(built.buffer);
  assert.deepEqual(zip.getEntries().map(entry => entry.entryName).sort(), ['loaders/EFMR/efmr.log', 'manager/config.json', 'summary.json']);
  const all = zip.getEntries().map(entry => entry.getData().toString('utf8')).join('\n');
  assert(!/alice/i.test(all));
  assert.match(zip.readAsText('loaders/EFMR/efmr.log'), /^\[Only the last 64 bytes of \d+ are included\]\nopened %USERPROFILE%\\efmr\.log\n$/);
  const summary = JSON.parse(zip.readAsText('summary.json'));
  assert.equal(summary.files.find(file => file.name === 'loaders/EFMR/efmr.log').truncatedFrom, fs.statSync(log).size);
  assert.deepEqual(summary.missing, ['loaders/EFF/eff_log.txt']);
});

test('the download bucket offers only unreferenced downloads from earlier runs and never foreign files', t => {
  const root = scratch(t, 'cache-downloads-');
  // Files made here count as made before the manager started; a later write marks one as this run's.
  const startedAt = Date.now() + 60000, later = startedAt + 60000;
  const old = write(path.join(root, '0123456789abcdef-old.zip'), 'old');
  write(path.join(root, '0123456789abcdef-recent.zip'), 'new', later);
  const resumable = write(path.join(root, 'fedcba9876543210-paused.zip'), 'part');
  write(path.join(root, 'my-own-file.zip'), 'user');
  const orphanMega = path.join(root, 'MEGA', '7add36da-42f3-4956-b525-815d32171104');
  write(path.join(orphanMega, 'a.zip'), 'abcd');
  const keptMega = path.join(root, 'MEGA', '11111111-2222-4333-8444-555555555555');
  write(path.join(keptMega, 'b.zip'), 'b');
  const keptSite = write(path.join(root, 'sites', '22222222-2222-4333-8444-555555555555', 'c.zip'), 'c');
  write(path.join(root, 'QAQR_TempExtract', '.qaqm-batch-1', 'x'), 'x');
  const items = buckets.downloadCacheItems({ dir: root, referenced: [resumable, keptMega.toUpperCase(), keptSite], startedAt });
  assert.deepEqual(items.map(item => item.path).sort(), [old, orphanMega].sort());
  assert.equal(buckets.total(items), 7);
});

test('temporary leftovers count only when an earlier run made them', t => {
  const root = scratch(t, 'cache-temp-');
  const startedAt = Date.now() + 60000, later = startedAt + 60000;
  const extract = path.join(root, 'QAQR_TempExtract'), system = path.join(root, 'Temp');
  write(path.join(extract, '.qaqm-batch-1-0', 'a'), 'aa');
  write(path.join(extract, '.qaqm-peek-2', 'b'), 'b');
  fs.utimesSync(path.join(extract, '.qaqm-peek-2'), later / 1000, later / 1000);
  write(path.join(extract, 'unrelated', 'c'), 'c');
  write(path.join(system, 'qaqm-xor-123.zip'), 'zip');
  write(path.join(system, 'other-app.tmp'), 'tmp');
  const found = buckets.tempItems({ extractRoots: [extract, extract.toUpperCase()], systemTemp: system, startedAt });
  assert.deepEqual(found.map(item => path.basename(item.path)).sort(), ['.qaqm-batch-1-0', 'qaqm-xor-123.zip']);
  assert.equal(buckets.total(found), 5);
  assert.deepEqual(buckets.tempItems({ extractRoots: [extract], systemTemp: system, startedAt: Date.now() - 60000 }), [], 'nothing this run made');
});

test('component stores offer only releases nothing reads and keep any package whose state is unsettled', t => {
  const root = scratch(t, 'cache-components-');
  const store = path.join(root, 'Components');
  const commit = name => name.repeat(40).slice(0, 40);
  write(path.join(store, 'eff', commit('a'), 'component.json'));
  write(path.join(store, 'eff', commit('b'), 'component.json'));
  write(path.join(store, 'eff', '.incoming-x', 'part'));
  write(path.join(store, 'eff', 'catalog.json'));
  write(path.join(store, 'efmr', commit('c'), 'component.json'));
  write(path.join(store, 'xxmi-runtime', commit('d'), 'component.json'));
  write(path.join(store, 'ef-vulkan-libs', commit('e'), 'efmr.dll'));
  write(path.join(store, 'Official', 'WWMI', '1.5.0', 'files', 'd3dx.ini'));
  const items = buckets.componentStoreItems({ root: store, known: ['eff', 'efmr', 'xxmi-runtime'], active: { eff: commit('a'), efmr: null }, stores: ['Official'] });
  assert.deepEqual(items.map(item => path.relative(store, item.path)).sort(), [
    'ef-vulkan-libs', path.join('eff', '.incoming-x'), path.join('eff', commit('b')), path.join('efmr', commit('c'))
  ].sort());

  const vulkan = path.join(root, 'efmi-vulkan');
  for (const version of ['1.2.2-nhd.27', '3.3.0', '4.0.1', '4.1.0']) write(path.join(vulkan, version, 'd3d11.dll'));
  write(path.join(vulkan, 'versions.json'), JSON.stringify({ selected: { version: '4.0.1' }, available: { version: '4.1.0' } }));
  assert.deepEqual(buckets.versionStoreItems({ dir: vulkan, pinned: '1.2.2-nhd.27' }).map(item => path.basename(item.path)).sort(), ['1.2.2-nhd.27', '3.3.0']);
  write(path.join(vulkan, 'versions.json'), JSON.stringify({ selected: null, available: null }));
  assert.deepEqual(buckets.versionStoreItems({ dir: vulkan, pinned: '1.2.2-nhd.27' }).map(item => path.basename(item.path)).sort(), ['3.3.0', '4.0.1', '4.1.0']);
  write(path.join(vulkan, 'versions.json'), '{ broken');
  assert.deepEqual(buckets.versionStoreItems({ dir: vulkan, pinned: '1.2.2-nhd.27' }), [], 'an unreadable record keeps everything');

  const wuwa = path.join(root, 'wuwa');
  for (const file of ['wwmi-dx12-2026.10.4.zip', 'wwmi-dx12-2026.11.2.zip', 'wwmi-dx12-2026.12.0.zip', 'ReShade_Setup_6.8.0_Addon.exe', 'ReShade_Setup_6.9.0_Addon.exe', 'notes.txt']) write(path.join(wuwa, file));
  for (const dir of ['addon/2026.10.4', 'addon/2026.11.2', 'reshade/6.8.0', 'reshade/6.9.0']) write(path.join(wuwa, 'verify', dir, 'dxgi.dll'));
  write(path.join(wuwa, 'versions.json'), JSON.stringify({
    selected: { addon: { version: '2026.11.2', file: 'wwmi-dx12-2026.11.2.zip' } },
    available: { addon: { version: '2026.12.0', file: 'wwmi-dx12-2026.12.0.zip' }, reshade: { version: '6.9.0', file: 'ReShade_Setup_6.9.0_Addon.exe' } }
  }));
  const defaults = { reshade: { version: '6.8.0', file: 'ReShade_Setup_6.8.0_Addon.exe' }, addon: { version: '2026.10.3', file: 'wwmi-dx12-2026.10.3.zip' } };
  assert.deepEqual(buckets.wuwaPackageItems({ dir: wuwa, defaults }).map(item => path.relative(wuwa, item.path)).sort(), ['wwmi-dx12-2026.10.4.zip', path.join('verify', 'addon', '2026.10.4')].sort());
});

test('cover art and removal: stale temporaries only, links are never followed, failures are counted', t => {
  const root = scratch(t, 'cache-covers-');
  const startedAt = Date.now() + 60000;
  write(path.join(root, 'a.img'), 'aaaa');
  write(path.join(root, 'b.img.1.tmp'), 'b', startedAt + 60000);
  write(path.join(root, 'c.img.2.tmp'), 'c');
  write(path.join(root, 'index.json'), '{}');
  const items = buckets.coverItems({ dir: root, startedAt });
  assert.deepEqual(items.map(item => path.basename(item.path)).sort(), ['a.img', 'c.img.2.tmp']);
  const outside = write(path.join(root, '..', path.basename(root) + '-target', 'keep.txt'), 'keep');
  t.after(() => fs.rmSync(path.dirname(outside), { recursive: true, force: true }));
  const link = path.join(root, 'linked');
  fs.symlinkSync(path.dirname(outside), link, 'junction');
  assert.equal(buckets.sizeOf(link), 0);
  const removed = buckets.removeItems([...items, { path: link, size: 0 }, { path: path.join(root, 'gone.img'), size: 5 }]);
  assert.deepEqual(removed, { freed: 5, failed: 1 });
  assert(fs.existsSync(outside));
  assert.deepEqual(fs.readdirSync(root).sort(), ['b.img.1.tmp', 'index.json', 'linked']);
});
