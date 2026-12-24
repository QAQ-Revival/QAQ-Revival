const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createGenshinDiagnostics, peInfo } = require('../app/src/main/games/genshin/diagnostics.cjs');

function peFixture(machine = 0x8664) {
  const b = Buffer.alloc(1024); b.write('MZ'); b.writeUInt32LE(128, 60); b.write('PE\0\0', 128);
  b.writeUInt16LE(machine, 132); b.writeUInt16LE(1, 134); b.writeUInt16LE(240, 148);
  b.writeUInt16LE(machine === 0x8664 ? 0x20b : 0x10b, 152); b.write('.text', 392);
  b.writeUInt32LE(512, 408); b.writeUInt32LE(512, 412); return b;
}
function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaq-genshin-check-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(root)), fs.realpathSync(os.tmpdir())); fs.rmSync(root, { recursive: true, force: true }); });
  const write = (relative, bytes) => { const file = path.join(root, relative); fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, bytes); return file; };
  const game = { id: 'genshin-impact', gamePath: write('Game/YuanShen.exe', peFixture()), modFolderPath: path.join(root, 'GIMI/Mods'), launchArgs: '' };
  fs.mkdirSync(game.modFolderPath, { recursive: true });
  write('GIMI/d3d11.dll', peFixture()); write('GIMI/d3dx.ini', '[Loader]\n'); write('GIMI/Core/GIMI/main.ini', '; GIMI core fixture');
  const service = createGenshinDiagnostics({ getGame: () => game, tokenizeArgs: text => text.match(/(?:[^\s"]+|"[^"]*")+/g) || [] });
  return { root, write, game, service };
}
test('checks tell a complete installation from missing components and an unusable Mods folder without changing files', t => {
  const f = fixture(t), errors = () => f.service.check().checks.filter(item => item.level === 'error').map(item => item.id);
  const complete = f.service.check();
  assert.deepEqual(complete.checks.map(item => item.id), ['game', 'mods', 'ini', 'core', 'dll']);
  assert.deepEqual(complete.summary, { errors: 0, warnings: 0, passed: 5 });
  f.write('GIMI/d3dx.ini', ''); fs.unlinkSync(path.join(f.root, 'GIMI/Core/GIMI/main.ini'));
  const files = fs.readdirSync(f.root, { recursive: true });
  assert.deepEqual(errors(), ['ini', 'core']);
  assert.notEqual(f.service.check().revision, complete.revision);
  f.game.modFolderPath = path.join(f.root, 'GIMI');
  assert.deepEqual(errors(), ['mods', 'gimi']);
  assert.deepEqual(fs.readdirSync(f.root, { recursive: true }), files);
});
test('PE checks identify wrong architectures and truncation; other renderers and extra DLLs only warn', t => {
  const f = fixture(t), level = id => f.service.check().checks.find(item => item.id === id)?.level;
  const badDll = f.write('GIMI/d3d11.dll', peFixture(0x14c));
  assert.equal(peInfo(badDll).valid, false); assert.equal(level('dll'), 'error');
  f.write('GIMI/d3d11.dll', peFixture()); assert.equal(level('dll'), 'ok');
  assert.equal(level('graphics-args'), undefined);
  f.game.launchArgs = '-force-d3d12'; assert.equal(level('graphics-args'), 'warning');
  const extra = f.write('Game/dxgi.dll', 'user graphics component');
  assert.equal(level('extra-dxgi.dll'), 'warning'); assert.equal(fs.readFileSync(extra, 'utf8'), 'user graphics component');
  f.write('GIMI/d3d11.dll', peFixture().subarray(0, 800)); assert.equal(peInfo(badDll).valid, false);
});
test('hints come from the log of GIMI and exported reports omit raw logs, launch arguments and absolute paths', t => {
  const f = fixture(t);
  f.write('GIMI/d3d11_log.txt', 'Error DLL not found uid=secret-user token=private-token\nuid=10612345\ngame error 10612-4001\n');
  f.game.launchArgs = '--custom-secret sensitive';
  const report = f.service.exportReport(), text = JSON.stringify(report);
  assert.equal(report.logs[0].hints.find(item => item.id === 'missing-file').count, 1);
  assert.equal(report.logs[0].hints.find(item => item.id === 'game-code').count, 1);
  for (const secret of [path.basename(f.root), 'secret-user', 'private-token', 'sensitive']) assert.equal(text.includes(secret), false);
});
