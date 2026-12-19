const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { cameraSettings, cameraKeys, setCamera } = require('../app/src/main/games/endfield/native-camera.cjs');

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-camera-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const file = path.join(root, 'efmr-camera.ini');
  return { root, file, write: text => fs.writeFileSync(file, text), text: () => fs.readFileSync(file, 'utf8') };
}
const shown = { enabled: 'on', toggle: 'off', pad_toggle: 'on', hold: 'f6', follow: 'off', fov: 'off', move_speed: 3, mouse_turn: 0.1, exists: true };

test('a missing file shows the camera off and only turning it on creates the file with a switch key', t => {
  const f = fixture(t);
  assert.deepEqual(cameraSettings(f.root), { ...shown, enabled: 'off', toggle: 'f7', exists: false });
  setCamera(f.root, { enabled: 'off' });
  assert.throws(() => setCamera(f.root, { fov: 90 }));
  assert.equal(fs.existsSync(f.file), false);
  setCamera(f.root, { enabled: 'on' });
  assert.equal(f.text(), '[camera]\r\nenabled=on\r\ntoggle=f7\r\npad_toggle=on\r\nhold=f6\r\nfollow=off\r\nfov=off\r\nmove_speed=3\r\nmouse_turn=0.1\r\n');
  assert.deepEqual(cameraSettings(f.root), { ...shown, toggle: 'f7' });
});

test('edits keep comments, hidden keys, spacing and line endings, and append what the file lacks', t => {
  const f = fixture(t);
  const manual = '\uFEFF; my camera\r\n[camera]\r\ntoggle = vk_f8\r\nforward=i\r\nturn_speed=200\r\n# keep\r\nfov = 75\r\n';
  f.write(manual);
  assert.deepEqual(cameraSettings(f.root), { ...shown, toggle: 'f8', fov: 75 });
  setCamera(f.root, { fov: 90.5, follow: 'on' });
  setCamera(f.root, { toggle: 'f9', move_speed: 12.5, mouse_turn: 0.05 });
  assert.equal(f.text(), manual.replace('vk_f8', 'f9').replace('75', '90.5') + 'follow=on\r\nmove_speed=12.5\r\nmouse_turn=0.05\r\n');
  setCamera(f.root, { fov: 'off' });
  assert.equal(cameraSettings(f.root).fov, 'off');
  const before = f.text();
  setCamera(f.root, { fov: 'off', toggle: 'f9' });
  assert.equal(f.text(), before, 'an unchanged value writes nothing');
});

test('values outside the runtime ranges, unknown fields and clashing keys are refused without writing', t => {
  const f = fixture(t);
  f.write('[camera]\nforward=f8\n');
  const before = f.text();
  for (const change of [{ fov: 10 }, { fov: 151 }, { fov: 'auto' }, { move_speed: 0 }, { move_speed: 1001 }, { mouse_turn: 0.0001 },
    { mouse_turn: 11 }, { follow: 'yes' }, { toggle: 'f10' }, { toggle: 'end' }, { turn_speed: 100 }, { forward: 'f10' }, { forward: 'ctrl w' }, { forward: 'page_up' }, {}, null, [], { fov: '1e2' }]) {
    assert.throws(() => setCamera(f.root, change), JSON.stringify(change));
  }
  assert.throws(() => setCamera(f.root, { toggle: 'f8' }), 'forward uses f8');
  assert.throws(() => setCamera(f.root, { toggle: 'f6' }), 'hold keeps its default f6');
  assert.equal(f.text(), before);
  setCamera(f.root, { hold: 'off' });
  setCamera(f.root, { toggle: 'f6' });
  assert.equal(f.text(), '[camera]\nforward=f8\nhold=off\ntoggle=f6\n');
});

test('a file the page cannot read back stays read-only and untouched', t => {
  const f = fixture(t);
  for (const text of ['', 'toggle=f7\n', '; only a comment\n', '[camera]\nfov=200\n', '[camera]\nfov=60\nfov=70\n', '[camera]\nnot a setting\n',
    '[camera]\n[other]\n', '[camera]\nmove_speed=fast\n', '[camera]\n; ' + 'x'.repeat(4096) + '\n']) {
    f.write(text);
    assert.deepEqual(cameraSettings(f.root), { readOnly: true }, JSON.stringify(text));
    assert.throws(() => setCamera(f.root, { enabled: 'off' }), /efmr-camera\.ini/);
    assert.equal(f.text(), text);
  }
  fs.writeFileSync(f.file, Buffer.from('[camera]\nenabled=on\n', 'utf16le'));
  assert.deepEqual(cameraSettings(f.root), { readOnly: true });
});

