const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pauseRoute, createSnapshotStore, createQuickActions } = require('../app/src/main/overlay/quick-actions.cjs');
const { ControlError } = require('../app/src/main/games/endfield/efmr-control.cjs');

const results = path.resolve(__dirname, '../test-results');
fs.mkdirSync(results, { recursive: true });

function fixture({ loaderId = 'efmi', modsKey = null, keepsState = true, running = true, failEnable = new Set(), failDisable = new Set(), control = null, effControl = null, confirmLegacy } = {}) {
  const directory = fs.mkdtempSync(path.join(results, 'quick-actions-'));
  const file = path.join(directory, 'overlay-quick-restore.json');
  const enabled = new Set(['A/skin', 'A/hair', 'B/coat']);
  const events = [];
  const info = { loaderId, modsKey, keepsState, running };
  const actions = createQuickActions({
    store: createSnapshotStore(file),
    inspect: () => info,
    enabledMods: async (_, character) => [...enabled]
      .map(item => ({ characterName: item.split('/')[0], modName: item.split('/')[1] }))
      .filter(mod => !character || mod.characterName === character),
    setMods: async (_, mods, enable) => {
      const out = { done: [], missing: [], failed: [] };
      for (const mod of mods) {
        const id = mod.characterName + '/' + mod.modName;
        if ((enable ? failEnable : failDisable).has(id)) { out.failed.push({ ...mod, error: 'locked' }); continue; }
        if (enable) enabled.add(id); else enabled.delete(id);
        out.done.push(mod);
      }
      events.push((enable ? 'enable ' : 'disable ') + out.done.map(mod => mod.characterName + '/' + mod.modName).join(','));
      return out;
    },
    reload: async () => { events.push('reload'); },
    pressKey: async key => { events.push('key ' + key); },
    control: () => control,
    effControl: () => effControl,
    confirmLegacy,
    now: () => new Date('2026-12-20T00:00:00Z')
  });
  return { actions, file, enabled, events, info, cleanup: () => fs.rmSync(directory, { recursive: true, force: true }) };
}

test('EFMR pauses through its own key; every other loader goes by the Mod switches only when saved choices survive', () => {
  assert.deepEqual(pauseRoute({ loaderId: 'efmr', modsKey: 'f11' }), { kind: 'key', key: 'F11' });
  assert.deepEqual(pauseRoute({ loaderId: 'efmr', modsKey: 'off' }), { kind: 'keyOff' });
  assert.deepEqual(pauseRoute({ loaderId: 'efmr', modsKey: null }), { kind: 'keyUnknown' });
  assert.deepEqual(pauseRoute({ loaderId: 'efmi', keepsState: true }), { kind: 'files' });
  assert.deepEqual(pauseRoute({ loaderId: 'gimi', keepsState: false }), { kind: 'needsPersist' });
});

test('pausing all records the enabled Mods before switching, and restoring enables exactly those', async () => {
  const f = fixture();
  try {
    const paused = await f.actions.toggleAll('game');
    assert.deepEqual(paused, { success: true, mode: 'files', paused: true, count: 3, failed: 0 });
    assert.equal(f.enabled.size, 0);
    assert.deepEqual(JSON.parse(fs.readFileSync(f.file, 'utf8')).games.game.all.mods.map(mod => mod.modName), ['skin', 'hair', 'coat']);
    assert.equal((await f.actions.status('game')).paused, true);
    f.enabled.add('C/new');
    const restored = await f.actions.toggleAll('game');
    assert.equal(restored.restored, 3);
    assert.deepEqual([...f.enabled].sort(), ['A/hair', 'A/skin', 'B/coat', 'C/new']);
    assert.equal(fs.existsSync(f.file), false);
    assert.deepEqual(f.events, ['disable A/skin,A/hair,B/coat', 'reload', 'enable A/skin,A/hair,B/coat', 'reload']);
  } finally { f.cleanup(); }
});

