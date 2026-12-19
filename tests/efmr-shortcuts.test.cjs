const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { shortcutDefaults, shortcutCodes, validShortcut, shortcutFromEvent } = require('../app/src/shared/efmr-shortcuts.mjs');
const { nativeOptions, setNativeOption, helperToken } = require('../app/src/main/games/endfield/native-settings.cjs');
const { summarizeKeys, efmrHotkeys } = require('../app/src/main/games/endfield/efmr-keys.cjs');
const { parseHotkeyExpression } = require('../app/src/main/overlay/hotkey-expression.cjs');
const { scan, snapshot } = require('../app/src/main/games/endfield/native-runtime.cjs');

const current = '1.1.0.260', older = '1.1.0.259';
const row = (result, action) => result.rows.find(item => item.id === 'framework:' + action);
function fixture(t) {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-efmr-shortcuts-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-options.ini');
  const save = (field, value, version = current) => setNativeOption(root, { field, value }, version);
  return { root, file, save };
}

test('EFMR .260 keyboard names agree with the recorder, including Num Enter, and F10 belongs to reload', () => {
  for (const [code, name] of Object.entries(shortcutCodes)) {
    assert.equal(shortcutFromEvent('reload_key', { code }), name);
    assert.equal(shortcutFromEvent('skip_key', { code, ctrlKey: true }), name === 'f10' ? null : 'ctrl ' + name);
    if (name !== 'numpad_enter') assert.equal(parseHotkeyExpression(helperToken(name)).canAutoApply, true, name);
  }
  for (const code of ['Enter', 'ShiftLeft', 'ControlRight', 'Escape', 'Tab', 'Space', 'F25'])
    assert.equal(shortcutFromEvent('reload_key', { code }), null);
  for (const field of Object.keys(shortcutDefaults)) {
    assert.equal(validShortcut(field, 'off', true), field !== 'reload_key');
    assert.equal(validShortcut(field, 'f10', true), field === 'reload_key');
    assert.equal(validShortcut(field, 'ctrl f8', true), ['capture_key', 'skip_key'].includes(field));
    assert.equal(shortcutFromEvent(field, { code: 'KeyP', shiftKey: true }), null);
    for (const invalid of ['f01', 'f0', 'f25', 'F9', 'ctrl f10', 'ctrl off', 'ctrl  f8', 'ctrl vk_f8', 'alt r', 'vk_a', 'no_modifiers x', 'lbutton', 'ps_options', 'escape', 'shift', 'return'])
      assert.equal(validShortcut(field, invalid, true), false, field + '=' + invalid);
  }
});

test('only a .260 writer accepts expanded shortcuts and it preserves both spacing and the complete chord', t => {
  const { root, file, save } = fixture(t);
  assert.equal(nativeOptions(root, older).reload_key, undefined);
  for (const [field, value] of Object.entries(shortcutDefaults)) {
    assert.equal(nativeOptions(root, current)[field], value);
    assert.throws(() => save(field, 'prior', older));
    assert.throws(() => save(field, 'prior', 'unknown'));
  }
  assert.equal(fs.existsSync(file), false);
  const manual = '\uFEFF[native]\r\n; unchanged\r\ncapture_key = ctrl f8  \r\nskip_key=off\r\n';
  fs.writeFileSync(file, manual);
  save('capture_key', 'ctrl add');
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('ctrl f8', 'ctrl add'));
  save('capture_key', 'off');
  assert.equal(fs.readFileSync(file, 'utf8'), manual.replace('ctrl f8', 'off'));
  save('reload_key', 'r');
  save('skip_key', 'ctrl r');
  save('hud_key', 'f21');
  save('mods_key', 'next');
  save('outline_key', 'numpad_enter');
  for (const [field, value] of [['reload_key', 'next'], ['capture_key', 'ctrl r'], ['hud_key', 'r'], ['mods_key', 'numpad_enter']])
    assert.throws(() => save(field, value), /另一个快捷键/);
  assert.equal(nativeOptions(root, current).skip_key, 'ctrl r');
  for (const bad of ['reload_key=off', 'skip_key=ctrl f10', 'reload_key=ctrl r', 'hud_key=escape', 'capture_key=ctrl  p']) {
    const raw = '[native]\n' + bad + '\n';
    fs.writeFileSync(file, raw);
    assert.deepEqual(nativeOptions(root, current), { readOnly: true });
    assert.throws(() => save('rain', 'off'), /efmr-options/);
    assert.equal(fs.readFileSync(file, 'utf8'), raw);
  }
});

