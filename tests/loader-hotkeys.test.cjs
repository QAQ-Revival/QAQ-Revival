const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const Module = require('node:module');

const main = path.resolve(__dirname, '../app/src/main');
const results = path.resolve(__dirname, '../test-results');
fs.mkdirSync(results, { recursive: true });
const root = fs.mkdtempSync(path.join(results, 'loader-hotkeys-'));
const settingsFile = path.join(main, 'games/settings.cjs');
const games = { active: 'endfield', mods: {} };
const originalLoad = Module._load, previousDataDir = process.env.QAQR_DATA_DIR;
process.env.QAQR_DATA_DIR = path.join(root, 'data');
Module._load = function (name, parent, isMain) {
  if (name === 'electron') return { app: { getPath: () => root, getAppPath: () => root, isPackaged: false } };
  if (parent && Module._resolveFilename(name, parent) === settingsFile) return { getActiveGameScopeId: () => games.active, getModsPath: id => games.mods[id], getGameById: () => null };
  return originalLoad.call(this, name, parent, isMain);
};
const hotkeys = require(path.join(main, 'games/loader-hotkeys.cjs'));
test.after(() => {
  Module._load = originalLoad;
  if (previousDataDir === undefined) delete process.env.QAQR_DATA_DIR;
  else process.env.QAQR_DATA_DIR = previousDataDir;
  fs.rmSync(root, { recursive: true, force: true });
});
const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); return file; };
const row = (state, id) => state.rows.find(item => item.id === id);

test('keys convert between a keydown, EFF names and 3DMigoto expressions', () => {
  const chord = hotkeys.chordFromInput({ code: 'KeyR', ctrl: true, alt: false, shift: true });
  assert.equal(hotkeys.effText(chord), 'Ctrl+Shift+R');
  assert.equal(hotkeys.migotoText(chord), 'ctrl no_alt shift R', '3DMigoto only parses letters bare');
  assert.deepEqual(hotkeys.parseEff('ctrl+shift+r'), chord);
  assert.deepEqual(hotkeys.parseMigoto('ctrl no_alt shift R'), chord);
  assert.equal(hotkeys.migotoText(hotkeys.chordFromInput({ code: 'PageUp' })), 'no_modifiers VK_PRIOR');
  assert.equal(hotkeys.migotoLabel('no_modifiers NO_VK_DECIMAL VK_NUMPAD0'), 'Num 0');
  assert.equal(hotkeys.migotoLabel('ctrl no_shift no_alt VK_F11'), 'Ctrl + F11');
  assert.throws(() => hotkeys.chordFromInput({ code: 'MetaLeft' }), /不能用作快捷键/);
});

test('XXMI keys are overridden beside d3dx.ini and restored by removing the override', async () => {
  const efmi = path.join(root, 'EFMI'), d3dx = path.join(efmi, 'd3dx.ini');
  const d3dxText = '[Include]\ninclude = qaqm\\qaqm_includer.ini\n\n[Hunting]\nhunting = 0\nreload_fixes = no_modifiers VK_F10\nreload_config = no_modifiers VK_F10\nwipe_user_config = ctrl alt no_shift VK_F10\nshow_original = ctrl no_shift no_alt VK_F11\nnext_pixelshader = no_modifiers NO_VK_DECIMAL VK_NUMPAD2\n\n[Input]\ntoggle_input = ctrl alt shift VK_END\n';
  write(d3dx, d3dxText);
  const includer = write(path.join(efmi, 'qaqm/qaqm_includer.ini'), '[IncludeKeypress]\ninclude = qaqm_keypress.ini\n');
  fs.mkdirSync(path.join(efmi, 'Mods'));
  games.mods.endfield = path.join(efmi, 'Mods');

  let state = hotkeys.status('endfield', 'xxmi');
  assert.equal(row(state, 'reload').value, 'F10');
  assert.equal(row(state, 'next_pixelshader').group, 'debug', 'bound hunting keys are listed under their ini names');
  assert.equal(row(state, 'next_vertexshader'), undefined, 'unbound hunting keys are not');
  assert.equal(hotkeys.customReloadKeys('endfield'), null, 'plain F10 keeps the default reload press');

  state = await hotkeys.set('endfield', 'xxmi', 'reload', { code: 'F9' });
  const overrides = path.join(efmi, 'qaqm/qaqm_hotkeys.ini');
  assert.match(fs.readFileSync(overrides, 'utf8'), /\[Hunting\]\nreload_config = no_modifiers VK_F9\nreload_fixes = no_modifiers VK_F9\n/);
  assert.match(fs.readFileSync(includer, 'utf8'), /\[IncludeHotkeys\]\ninclude = qaqm_hotkeys\.ini/);
  assert.equal(fs.readFileSync(d3dx, 'utf8'), d3dxText, 'd3dx.ini is never edited');
  assert.deepEqual([row(state, 'reload').value, row(state, 'reload').defaultValue, row(state, 'reload').customized], ['F9', 'F10', true]);
  assert.equal(hotkeys.customReloadKeys('endfield'), 'no_modifiers VK_F9');

  await assert.rejects(hotkeys.set('endfield', 'xxmi', 'wipe', { code: 'F9' }), /重新加载 Mod/);
  state = await hotkeys.set('endfield', 'xxmi', 'input', { code: 'Numpad2' });
  assert.equal(row(state, 'input').value, 'Num 2', 'hunting keys, inactive without hunting, do not block a choice');
  state = await hotkeys.set('endfield', 'xxmi', 'input', { code: 'End', ctrl: true, alt: true, shift: true });
  assert.equal(row(state, 'input').customized, false, 'choosing the d3dx.ini key again drops the override');

  state = await hotkeys.set('endfield', 'xxmi', 'reload', null);
  assert.equal(row(state, 'reload').value, 'F10');
  assert.equal(fs.existsSync(overrides), false);
  assert.doesNotMatch(fs.readFileSync(includer, 'utf8'), /IncludeHotkeys/, 'no include of a missing file is left behind');
});

test('EFF keys are edited in place in eff.ini and keep distinct keys', async () => {
  const ini = write(path.join(root, 'data/EFF/eff.ini'), '; EFF global settings\r\n[Hotkeys]\r\nreload=F10\r\ngui=INSERT\r\n\r\n[Graphics]\r\ndisable_camera_fade=true\r\n');
  let state = hotkeys.status('endfield', 'eff');
  assert.deepEqual(state.rows.map(item => [item.id, item.value, item.customized]), [['reload', 'F10', false], ['gui', 'Insert', false], ['toggle_mods', 'F11', false]]);

  state = await hotkeys.set('endfield', 'eff', 'toggle_mods', { code: 'End', ctrl: true });
  assert.equal(fs.readFileSync(ini, 'utf8'), '; EFF global settings\r\n[Hotkeys]\r\nreload=F10\r\ngui=INSERT\r\ntoggle_mods=Ctrl+END\r\n\r\n[Graphics]\r\ndisable_camera_fade=true\r\n');
  state = await hotkeys.set('endfield', 'eff', 'gui', { code: 'Home' });
  assert.match(fs.readFileSync(ini, 'utf8'), /\r\ngui=HOME\r\n/);
  await assert.rejects(hotkeys.set('endfield', 'eff', 'reload', { code: 'End', shift: true }), /暂停或恢复全部 Mod/, 'EFF compares keys without modifiers');
  state = await hotkeys.set('endfield', 'eff', 'gui', null);
  assert.deepEqual([row(state, 'gui').value, row(state, 'gui').customized], ['Insert', false]);
});