test('the overlay captures only the active primary and companions, never a same-named parked Mod', async t => {
  const Module = require('node:module');
  const file = require.resolve('../app/src/main/overlay/quick-actions.cjs');
  const root = fs.mkdtempSync(path.join(results, 'quick-routes-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const dir = path.join(root, 'A');
  fs.mkdirSync(path.join(dir, 'skin'), { recursive: true });
  const game = { id: 'endfield', primaryLoader: 'efmi' };
  const calls = [], handlers = {};
  const eff = { enabled: true };
  const settings = { getGameById: () => game, getActiveGameScopeId: () => game.id };
  const loaders = {
    characterCounts: () => ({ loaders: { efmr: { enabledCount: 1 }, eff: { enabledCount: 1 } } }),
    entries: () => [{ loader: 'efmr', name: 'skin (EFMR)', enabled: true }, { loader: 'eff', name: 'extra', enabled: true }],
    route: (_, __, name) => name === 'skin' ? null : {
      loader: { id: name === 'extra' ? 'eff' : 'efmr', primary: name !== 'extra' }, mod: eff,
      service: { setCharacterModEnabled(mod, enable) { calls.push([name, enable]); mod.enabled = enable; } }
    }
  };
  const mocks = {
    electron: { app: { getPath: () => root, whenReady: () => new Promise(() => {}) }, ipcMain: { handle: (name, fn) => { handlers[name] = fn; } } },
    '../games/settings.cjs': settings, '../mods/loaders.cjs': loaders,
    '../characters/directories.cjs': { resolveCharacterPath: () => dir, resolveCharacterEntry: () => ({ displayName: 'A', characterRootPath: dir }),
      modFolders: root => fs.readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory()), modFolderPath: (root, name) => path.join(root, name) },
    '../characters/skins.cjs': { assertSafeAppearancePathSegment: value => value },
    '../characters/hidden.cjs': {}, '../games/neverness/loader.cjs': { isNevernessDx12Mode: () => false },
    '../persist/tracking.cjs': { isPersistBridgeEnabled: () => true },
    '../runtime/data-paths.cjs': { getLoaderDataRoot: () => root },
    '../desktop/notifications.cjs': { notifyAllModWindowsChanged() {} },
    './helper.cjs': { triggerOverlayReload: async () => {} },
    '../ipc/mods.cjs': {
      applyModToggle: async input => { calls.push([input.modName, input.enable]); return { success: true }; },
      commitModToggleBatch: async () => {}
    }
  };
  const original = Module._load;
  t.mock.method(Module, '_load', function(name, parent, main) {
    if (parent?.filename === file && Object.hasOwn(mocks, name)) return mocks[name];
    return original.call(this, name, parent, main);
  });
  require(file).registerIpc();
  const toggle = () => handlers['overlay-quick-toggle-character'](null, 'A');
  assert.equal((await toggle()).count, 2);
  const record = createSnapshotStore(path.join(root, 'overlay-quick-restore.json')).entry('endfield', 'A');
  assert.deepEqual(record.mods.map(mod => mod.loader), ['efmi', 'eff']);
  game.primaryLoader = 'efmr';
  assert.equal((await toggle()).code, 'wrongLoader');
  assert.deepEqual(calls, [['skin', false], ['extra', false]]);
  game.primaryLoader = 'efmi';
  assert.equal((await toggle()).restored, 2);
  assert.deepEqual(calls.slice(2), [['skin', true], ['extra', true]]);
});

test('switching Endfield primaries cannot apply or overwrite a pending pause or character restore', async t => {
  const f = fixture();
  t.after(f.cleanup);
  await f.actions.toggleCharacter('endfield', 'A');
  await f.actions.toggleAll('endfield');
  const saved = fs.readFileSync(f.file, 'utf8');
  const record = JSON.parse(saved).games.endfield;
  assert.deepEqual([record.all.primaryLoader, record.characters.A.primaryLoader], ['efmi', 'efmi']);
  f.events.length = 0;
  f.info.loaderId = 'efmr';
  const skipped = await f.actions.restorePending();
  assert.deepEqual(skipped.map(item => item.code), ['wrongLoader', 'wrongLoader']);
  assert.equal((await f.actions.status('endfield')).interrupted, 3);
  assert.match((await f.actions.toggleAll('endfield')).error, /EFMI.*EFMR.*EFMI/);
  assert.equal((await f.actions.toggleCharacter('endfield', 'A')).code, 'wrongLoader');
  assert.equal(fs.readFileSync(f.file, 'utf8'), saved);
  assert.deepEqual(f.events, []);
  f.info.loaderId = 'efmi';
  assert.equal((await f.actions.toggleAll('endfield')).restored, 1);
  assert.equal((await f.actions.toggleCharacter('endfield', 'A')).restored, 2);
  assert.equal(fs.existsSync(f.file), false);
});

test('a legacy pause is never guessed at startup and needs a stable, explicitly confirmed primary to resume', async t => {
  let confirms = 0;
  const f = fixture({ confirmLegacy: async label => {
    assert.equal(label, 'EFMR');
    if (++confirms === 2) f.info.loaderId = 'efmi';
    return confirms > 1;
  }, loaderId: 'efmr' });
  t.after(f.cleanup);
  f.enabled.delete('A/skin');
  const store = createSnapshotStore(f.file);
  const old = { since: '2026-12-01', mods: [{ characterName: 'A', modName: 'skin' }] };
  store.set('endfield', 'A', old);
  assert.equal((await f.actions.restorePending())[0].code, 'unbound');
  assert.equal(confirms, 0);
  assert.equal((await f.actions.toggleCharacter('endfield', 'A')).code, 'unbound');
  assert.equal((await f.actions.toggleCharacter('endfield', 'A')).code, 'loaderChanged');
  assert.deepEqual(store.entry('endfield', 'A'), old);
  assert.deepEqual(f.events, []);
  f.info.loaderId = 'efmr';
  assert.equal((await f.actions.toggleCharacter('endfield', 'A')).restored, 1);
  assert.deepEqual(f.events, ['enable A/skin', 'reload']);
  assert.equal(fs.existsSync(f.file), false);
});

test('retrying a failed restore preserves both the primary and individual loader identities', async t => {
  const f = fixture({ failEnable: new Set(['A/skin']) });
  t.after(f.cleanup);
  const store = createSnapshotStore(f.file);
  const mod = { characterName: 'A', modName: 'skin', loader: 'eff' };
  store.set('endfield', 'A', { since: '2026-12-01', primaryLoader: 'efmi', mods: [mod] });
  assert.equal((await f.actions.restorePending())[0].code, 'partial');
  assert.deepEqual(store.entry('endfield', 'A'), { since: '2026-12-01', primaryLoader: 'efmi', mods: [mod], interrupted: true });
});

test('a character goes back to its original look and returns, independent of the other characters', async () => {
  const f = fixture();
  try {
    assert.equal((await f.actions.toggleCharacter('game', 'A')).paused, true);
    assert.deepEqual([...f.enabled], ['B/coat']);
    assert.deepEqual((await f.actions.status('game')).characters, ['A']);
    assert.equal((await f.actions.toggleCharacter('game', 'B')).paused, true);
    assert.equal((await f.actions.toggleCharacter('game', 'A')).restored, 2);
    assert.deepEqual([...f.enabled].sort(), ['A/hair', 'A/skin']);
    assert.deepEqual((await f.actions.status('game')).characters, ['B']);
    assert.deepEqual((await f.actions.toggleCharacter('game', 'Nobody')), { success: false, code: 'nothing' });
  } finally { f.cleanup(); }
});

test('EFMR pause sends the key without recording state, and refuses when the game is off or the key is off', async () => {
  const f = fixture({ loaderId: 'efmr', modsKey: 'f9' });
  try {
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'key', key: 'F9' });
    assert.deepEqual(f.events, ['key F9']);
    assert.equal(fs.existsSync(f.file), false);
    assert.equal((await f.actions.status('endfield')).allMode, 'key');
    f.info.running = false;
    assert.equal((await f.actions.toggleAll('endfield')).code, 'notRunning');
    f.info.running = true;
    f.info.modsKey = 'off';
    assert.equal((await f.actions.toggleAll('endfield')).code, 'keyOff');
    assert.equal(f.enabled.size, 3);
  } finally { f.cleanup(); }
});

