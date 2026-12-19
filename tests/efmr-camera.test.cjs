const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { cameraSettings, cameraKeys, setCamera } = require('../app/src/main/games/endfield/native-camera.cjs');

function fixture(t) {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-camera-'));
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

test('EFMR .262 Dolly Zoom shares the existing path controls, keeps other camera settings and restores defaults', t => {
  const f = fixture(t);
  const current = '1.1.0.262', previous = '1.1.0.261';
  const defaults = { path_mode: 'normal', path_subject_distance: 5, path_target_fov: 35 };
  const settings = version => cameraSettings(f.root, version);
  const save = change => setCamera(f.root, change, current);
  const shot = () => Object.fromEntries(Object.keys(defaults).map(name => [name, settings(current)[name]]));
  assert.deepEqual(shot(), defaults);
  assert.equal(settings(previous).features.dolly, undefined);
  for (const [name, value] of Object.entries(defaults)) {
    assert.equal(settings(previous)[name], undefined);
    assert.throws(() => setCamera(f.root, { [name]: value }, previous));
    assert.throws(() => setCamera(f.root, { [name]: value }, 'unknown'));
  }
  assert.equal(fs.existsSync(f.file), false);
  save({ enabled: 'on', path: 'on' });
  assert.doesNotMatch(f.text(), /path_(mode|subject_distance|target_fov)/);
  const manual = '\uFEFF[camera]\r\n; custom camera\r\npath=on\r\npath_segment=2.5\r\npath_loop=on\r\npath_play=p\r\npad_chord=x+b\r\n';
  f.write(manual);
  save({ path_mode: 'dolly_zoom', path_subject_distance: 0.1, path_target_fov: 150 });
  assert.deepEqual(shot(), { path_mode: 'dolly_zoom', path_subject_distance: 0.1, path_target_fov: 150 });
  save({ path_subject_distance: 1000, path_target_fov: 1 });
  save({ path: 'off' });
  assert.equal(cameraKeys(f.root, current).actions.path_play.active, false);
  save({ path: 'on' });
  assert.deepEqual(shot(), { path_mode: 'dolly_zoom', path_subject_distance: 1000, path_target_fov: 1 });
  assert.deepEqual(cameraKeys(f.root, current).actions.path_play, { key: 'p', active: true });
  assert.equal(settings(current).pad_chord, 'x+b');
  const before = f.text();
  for (const bad of [{ path_mode: 'dolly' }, { path_subject_distance: 0.099 }, { path_subject_distance: 1000.01 },
    { path_target_fov: 0.99 }, { path_target_fov: 150.1 }, { path_target_fov: NaN }, { path_subject_distance: 'off' }])
    assert.throws(() => save(bad));
  assert.equal(f.text(), before);
  setCamera(f.root, { follow: 'on' }, previous);
  assert.equal(f.text(), before + 'follow=on\r\n');
  save(defaults);
  assert.deepEqual(shot(), defaults);
  assert.ok(f.text().startsWith(manual));
  for (const bad of ['path_mode=invalid', 'path_mode=normal\npath_mode=dolly_zoom', 'path_target_fov=0', 'path_subject_distance=-1']) {
    const raw = manual + bad + '\r\n';
    f.write(raw);
    assert.deepEqual(settings(current), { readOnly: true });
    assert.throws(() => save(defaults), /efmr-camera\.ini/);
    assert.equal(f.text(), raw);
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

const { padDefaults, padButtons, padChange, validPadValue } = require('../app/src/shared/efmr-camera-pad.mjs');
const padVersion = '1.1.0.261';
test('EFMR .261 offers the 11 pad bindings without creating a file or writing defaults and leaves older cameras unchanged', t => {
  const f = fixture(t);
  const initial = cameraSettings(f.root, padVersion);
  assert.equal(initial.exists, false);
  assert.deepEqual(cameraKeys(f.root, padVersion).pad, padDefaults);
  assert.deepEqual(Object.fromEntries(Object.keys(padDefaults).map(key => [key, initial[key]])), padDefaults);
  assert.equal(Object.keys(padDefaults).length, 11);
  assert.equal(fs.existsSync(f.file), false);
  assert.throws(() => setCamera(f.root, { pad_chord: 'a+b' }, padVersion));
  setCamera(f.root, { enabled: 'on' }, padVersion);
  const before = f.text();
  assert.doesNotMatch(before, /pad_(?!toggle)/);
  setCamera(f.root, padDefaults, padVersion);
  assert.equal(f.text(), before);
  for (const old of ['1.1.0.260', 'unknown', undefined]) {
    assert.equal(cameraSettings(f.root, old).pad_move, undefined);
    assert.equal(cameraKeys(f.root, old).pad, undefined);
    for (const field of Object.keys(padDefaults))
      assert.throws(() => setCamera(f.root, { [field]: padDefaults[field] }, old));
  }
  assert.equal(f.text(), before);
  f.write('[camera]\npad_chord=a+x\n');
  setCamera(f.root, { follow: 'on' }, '1.1.0.260');
  assert.equal(f.text(), '[camera]\npad_chord=a+x\nfollow=on\n');
});

test('gamepad swaps and resets preserve comments, keyboard keys and a disabled toggle chord', t => {
  const f = fixture(t);
  const manual = '\uFEFF[camera]\r\n; custom\r\nforward=i\r\npad_chord = l3+r3  \r\npad_toggle=off\r\n';
  f.write(manual);
  const set = patch => setCamera(f.root, patch, padVersion);
  const pad = () => cameraKeys(f.root, padVersion).pad;
  set({ pad_chord: 'rt+l3' });
  assert.equal(f.text(), manual.replace('l3+r3', 'rt+l3'));
  assert.throws(() => set({ pad_move: 'right' }), /已在用/);
  assert.throws(() => set({ pad_rise: 'lt' }), /已在用/);
  assert.equal(f.text(), manual.replace('l3+r3', 'rt+l3'));
  const sticks = padChange(pad(), 'pad_move', 'right');
  const triggers = padChange(pad(), 'pad_rise', 'lt');
  assert.deepEqual(sticks, { pad_move: 'right', pad_turn: 'left' });
  assert.deepEqual(triggers, { pad_rise: 'lt', pad_sink: 'rt' });
  set({ ...sticks, ...triggers });
  assert.deepEqual(pad(), { ...padDefaults, ...sticks, ...triggers, pad_chord: 'rt+l3' });
  set({ pad_move: 'off', pad_turn: 'off', pad_fast: 'off', pad_reset: 'off' });
  set(padChange(pad(), 'pad_reset', 'lb'));
  assert.equal(pad().pad_roll_left, 'off');
  set({ pad_rise: 'left', pad_move: 'left', back: 'left' });
  assert.equal(cameraKeys(f.root, padVersion).actions.back.key, 'left');
  assert.equal(pad().pad_rise, 'left');
  assert.equal(pad().pad_move, 'left');
  set({ pad_toggle: 'on' });
  assert.equal(pad().pad_chord, 'rt+l3');
  set({ pad_toggle: 'off' });
  set(padDefaults);
  assert.deepEqual(pad(), padDefaults);
  assert.ok(f.text().startsWith(manual));
  assert.equal(cameraSettings(f.root, padVersion).pad_toggle, 'off');
  assert.equal(cameraKeys(f.root, padVersion).actions.forward.key, 'i');
  assert.equal(cameraKeys(f.root, padVersion).actions.back.key, 'left');
});

test('invalid hand-written camera pad values, repeated fields and collisions are protected even with the switch off', t => {
  const f = fixture(t);
  for (const button of padButtons) {
    assert.ok(validPadValue('pad_fast', button));
    assert.ok(validPadValue('pad_chord', button + (button === 'a' ? '+b' : '+a')));
  }
  for (const invalid of ['pad_chord=a+a', 'pad_chord=off+a', 'pad_chord=a+', 'pad_chord=+b', 'pad_chord=a+b+y',
    'pad_chord=lt + rt', 'pad_chord=ps_cross+lb', 'pad_chord=left', 'pad_move=right', 'pad_turn=left', 'pad_move=up',
    'pad_rise=lt', 'pad_rise=lb', 'pad_rise=x\npad_reset=x', 'pad_rise=a\npad_rise=b', 'pad_rise=', 'pad_reset=Left',
    'pad_foo=off', 'pad_chord=off']) {
    const text = '[camera]\npad_toggle=off\n' + invalid + '\n';
    f.write(text);
    assert.deepEqual(cameraSettings(f.root, padVersion), { readOnly: true }, invalid);
    assert.deepEqual(cameraKeys(f.root, padVersion), { readOnly: true }, invalid);
    assert.throws(() => setCamera(f.root, { move_speed: 5 }, padVersion), /efmr-camera\.ini/);
    assert.equal(f.text(), text);
  }
});
