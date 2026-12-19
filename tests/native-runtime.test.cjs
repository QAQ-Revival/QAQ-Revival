const test = require('node:test');
const assert = require('node:assert/strict');
const { scan, snapshot } = require('../app/src/main/games/endfield/native-runtime.cjs');
const { createRuntimeReader } = require('../app/src/main/games/endfield/native-runtime-reader.cjs');

const local = { backend: 'vulkan-native', nativeVersion: '0.1.0.101', nativeOutdated: false };
const manifest = { version: local.nativeVersion, sourceCommit: 'a'.repeat(40) };
const header = 'EF-Vulkan-Libs ready 0.1.0.101 aaaaaaaaaaaa\r\n';
const request = 'UID controls requested=7 hidden=7\r\n';
const verified = 'UID scripts verified=2 unrecognised=1\r\n';
const startup = 'scripts=35 instructions=92 selectors=4 callbacks=3 compute_family=0 nativeEntries=17 fallbackPacks=2\r\n';
const reload = 'F10 reloaded 29 scripts nativeEntries=12 fallbackPacks=0\n';
const sample = 'UID controls active confirmed=1 seen=7 hiddenReadback=7 restored=0\r\n';
const session = header + request + verified + startup + sample;
const parse = text => snapshot(local, manifest, scan(Buffer.from(text)));

test('accepts private pass and shader counts and keeps nickname observations separate from UIDs', () => {
  const fields = 'scripts=14 instructions=200 selectors=14 callbacks=0 compute_family=2 privatePasses=3 privateGraphics=1 ' +
    'nativeEntries=14 fallbackPacks=0 shaderPredicates=23 unsupportedRegex=0 shaderOverrides=8 shaderConflicts=0\n';
  const current = header.replace('.101 ', '.204 ') + 'UID controls requested=31 hidden=18\n' + fields;
  const active = 'UID controls active confirmed=16 seen=31 hiddenReadback=18 restored=8\n';
  const sample = parse(current + active);
  assert.deepEqual(sample.scripts, { nativeEntries: 14, fallbackPacks: 0 });
  assert.equal(sample.uid.requested, 31);
  assert.equal(sample.uid.confirmed, 16);
  assert.equal(sample.uid.hiddenReadback, 18);
  assert.equal(sample.uid.restored, 8);
  const changed = parse(current + active + 'UID controls requested=31 hidden=2\n' +
    'F10 reloaded 13 scripts nativeEntries=12 fallbackPacks=1 shaderOverrides=2 shaderConflicts=1\n');
  assert.deepEqual(changed.scripts, { nativeEntries: 12, fallbackPacks: 1 });
  assert.equal(changed.uid.seen, null);
  assert.equal(parse(current + 'UID controls active confirmed=34\n').uid.confirmed, null);
  assert.equal(parse(header + request + fields + 'UID controls active confirmed=16\n').uid.confirmed, null);
  assert.equal(parse(header + fields.replace('privateGraphics=1', 'privateGraphics=3')).scripts, null);
});

test('compares the installed DLL to the latest load and separates UID history from the latest sample', () => {
  const result = parse(session);
  assert.equal(result.comparison, 'match');
  assert.deepEqual(result.scripts, { nativeEntries: 17, fallbackPacks: 2 });
  assert.deepEqual(result.uid, {
    requested: 7, verified: 2, review: true, confirmed: 1, seen: 7, hiddenReadback: 7, restored: 0,
  });
  assert.equal(parse(session.replace('aaaaaaaaaaaa', 'bbbbbbbbbbbb')).comparison, 'buildMismatch');
  const cursor = scan(Buffer.from(session));
  const old = snapshot({ ...local, nativeOutdated: true }, manifest, cursor);
  assert.equal(old.installed.build, null);
  assert.equal(old.comparison, 'versionOnly');
  assert.equal(parse(session.replace('aaaaaaaaaaaa', 'local')).comparison, 'versionOnly');
});