test('without saved choices surviving, nothing is switched off', async () => {
  const f = fixture({ keepsState: false });
  try {
    assert.equal((await f.actions.toggleAll('game')).code, 'needsPersist');
    assert.equal((await f.actions.toggleCharacter('game', 'A')).code, 'needsPersist');
    assert.equal(f.enabled.size, 3);
    assert.deepEqual(f.events, []);
  } finally { f.cleanup(); }
});

test('Mods that failed to switch are left out of the record or kept in it for a retry', async () => {
  const f = fixture({ failDisable: new Set(['B/coat']), failEnable: new Set(['A/hair']) });
  try {
    const paused = await f.actions.toggleAll('game');
    assert.equal(paused.count, 2);
    assert.equal(paused.failed, 1);
    assert.deepEqual((await f.actions.status('game')).pausedCount, 2);
    const partial = await f.actions.toggleAll('game');
    assert.deepEqual([partial.success, partial.code, partial.count], [false, 'partial', 1]);
    assert.equal((await f.actions.status('game')).pausedCount, 1);
    assert.equal((await f.actions.status('game')).interrupted, 0);
  } finally { f.cleanup(); }
});

test('a pause left over from a manager that quit is restored at start without a reload, failures flagged for the overlay', async () => {
  const f = fixture({ failEnable: new Set(['B/coat']) });
  try {
    await f.actions.toggleCharacter('game', 'A');
    await f.actions.toggleAll('game');
    assert.equal(f.enabled.size, 0);
    f.events.length = 0;
    const results = await f.actions.restorePending();
    assert.deepEqual(results.map(item => [item.slot, item.success]), [['all', false], ['A', true]]);
    assert.deepEqual(f.events, ['enable ', 'enable A/skin,A/hair']);
    const status = (await f.actions.status('game'));
    assert.deepEqual([status.paused, status.pausedCount, status.interrupted, status.characters], [true, 1, 1, []]);
    assert.deepEqual([...f.enabled].sort(), ['A/hair', 'A/skin']);
  } finally { f.cleanup(); }
});