test('F10 accepts any modifier, custom reload ignores Ctrl combinations, and only a bare hunting binding yields to Mods', () => {
  const script = chord => ({ group: { id: 'pack' }, section: 'keya', forward: [chord], back: [] });
  const summarize = (chord, keys) => summarizeKeys({ scripts: [script(chord)], options: { ...shortcutDefaults, ...keys }, hunting: true });
  assert.deepEqual(summarize('ctrl f10').conflicts[0].together, ['mod:pack:keya', 'framework:reload']);
  const changed = summarize('ctrl r', { reload_key: 'r', capture_key: 'ctrl r' });
  assert.deepEqual(changed.conflicts[0].together, ['mod:pack:keya', 'framework:capture']);
  const shared = summarize('r', { reload_key: 'r', hud_key: 'r', skip_key: 'r' });
  assert.equal(row(shared, 'reload').disabledBy, null);
  assert.equal(row(shared, 'hud_key').disabledBy.row, 'framework:reload');
  assert.equal(row(shared, 'skip').disabledBy.row, 'framework:reload');
  assert.equal(row(summarize('a', { capture_key: 'a' }), 'capture').disabledBy.row, 'mod:pack:keya');
  assert.equal(row(summarize('a', { skip_key: 'ctrl f8' }), 'skip').disabledBy.row, 'framework:capture');
  const disabled = summarizeKeys({ options: shortcutDefaults });
  assert.equal(row(disabled, 'capture').inactive, 'huntingOff');
  assert.equal(row(disabled, 'capture').edit.value, 'ctrl f8');
});

test('live hotkeys and hunting state remain distinct from the saved options until reload', async t => {
  const { root, save } = fixture(t);
  save('reload_key', 'r');
  save('capture_key', 'ctrl next');
  save('skip_key', 'off');
  const base = { generation: 2, files: [], keys: [], menus: [], menuOnly: false, menu: true, shortcuts: [] };
  const live = { ...base, hunting: true, shortcuts: [
    { id: 'framework:reload', key: 'p', disabledBy: null },
    { id: 'framework:capture', key: 'ctrl add', disabledBy: null },
    { id: 'framework:skip', key: 'ctrl add', disabledBy: { row: 'framework:capture' } }
  ] };
  const load = info => efmrHotkeys(root, current, { control: { hotkeys: async () => info } });
  const data = await load(live);
  assert.deepEqual(['reload', 'capture', 'skip'].map(action => [row(data, action).key, row(data, action).edit.value]),
    [['p', 'r'], ['ctrl add', 'ctrl next'], ['ctrl add', 'off']]);
  assert.equal(row(data, 'skip').disabledBy.row, 'framework:capture');
  fs.writeFileSync(path.join(root, 'efmr-hunting.ini'), '[hunting]\nenabled=1\n');
  assert.equal(row(await load({ ...live, hunting: false }), 'capture').active, false);
  assert.equal(row(await load(base), 'reload').key, 'f10', 'the old running DLL cannot use the new key yet');
});

test('the EFMR fallback keeps the last loaded shortcut across a failed reload and follows a return to F10', () => {
  const parse = log => snapshot({}, null, scan(Buffer.from(log)));
  const header = 'EFMR ready 1.1.0.260 local\nHUD shortcut toggle key=prior\nscripts=4 nativeEntries=1 fallbackPacks=0 unprovided=2\n';
  const begin = 'Control reload preparing scripts in background\n';
  const loaded = 'F10 reloaded 5 scripts nativeEntries=2 fallbackPacks=0 shaderOverrides=0 shaderConflicts=0 unprovided=1\n';
  const first = header + 'Reload shortcut key=numpad5\n';
  assert.equal(parse(first).reloadKey, 'numpad5');
  assert.deepEqual(parse(first).hud, { state: 'toggle', key: 'prior' });
  assert.equal(parse(first + begin + 'F10 kept current scripts because background loading failed\n').reloadKey, 'numpad5');
  const second = first + begin + 'Reload shortcut key=r\n' + loaded;
  assert.equal(parse(second).reloadKey, 'r');
  assert.equal(parse(second + 'F10 preparing scripts in background\n' + loaded).reloadKey, 'f10');
});