test('the HUD report accepts only configured function keys and known visibility states', () => {
  const start = header.replace('.101 ', '.206 ') + 'HUD shortcut hold key=f7\n' + startup;
  assert.deepEqual(parse(start).hud, { key: 'f7', state: 'hold' });
  assert.deepEqual(parse(start + 'HUD opacity unavailable\n').hud, { key: 'f7', state: 'unavailable' });
  assert.equal(parse(start + 'HUD opacity hidden\nHUD opacity restored\n').hud.state, 'restored');
  assert.equal(parse(start + 'HUD shortcut conflict key=f6\n' + reload + 'HUD opacity hidden\n').hud.state, 'conflict');
  assert.equal(parse(start + reload).hud, undefined);
  assert.equal(parse(start.replace('f7', 'f10')).hud, undefined);
  assert.equal(parse(start + 'HUD opacity hidden extra\n').hud.state, 'hold');
});

test('a .90 session has no readback or history even if all three fields were requested', () => {
  const result = parse(session + 'EF-Vulkan-Libs ready 0.1.0.90 123456789abc\n' +
    request + 'UID scripts verified=1 unrecognised=0\n' + startup + 'UID controls active confirmed=1\n');
  assert.equal(result.comparison, 'versionMismatch');
  assert.equal(result.loaded.version, '0.1.0.90');
  assert.deepEqual(result.uid, {
    requested: 7, verified: 1, review: false, confirmed: 1, seen: null, hiddenReadback: null, restored: null,
  });
});

test('F10 replaces script totals, distinguishes hide from show and releases to inherit', () => {
  const same = parse(session + request + reload);
  assert.deepEqual(same.scripts, { nativeEntries: 12, fallbackPacks: 0 });
  assert.equal(same.uid.seen, 7);
  assert.equal(same.uid.review, null);
  const show = session + 'UID controls requested=7 hidden=0\n' + reload;
  assert.equal(parse(show).uid.confirmed, null);
  const after = parse(show + 'UID controls active confirmed=3 seen=3 hiddenReadback=0 restored=3\n');
  assert.equal(after.uid.hiddenReadback, 0);
  assert.equal(after.uid.restored, 3);
  const released = parse(session + reload + 'UID controls off confirmed=0 seen=0 hiddenReadback=0 restored=5\n');
  assert.equal(released.uid.confirmed, 0);
  assert.equal(released.uid.restored, 5);
  assert.equal(released.uid.requested, null);
  assert.equal(parse(session + request).partial, true);
});

test('rejects out-of-range, incomplete and unrelated fields without relaying log content', () => {
  const noise = 'synthetic-private-value';
  const data = parse(session + [
    'UID controls active confirmed=9',
    'UID controls active confirmed=2 seen=1 hiddenReadback=0 restored=0',
    'UID controls active confirmed=0 seen=1 hiddenReadback=3 restored=1',
    'UID controls active confirmed=0 ' + noise,
    noise + ' F10 reloaded 4 scripts nativeEntries=0 fallbackPacks=9',
    'scripts=5 dispatches=19 errors=0 ' + noise,
    'UID controls active confirmed=6',
  ].join('\n'));
  assert.deepEqual(data, parse(session));
  assert.ok(!JSON.stringify(data).includes(noise));
  assert.equal(parse('EF-Vulkan-Libs ready 0.1.0.111 ' + noise + '\n' + startup).loaded, null);
  assert.equal(parse('UID controls active confirmed=7\n').uid, null);
});

// Only memory-backed synthetic data is used, including for replacement errors.
function fixture(text) {
  const f = { bytes: Buffer.from(text), stamp: 1n, read: 0, opened: 0, closed: 0 };
  f.stat = () => ({ dev: 1n, ino: 7n, birthtimeNs: 1n, mtimeNs: f.stamp, ctimeNs: f.stamp,
    size: BigInt(f.bytes.length), isFile: () => true });
  f.replace = value => { f.stamp++; f.bytes = Buffer.from(value); };
  const reader = createRuntimeReader({
    lstat: () => f.stat(),
    open(_, mode) {
      assert.equal(mode, 'r');
      f.opened++;
      return {
        stat: () => f.stat(),
        read(out, offset, length, start) {
          const bytesRead = f.bytes.copy(out, offset, start, start + length);
          f.read += bytesRead;
          return { bytesRead };
        },
        close() { f.closed++; },
      };
    },
  });
  f.inspect = (disk = local, options) => reader('fixture', disk, manifest, options);
  return f;
}