// A stand-in for the EFMR control: `failure` makes every call fail with that ControlError code.
function fakeControl() {
  const state = { hidden: false, failure: null, calls: [] };
  const check = name => { state.calls.push(name); if (state.failure) throw new ControlError(state.failure); };
  return {
    state,
    status: async () => { check('status'); return { ok: true, hidden: state.hidden }; },
    toggleHidden: async () => { check('toggle'); state.hidden = !state.hidden; return { ok: true, hidden: state.hidden, changed: true }; },
    setHidden: async hidden => { check(hidden ? 'hide' : 'show'); const changed = state.hidden !== hidden; state.hidden = hidden; return { ok: true, hidden, changed }; }
  };
}

test('EFMR pause asks the game through its pipe and shows the real state, even with its key off', async () => {
  const control = fakeControl();
  const f = fixture({ loaderId: 'efmr', modsKey: 'off', control });
  try {
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'channel', paused: true });
    const status = await f.actions.status('endfield');
    assert.deepEqual([status.allMode, status.paused, status.controls], ['channel', true, true]);
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'channel', paused: false });
    assert.deepEqual(f.events, []);
    assert.equal(fs.existsSync(f.file), false);
  } finally { f.cleanup(); }
});

test('without a reachable pipe EFMR falls back to its key; a stopped game or a failed request is reported instead', async () => {
  const control = fakeControl();
  const f = fixture({ loaderId: 'efmr', modsKey: 'f9', control });
  try {
    control.state.failure = 'tooOld';
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'key', key: 'F9' });
    assert.deepEqual(f.events, ['key F9']);
    assert.equal((await f.actions.status('endfield')).allMode, 'key');
    control.state.failure = 'notRunning';
    f.info.modsKey = 'off';
    assert.equal((await f.actions.toggleAll('endfield')).code, 'notRunning');
    control.state.failure = 'timeout';
    await assert.rejects(f.actions.toggleAll('endfield'), error => error.code === 'timeout');
    assert.deepEqual(f.events, ['key F9']);
  } finally { f.cleanup(); }
});

test('with EFF beside EFMR one pause hides and shows both, and an EFF without its pipe sends the key for both', async () => {
  const control = fakeControl(), eff = fakeControl();
  const f = fixture({ loaderId: 'efmr', modsKey: 'f11', control, effControl: eff });
  try {
    // Only EFF still shows its Mods, so the pause hides; both are hidden afterwards.
    control.state.hidden = true;
    assert.equal((await f.actions.status('endfield')).paused, false);
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'channel', paused: true });
    assert.deepEqual([control.state.hidden, eff.state.hidden], [true, true]);
    assert.deepEqual([(await f.actions.status('endfield')).paused, (await f.actions.status('endfield')).controls], [true, true]);
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'channel', paused: false });
    assert.deepEqual([control.state.hidden, eff.state.hidden], [false, false]);
    // EFF not loaded into this game: EFMR alone.
    eff.state.failure = 'notRunning';
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'channel', paused: true });
    eff.state.failure = 'tooOld';
    assert.equal((await f.actions.status('endfield')).allMode, 'key');
    assert.deepEqual(await f.actions.toggleAll('endfield'), { success: true, mode: 'key', key: 'F11' });
    assert.deepEqual(f.events, ['key F11']);
  } finally { f.cleanup(); }
});

test('EFF alone offers its controls to the overlay without changing how the main loader pauses', async () => {
  const f = fixture({ effControl: fakeControl() });
  try {
    const status = await f.actions.status('game');
    assert.deepEqual([status.allMode, status.controls], ['files', true]);
  } finally { f.cleanup(); }
});