test('depth of field and keyframes show and write only for runtimes that read them, and their values follow the runtime ranges', t => {
  const f = fixture(t);
  f.write('[camera]\ntoggle=f7\ndof_near=2\n');
  // Too old for either group: nothing of them shows, nothing of them is written, a key already in the file stays.
  assert.deepEqual(cameraSettings(f.root, '1.1.0.253'), { ...shown, toggle: 'f7' });
  assert.throws(() => setCamera(f.root, { dof: 'on' }, '1.1.0.253'));
  setCamera(f.root, { follow: 'on' }, '1.1.0.253');
  assert.equal(f.text(), '[camera]\ntoggle=f7\ndof_near=2\nfollow=on\n');
  const dof = { dof: 'off', dof_focus: 'auto', dof_near: 2, dof_far: 4, dof_band: 0.25 };
  const keyframes = { path: 'off', path_segment: 3, path_loop: 'off', path_ease: 'on' };
  assert.deepEqual(cameraSettings(f.root, '1.1.0.254'), { ...shown, toggle: 'f7', follow: 'on', ...dof, features: { dof: { blocked: null } } });
  assert.throws(() => setCamera(f.root, { path: 'on' }, '1.1.0.254'));
  assert.deepEqual(cameraSettings(f.root, '1.1.0.255'),
    { ...shown, toggle: 'f7', follow: 'on', ...dof, ...keyframes, features: { dof: { blocked: null }, path: { blocked: null } } });
  const before = f.text();
  for (const change of [{ dof_focus: 0.05 }, { dof_focus: 1001 }, { dof_focus: 'near' }, { dof_far: 10.5 }, { dof_far: -1 }, { dof_band: 0 },
    { dof_band: 1.5 }, { dof: 'yes' }, { path_segment: 0.1 }, { path_segment: 61 }, { path_loop: 1 }, { focus_closer: 'f10' }, { path_add: 'page down' }]) {
    assert.throws(() => setCamera(f.root, change, '1.1.0.255'), JSON.stringify(change));
  }
  assert.equal(f.text(), before);
  setCamera(f.root, { dof: 'on', dof_focus: 0.1, dof_far: 0, path: 'on', path_segment: 0.2, path_loop: 'on' }, '1.1.0.255');
  setCamera(f.root, { dof_focus: 1000, dof_far: 10, path_segment: 60 }, '1.1.0.260');
  assert.equal(f.text(), before + 'dof=on\ndof_focus=1000\ndof_far=10\npath=on\npath_segment=60\npath_loop=on\n');
  setCamera(f.root, { dof_focus: 'auto' }, '1.1.0.255');
  assert.equal(cameraSettings(f.root, '1.1.0.255').dof_focus, 'auto');
  for (const text of ['[camera]\ndof_band=0\n', '[camera]\ndof_near=0.0\n', '[camera]\npath_segment=0.1\n', '[camera]\ndof_focus=0.09\n']) {
    f.write(text);
    assert.deepEqual(cameraSettings(f.root, '1.1.0.255'), { readOnly: true }, text);
  }
});

test('a group\'s keys count against the others only while it is on, and a clash keeps it off with the keys named', t => {
  const f = fixture(t);
  // Page Up is the default focus key; with the depth of field off, moving up with it is fine.
  f.write('[camera]\ntoggle=f7\nup=prior\nfocus_farther=end\n');
  const blocked = cameraSettings(f.root, '1.1.0.255').features;
  assert.match(blocked.dof.blocked, /Page Up/);
  assert.match(blocked.dof.blocked, /\bup\b/);
  assert.equal(blocked.path.blocked, null);
  const before = f.text();
  assert.throws(() => setCamera(f.root, { dof: 'on' }, '1.1.0.255'), /Page Up/);
  assert.equal(f.text(), before);
  // focus_farther=end is free while the depth of field is off, so the keyframes may take End.
  setCamera(f.root, { path: 'on' }, '1.1.0.255');
  f.write('[camera]\ntoggle=f7\nup=space2\nfocus_farther=end\npath=on\n');
  const dof = cameraSettings(f.root, '1.1.0.255').features.dof.blocked;
  assert.match(dof, /End/);
  assert.match(dof, /path_play/);
  // A switch key may not take a key the depth of field holds while it is on.
  f.write('[camera]\ntoggle=f7\ndof=on\nfocus_closer=f8\n');
  assert.throws(() => setCamera(f.root, { hold: 'f8' }, '1.1.0.255'));
  setCamera(f.root, { dof: 'off' }, '1.1.0.255');
  setCamera(f.root, { hold: 'f8' }, '1.1.0.255');
  assert.equal(f.text(), '[camera]\ntoggle=f7\ndof=off\nfocus_closer=f8\nhold=f8\n');
});

test('every action key can be set by its runtime name, in place, never shared with another bound action', t => {
  const f = fixture(t);
  f.write('[camera]\ntoggle=f7\nforward=i\n');
  setCamera(f.root, { forward: 'w', reset: 'end' }, '1.1.0.255');
  assert.equal(f.text(), '[camera]\ntoggle=f7\nforward=w\nreset=end\n');
  assert.throws(() => setCamera(f.root, { back: 'w' }, '1.1.0.255'), /已在用/);
  assert.throws(() => setCamera(f.root, { roll_left: 'f7' }, '1.1.0.255'), 'the switch key');
  // A key of a group that is off is unbound, so the keyframes may keep End while they are off.
  setCamera(f.root, { path_play: 'end' }, '1.1.0.255');
  assert.throws(() => setCamera(f.root, { path_play: 'end' }, '1.1.0.254'), 'too old for keyframes');
  setCamera(f.root, { back: 'off' }, '1.1.0.255');
  const keys = cameraKeys(f.root, '1.1.0.255');
  assert.deepEqual([keys.exists, keys.actions.forward, keys.actions.back, keys.actions.toggle, keys.actions.path_play, keys.actions.focus_closer],
    [true, { key: 'w', active: true }, { key: 'off', active: true }, { key: 'f7', active: true }, { key: 'end', active: false }, { key: 'prior', active: false }]);
  assert.equal(cameraKeys(f.root, '1.1.0.253').actions.path_play, undefined);
  f.write('[camera]\nforward=w\nforward=i\n');
  assert.deepEqual(cameraKeys(f.root, '1.1.0.255'), { readOnly: true });
});