test('a truncated line is completed on append, unchanged files cost zero reads and replacement clears stale observations', async () => {
  const prefix = header + request + startup + 'x'.repeat(70000) + '\n';
  const f = fixture(prefix + sample.slice(0, -4));
  assert.equal((await f.inspect()).uid.confirmed, null);
  const before = f.read;
  assert.equal((await f.inspect({ ...local, nativeVersion: '0.1.0.99' })).comparison, 'versionMismatch');
  assert.equal(f.read, before);
  f.replace(prefix + sample);
  assert.equal((await f.inspect()).uid.seen, 7);
  assert.ok(f.read - before < 1024);
  f.replace(header.replace('101', '108') + startup + 'y'.repeat(75000) + '\n');
  const fresh = await f.inspect();
  assert.equal(fresh.loaded.version, '0.1.0.108');
  assert.equal(fresh.uid, null);
  f.replace(header + startup);
  assert.equal((await f.inspect()).comparison, 'match');
  assert.equal(f.opened, f.closed);
});

test('a long scan resumes at the cursor and does not expose intermediate confirmations', async () => {
  const budget = 8 * 1024 * 1024;
  const f = fixture(session + 'x'.repeat(budget) + '\n' + reload);
  const [first, again] = await Promise.all([f.inspect(), f.inspect()]);
  assert.deepEqual(again, first);
  assert.equal(f.opened, 1);
  assert.ok(first.partial && f.read <= budget);
  assert.equal(first.uid, null);
  assert.equal(first.scripts, null);
  const before = f.read;
  const second = await f.inspect();
  assert.equal(second.partial, false);
  assert.equal(second.scripts.fallbackPacks, 0);
  assert.equal(second.uid, null);
  assert.ok(f.read - before < 4096);
});

test('an explicit status check reads the initial snapshot once even when it spans many chunks', async () => {
  const f = fixture(session + ('x'.repeat(251) + '\n').repeat(38000) + request + reload + sample);
  const [first, second] = await Promise.all([f.inspect(local, { complete: true }), f.inspect(local, { complete: true })]);
  assert.deepEqual(second, first);
  assert.equal(f.opened, 1);
  assert.equal(first.partial, false);
  assert.equal(first.uid.hiddenReadback, 7);
  assert.equal(first.scripts.nativeEntries, 12);
  const before = f.read;
  await f.inspect(local, { complete: true });
  assert.equal(f.read, before);
});

test('non-native backends do not read anything, and no filesystem error enters the response', async () => {
  const f = fixture(session);
  assert.equal(await f.inspect({ backend: 'dx11' }), null);
  assert.equal(f.opened, 0);
  f.stat = () => { throw Error('synthetic-private-value'); };
  const unavailable = await f.inspect();
  assert.equal(unavailable.loaded, null);
  assert.ok(!JSON.stringify(unavailable).includes('synthetic-private-value'));
});

test('the last HDR swapchain line of the latest load is reported with known reasons only', () => {
  const on = 'HDR output on layer=interposer displayPeak=1015.5 windowsHdr=on game format=44 colorSpace=0\r\n';
  assert.equal(parse(session).hdr, undefined);
  assert.deepEqual(parse(session + on).hdr, { state: 'on', peak: 1016, windowsHdr: true });
  assert.deepEqual(parse(session + on.replace('1015.5', '0 (default 1000)')).hdr, { state: 'on', peak: null, windowsHdr: true });
  assert.deepEqual(parse(session + on + 'HDR output off layer=device: display offers no A2B10G10R10/HDR10_ST2084\n').hdr, { state: 'off', reason: 'display' });
  assert.deepEqual(parse(session + 'HDR output off layer=device: C:\\private\\path\n').hdr, { state: 'off', reason: 'other' });
  assert.deepEqual(parse(session + on + 'HDR output failed layer=device (vkCreateImage). SDR for the rest of this session\n').hdr, { state: 'off', reason: 'failed' });
  assert.equal(parse(session + on + header).hdr, undefined, 'a new launch starts without an HDR result');
});