test('managed EFMR reload sends the loaded key before the saved one, and a separate EFF key only when needed', async t => {
  const { root, save } = fixture(t);
  const Module = require('node:module');
  const { EventEmitter } = require('node:events');
  const { ControlError } = require('../app/src/main/games/endfield/control-pipe.cjs');
  const original = Module._load;
  const sent = [];
  const running = { root, reload: async () => { throw new ControlError('unavailable'); } };
  let companion = null;
  const settings = { getGameById: id => ({ id, primaryLoader: 'efmr' }), getActiveGameScopeId: () => 'another-game' };
  const child = {
    spawn: (_, [mode, encoded]) => {
      sent.push(mode === 'f10' ? mode : JSON.parse(Buffer.from(encoded, 'base64url').toString()).pressed.map(token => token.code).join(' '));
      const emitter = new EventEmitter();
      queueMicrotask(() => emitter.emit('close', 0));
      return emitter;
    },
    exec: () => assert.fail('do not fall back to a hard-coded command')
  };
  const helperPath = require.resolve('../app/src/main/overlay/helper.cjs');
  const loaderPath = require.resolve('../app/src/main/games/loader-hotkeys.cjs');
  const helperMock = {
    'child_process': child,
    '../config/store.cjs': { currentConfig: { overlayAutoReloadCommand: 'QaqrKeyHelper.exe f10' } },
    '../core/logger.cjs': {},
    './activity.cjs': { overlayActivity: { invalidate() {} }, prepareOverlayActivity() {} },
    './helper-paths.cjs': { isManagedOverlayHelperCommand: () => true, resolveBundledHelperPath: name => path.join(root, name) },
    '../games/endfield/efmr-control.cjs': { controlFor: () => running, gameProcessId: () => 123 },
    '../games/endfield/eff-control.cjs': { effControlFor: () => companion }
  };
  const loaderMock = {
    './settings.cjs': settings, '../persist/layout.cjs': {}, './environment.cjs': {},
    '../runtime/data-paths.cjs': { getLoaderDataRoot: name => name === 'EFMR' ? root : path.join(root, name) }
  };
  t.mock.method(Module, '_load', function (name, parent, isMain) {
    const mocks = parent?.filename === helperPath ? helperMock : parent?.filename === loaderPath ? loaderMock : {};
    return Object.hasOwn(mocks, name) ? mocks[name] : original.call(this, name, parent, isMain);
  });
  fs.writeFileSync(path.join(root, 'QaqrKeyHelper.exe'), 'not executed');
  const { triggerOverlayReload } = require(helperPath);
  const reload = () => triggerOverlayReload({ gameId: 'endfield' });
  save('reload_key', 'add');
  await reload();
  assert.deepEqual(sent.splice(0), ['VK_ADD']);
  fs.writeFileSync(path.join(root, 'efmr.log'), 'EFMR ready 1.1.0.260 local\nscripts=9 nativeEntries=1 fallbackPacks=0 unprovided=0\nReload shortcut key=p\n');
  await reload();
  assert.deepEqual(sent.splice(0), ['VK_P']);
  companion = running;
  await reload();
  assert.deepEqual(sent.splice(0), ['VK_P', 'VK_F10']);
  fs.mkdirSync(path.join(root, 'EFF'));
  fs.writeFileSync(path.join(root, 'EFF/eff.ini'), '[Hotkeys]\nreload=P\n');
  await reload();
  assert.deepEqual(sent.splice(0), ['VK_P']);
  companion = null;
  fs.appendFileSync(path.join(root, 'efmr.log'), 'F10 preparing scripts in background\nReload shortcut key=numpad_enter\nF10 reloaded 1 scripts nativeEntries=1 fallbackPacks=0 unprovided=0\n');
  await assert.rejects(reload(), /小键盘回车/);
  assert.deepEqual(sent, []);
});
