const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const { createHistory } = require('../app/src/main/core/history.cjs');
const { configurationDiff } = require('../app/src/main/core/operation-log.cjs');
const { supplied } = require('../app/src/main/archives/hints.cjs');
const AdmZip = require('../app/node_modules/adm-zip');

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'qaqr-history-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}
test('journal preserves multiline paths and exports beyond one page without clearing unrelated files', async t => {
  const root = fixture(t);
  const dir = path.join(root, 'logs');
  const log = createHistory(dir, () => new Date(2026, 3, 8, 10));
  log.initialize();
  const old = path.join(dir, 'manager-2026-01-01.log');
  await log.setRetention(0);
  fs.writeFileSync(old, '[2026-01-01 01:02:03] [INFO] legacy\n');
  fs.writeFileSync(path.join(dir,'other.log'), 'keep');
  for (let i = 0; i < 120; ++i) log.append('[2026-04-08 01:00:01.100] [INFO] [import] Mod ' + i + '\n目录/海沫/skinpack.ab');
  log.append('[2026-04-08 01:00:01.101] [ERROR] [mod] Error\n' + '路径'.repeat(22000));
  const first = await log.list();
  assert.equal(first.rows[0].detail, '路径'.repeat(22000));
  assert.equal(first.rows.length, 100);
  assert.ok(first.more);
  const filter = { query: '海沫', area: 'import' };
  assert.equal((await log.list({ ...filter, offset: 100 })).rows.length, 20);
  const out = path.join(root, 'report.txt');
  assert.equal((await log.export(filter, out)).count, 120);
  assert.doesNotMatch(fs.readFileSync(out, 'utf8'), /legacy/);
  const second = createHistory(dir, () => new Date(2026, 3, 8, 10));
  second.initialize();
  assert.equal((await second.list({query:'legacy'})).days, 0);
  assert.ok(fs.existsSync(old));
  await second.setRetention(3);
  assert.equal(fs.existsSync(old), false);
  await second.clear();
  assert.equal((await second.list()).rows.length, 0);
  assert.equal(fs.readFileSync(path.join(dir,'other.log'),'utf8'),'keep');
});
test('preference changes include paths and exclude unrelated credentials', () => {
  assert.deepEqual(configurationDiff({ dir:'a', authToken:'old' }, { dir:'b', authToken:'new' }),
    [{field:'dir',from:'a',to:'b'}]);
});
test('archive hints come from explicit file names, ZIP comments and accompanying instructions', async t => {
  const dir = fixture(t);
  const zip = new AdmZip();
  zip.addZipComment('password comment123');
  zip.addFile('sample', Buffer.from('a'));
  const file = path.join(dir, 'mod【密码：示例】.zip');
  zip.writeZip(file);
  fs.writeFileSync(path.join(dir,'README.txt'), '解压密码: notes#45');
  assert.deepEqual(await supplied(file), ['示例', 'comment123', 'notes#45']);
});
