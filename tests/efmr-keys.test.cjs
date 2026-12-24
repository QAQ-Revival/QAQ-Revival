const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const shelves = require('../app/src/main/characters/shelves.cjs');
const { summarizeKeys, followPadLayout, layout, chordsOverlap, diskKeys, liveScripts, efmrHotkeys } = require('../app/src/main/games/endfield/efmr-keys.cjs');
const { ControlError } = require('../app/src/main/games/endfield/efmr-control.cjs');

const group = { id: 'a\\b', title: 'A / B' };
const options = { hud_key: 'off', mods_key: 'f11', outline: 'off', outline_key: 'off', menu: 'on', menu_only: 'off' };
const camera = actions => ({ exists: true, enabled: 'on', pad_toggle: 'on', actions });
const row = (summary, id) => summary.rows.find(item => item.id === id);

test('controller buttons follow the PlayStation names by place unless a family is named itself', () => {
  assert.deepEqual(followPadLayout(['ps_cross']), ['ps_cross', 'xb_a', 'ns_b']);
  // Switch follows the PlayStation name even when Xbox is named on its own.
  assert.deepEqual(followPadLayout(['ps_cross', 'xb_b']), ['ps_cross', 'xb_b', 'ns_b']);
  assert.deepEqual(followPadLayout(['xb_a']), ['xb_a', 'ps_cross', 'ns_b']);
  assert.deepEqual(followPadLayout(['ps_touchpad']), ['ps_touchpad']);
  assert.deepEqual(layout(['ns_capture']).ns, ['ns_capture']);
  assert.deepEqual(followPadLayout(['ctrl ps_share']), ['ctrl ps_share', 'ctrl xb_back', 'ctrl ns_minus']);
  assert.deepEqual(layout(['f7', 'ps_options']), { keyboard: ['f7'], ps: ['ps_options'], xb: ['xb_start'], ns: ['ns_plus'] });
});

test('chords press together only when one press can satisfy both', () => {
  assert.equal(chordsOverlap('f8', 'f8 no_modifiers'), true);
  assert.equal(chordsOverlap('ctrl f8', 'f8 no_modifiers'), false);
  assert.equal(chordsOverlap('ctrl f8', 'f8'), true);
  assert.equal(chordsOverlap('no_shift f8', 'shift f8'), false);
  assert.equal(chordsOverlap('vk_f8', 'control f8'), true);
  assert.equal(chordsOverlap('f7', 'f8'), false);
  assert.equal(chordsOverlap('no_f7 f8', 'f7 f8'), false);
});

test('a script key that uses a key alone takes it from the runtime shortcuts, in the runtime order', () => {
  const scripts = [{ group, section: 'keyswap', type: 'toggle', forward: ['f8'], back: [] }];
  let summary = summarizeKeys({ options: { ...options, mods_key: 'f8' }, scripts });
  assert.deepEqual(row(summary, 'framework:mods_key').disabledBy, { row: 'mod:a\\b:keyswap' });
  assert.deepEqual(summary.conflicts, [{ key: 'f8', rows: ['mod:a\\b:keyswap', 'framework:mods_key'], disabled: ['framework:mods_key'], together: ['mod:a\\b:keyswap'] }]);
  // A chord with a modifier does not claim the key, and Ctrl+F8 never presses a shortcut that wants F8 alone.
  summary = summarizeKeys({ options: { ...options, mods_key: 'f8' }, scripts: [{ ...scripts[0], forward: ['ctrl f8'] }] });
  assert.equal(row(summary, 'framework:mods_key').disabledBy, null);
  assert.deepEqual(summary.conflicts, []);
  // In menu-only mode script keys neither respond nor take keys.
  summary = summarizeKeys({ options: { ...options, mods_key: 'f8', menu_only: 'on' }, scripts });
  assert.equal(row(summary, 'mod:a\\b:keyswap').active, false);
  assert.equal(row(summary, 'framework:mods_key').disabledBy, null);
  assert.deepEqual(summary.conflicts, []);
  // The HUD shortcut comes before the mods shortcut, which comes before the outline.
  summary = summarizeKeys({ options: { ...options, hud_key: 'f7', mods_key: 'f7', outline: 'on', outline_key: 'f7' } });
  assert.deepEqual([row(summary, 'framework:hud_key').disabledBy, row(summary, 'framework:mods_key').disabledBy, row(summary, 'framework:outline_key').disabledBy],
    [null, { row: 'framework:hud_key' }, { row: 'framework:hud_key' }]);
  assert.deepEqual(summary.conflicts[0].disabled, ['framework:mods_key', 'framework:outline_key']);
});

test('free camera keys give way to scripts and shortcuts, a group that is off binds nothing, and the outline counts only while on', () => {
  const actions = { toggle: { key: 'f7', active: true }, hold: { key: 'f9', active: true }, forward: { key: 'w', active: true },
    focus_closer: { key: 'prior', active: false } };
  let summary = summarizeKeys({ options: { ...options, outline: 'on', outline_key: 'f9' }, camera: camera(actions) });
  assert.deepEqual(row(summary, 'camera:hold').disabledBy, { row: 'framework:outline_key' });
  assert.equal(row(summary, 'camera:focus_closer').active, false);
  assert.equal(row(summary, 'camera:focus_closer').inactive, 'dof');
  summary = summarizeKeys({ options: { ...options, outline: 'off', outline_key: 'f9' }, camera: camera(actions) });
  assert.equal(row(summary, 'camera:hold').disabledBy, null);
  // From .278 the key switches the outline on as well, so it is taken either way.
  summary = summarizeKeys({ options: { ...options, outline: 'off', outline_key: 'f9', outline_saved: true }, camera: camera(actions) });
  assert.equal(row(summary, 'framework:outline_key').inactive, null);
  assert.deepEqual(row(summary, 'camera:hold').disabledBy, { row: 'framework:outline_key' });
  // Movement keys are not taken by anyone: a script on W and the camera both respond.
  summary = summarizeKeys({ options, camera: camera(actions), scripts: [{ group, section: 'keyw', type: 'activate', forward: ['w'], back: [] }] });
  assert.deepEqual(summary.conflicts, [{ key: 'w', rows: ['mod:a\\b:keyw', 'camera:forward'], disabled: [], together: ['mod:a\\b:keyw', 'camera:forward'] }]);
  // Without the free camera switched on, its keys press nothing.
  summary = summarizeKeys({ options, camera: { ...camera(actions), enabled: 'off' }, scripts: [{ group, section: 'keyw', type: 'activate', forward: ['w'], back: [] }] });
  assert.deepEqual(summary.conflicts, []);
  assert.equal(row(summary, 'camera:pad:pad_toggle').inactive, 'cameraOff');
});

test('Mod keys sharing a key all respond, F10 reloads beside a script on it, and capture keys show only with hunting on', () => {
  const scripts = [
    { group, section: 'keyone', type: 'activate', forward: ['f5'], back: [] },
    { group: { id: 'c', title: 'C' }, section: 'keytwo', type: 'cycle', forward: ['f5'], back: ['f10'] }
  ];
  const menus = [{ group, section: 'nativemenuwardrobe', bindings: [{ event: 'toggle', chords: ['f6', 'ps_options'] }] }];
  let summary = summarizeKeys({ options: { ...options, hud_key: 'f6' }, scripts, menus });
  const f5 = summary.conflicts.find(item => item.key === 'f5');
  assert.deepEqual([f5.disabled, f5.together], [[], ['mod:a\\b:keyone', 'mod:c:keytwo']]);
  assert.deepEqual(summary.conflicts.find(item => item.key === 'f10').together, ['mod:c:keytwo', 'framework:reload']);
  // The menu's toggle takes F6 from the HUD shortcut, unless the menus are off.
  assert.deepEqual(row(summary, 'framework:hud_key').disabledBy, { row: 'menu:a\\b:nativemenuwardrobe:0' });
  assert.deepEqual(row(summary, 'menu:a\\b:nativemenuwardrobe:0').layout.xb, ['xb_start']);
  summary = summarizeKeys({ options: { ...options, hud_key: 'f6', menu: 'off' }, scripts, menus });
  assert.equal(row(summary, 'framework:hud_key').disabledBy, null);
  assert.equal(row(summary, 'menu:a\\b:nativemenuwardrobe:0').inactive, 'menuOff');
  assert.equal(row(summary, 'framework:capture'), undefined);
  summary = summarizeKeys({ options, hunting: true, scripts: [{ group, section: 'keyf8', type: 'activate', forward: ['f8'], back: [] }] });
  assert.deepEqual(summary.conflicts.map(item => [item.key, item.together]), [['f8', ['mod:a\\b:keyf8', 'framework:capture']]]);
});

function fixture(t) {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), 'qaqr-efmr-keys-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (relative, text) => {
    fs.mkdirSync(path.dirname(path.join(root, relative)), { recursive: true });
    fs.writeFileSync(path.join(root, relative), text);
  };
  return { root, write };
}

test('keys on disk are read as the runtime loads them and placed by Mod; the running game\'s list goes into the same groups', t => {
  const { root, write } = fixture(t);
  write('d3dx.ini', '[Include]\ninclude_recursive = Mods\nexclude_recursive = DISABLED*\n');
  write('Mods/佩丽卡/Coat/coat.ini', 'namespace = Coat\\Main\n[KeySwap]\nkey = VK_F5\nback = f4\ntype = cycle\n$swap = 0,1\n[KeyNothing]\n$a=1\n[PresetA]\nkey=f3\n');
  write('Mods/佩丽卡/Coat/ef-vulkan.mod', 'version=1\nrequires=base-textures,menu\nentry=menu.ini\n');
  write('Mods/佩丽卡/Coat/menu.efvk', '[NativeMenuWardrobe]\nactive=1\npanel=*,0,0,20,20,none\ntoggle = f7, ps_options\nshortcut = 2, ctrl 1\nmove = -20, 0, ps_dpad_left\n');
  write('Mods/佩丽卡/Coat/menu.ini', '[KeyOld]\nkey = f2\n');
  write('Mods/佩丽卡/DISABLED_Old/old.ini', '[KeyGone]\nkey = f1\n');
  write('Mods/佩丽卡/Coat/DISABLED_extra.ini', '[KeyGone]\nkey = f1\n');
  write('Mods/佩丽卡/Coat/legacy.ini', '[NativeMenuIgnored]\ntoggle = f8\n');
  write('Core/EFMI/library.ini', '[KeyLibrary]\nkey = no_modifiers f12\n');
  const disk = diskKeys(root);
  assert.deepEqual(disk.scripts.map(item => [item.group.title, item.section, item.type, item.forward, item.back]), [
    ['佩丽卡 / Coat', 'keyswap', 'cycle', ['vk_f5'], ['f4']],
    ['Core\\EFMI', 'keylibrary', 'activate', ['no_modifiers f12'], []]
  ]);
  assert.deepEqual(disk.menus.map(menu => [menu.section, menu.bindings]), [['nativemenuwardrobe', [
    { event: 'toggle', chords: ['f7', 'ps_options'] }, { event: 'shortcut', chords: ['ctrl 1'], page: '2' },
    { event: 'move', chords: ['ps_dpad_left'], dx: -20, dy: 0 }, { event: 'primary', chords: ['lbutton'] },
    { event: 'secondary', chords: ['rbutton'] }, { event: 'close', chords: ['escape'] }]]]);
  const live = liveScripts(root, { keys: [
    { index: 0, scope: 'coat\\main', section: 'keyswap', type: 'cycle', keys: ['vk_f5'], back: ['f4'], steps: 2, current: 1, on: false },
    { index: 1, scope: 'mods\\佩丽卡\\other\\x.ini', section: 'keyx', type: 'toggle', keys: ['f6'], back: [], steps: 2, current: null, on: true }
  ] }, disk.namespaces);
  assert.deepEqual(live.map(item => [item.group.title, item.section, item.state]), [
    ['佩丽卡 / Coat', 'keyswap', { current: 1, steps: 2, on: false }],
    ['佩丽卡 / other', 'keyx', { current: null, steps: 2, on: true }]
  ]);
  // In a library sorted into tabs a Mod keeps its name, without the tab.
  fs.renameSync(path.join(root, 'Mods/佩丽卡'), path.join(root, 'Mods/moved'));
  fs.mkdirSync(path.join(root, 'Mods/角色'));
  fs.renameSync(path.join(root, 'Mods/moved'), path.join(root, 'Mods/角色/佩丽卡'));
  shelves.writeMarker(path.join(root, 'Mods'));
  assert.deepEqual(diskKeys(root).scripts.map(item => [item.group.title, item.group.id]), [['佩丽卡 / Coat', '角色\\佩丽卡\\coat'], ['Core\\EFMI', 'core']]);
});

test('one bad member rejects a whole native package, while orphan entries, disabled files and unlisted parts never load', t => {
  const { root, write } = fixture(t);
  const put = (name, text) => write('Mods/A/Pack/' + name, text);
  const manifest = 'version=1\nrequires=base-textures,entry-parts,menu,menu-input\nentry=a.ini\npart=pieces/z.efpart\npart=pieces/a.efpart\nentry=b.ini\n';
  write('d3dx.ini', '[Include]\nexclude_recursive=legacy.vkini\nexclude_recursive=archive[12].ini\n');
  put('a.ini', '[KeyOld]\nkey=f2');
  put('a.vkini', '[KeyVk]\nkey=f3');
  put('a.efvk', 'namespace=Pack\n[KeyFromEntry]');
  put('pieces/z.efpart', '\uFEFFkey=f4 ; inline\n[NativeMenuPanel]\nactive=1\npanel=*,0,0,10,10,none');
  put('pieces/a.efpart', 'active_shortcut=0, ctrl f5\nprimary=space\n[KeyFromPart]\nkey=f6');
  put('pieces/unused.efpart', '[KeyOrphan]\nkey=f7');
  put('b.ini', '[KeySecond]\nkey=f8');
  put('b.efvk', '[KeyNew]\nkey=f9');
  put('orphan.efvk', '[KeyOrphan]\nkey=f7');
  put('legacy.ini', '[KeyLegacy]\nkey=f1');
  put('legacy.vkini', '[KeySkipped]\nkey=f2');
  put('ARCHIVE1.ini', '[KeySkipped]\nkey=f2');
  put('DISABLED-pack/x.ini', '[KeySkipped]\nkey=f2');
  put('.hidden/x.ini', '[KeySkipped]\nkey=f2');
  put('off.ini', 'condition = 0\n[KeySkipped]\nkey=f2');
  put('nested/ef-vulkan.mod', 'invalid');
  put('nested/x.efpart', '[KeyNested]\nkey=f3');
  put('pieces/invalid.efpart', 'namespace=other\n[KeyInvalid]\nkey=f3');
  const names = () => diskKeys(root).scripts.map(item => item.section).sort();
  const fallback = ['keylegacy', 'keysecond', 'keyvk'];
  assert.deepEqual(names(), fallback);
  for (const bad of ['missing.efpart', 'nested/x.efpart', 'pieces/invalid.efpart', 'pieces/a.efpart', '../away.efpart']) {
    put('ef-vulkan.mod', manifest + 'part=' + bad);
    assert.deepEqual(names(), fallback, bad);
  }
  put('ef-vulkan.mod', manifest.replace('entry-parts', 'unknown'));
  assert.deepEqual(names(), fallback);
  put('ef-vulkan.mod', manifest.replace('entry-parts,', ''));
  assert.deepEqual(names(), fallback);
  put('ef-vulkan.mod', manifest);
  assert.deepEqual(names(), ['keyfromentry', 'keyfrompart', 'keylegacy', 'keynew']);
  const disk = diskKeys(root);
  assert.deepEqual(disk.scripts.find(item => item.section === 'keyfromentry').forward, ['f4']);
  assert.equal(disk.scripts.find(item => item.section === 'keyfrompart').file, 'Mods\\A\\Pack\\pieces\\a.efpart');
  assert.equal(disk.menus[0].file, 'Mods\\A\\Pack\\pieces\\z.efpart');
  assert.deepEqual(disk.menus[0].bindings.map(item => item.chords), [['ctrl f5'], ['space'], ['rbutton'], ['escape']]);
});

test('recursive selection excludes other trees, visits nested includes once and respects explicit vkini overrides', t => {
  const { root, write } = fixture(t);
  write('d3dx.ini', '[Include]\ninclude_recursive=Mods/Pack\ninclude=Mods/Pack/pinned.ini\nexclude_recursive=pinned.*');
  write('Mods/other.ini', '[KeyOther]\nkey=f4');
  write('Mods/Pack/pinned.ini', '[KeyOld]\nkey=f5');
  write('Mods/Pack/pinned.vkini', '[KeyExplicit]\nkey=f6');
  write('Mods/Pack/add.ini', '[IncludeMore]\ninclude_recursive=../../extra\ninclude=base.efpart');
  write('Mods/Pack/base.efpart', '[KeyPart]\nkey=f9');
  write('extra/file.ini', '[Include]\ninclude_recursive=../Mods/Pack\n[KeyExtra]\nkey=f8');
  assert.deepEqual(diskKeys(root).scripts.map(item => item.section), ['keyexplicit', 'keyextra']);
});

const snapshot = () => ({
  generation: 42, hidden: false, menuOnly: false, menu: true, outline: true,
  camera: { present: true, enabled: true, padToggle: true, dof: false, path: false },
  files: ['Mods\\A\\New\\Parts\\a.efpart', 'Mods\\A\\New\\b.efvk', 'Mods\\B\\Panel\\menu.efpart'],
  keys: [0, 1].map(index => ({ index, scope: 'shared', section: 'keyswap', file: index,
    type: 'cycle', keys: ['f7'], back: [], current: 0, steps: 2, on: false })),
  menus: [{ index: 0, scope: 'shared', section: 'nativemenufoo', file: 2, active: false, open: false, page: 1,
    bindings: [
      { event: 'active_shortcut', page: 0, chords: ['f6', 'ps_options', 'xb_start', 'ns_plus'], enabled: false },
      { event: 'open_at', chords: ['lbutton'], enabled: false },
      { event: 'move', chords: ['ctrl right'], dx: 25, dy: 0, enabled: false }
    ] }],
  shortcuts: [
    { id: 'framework:hud_key', key: 'f6', disabledBy: { menu: 0, binding: 0 } },
    { id: 'framework:mods_key', key: 'f7', disabledBy: { key: 1 } },
    { id: 'framework:outline_key', key: 'f9', disabledBy: null },
    { id: 'camera:hold', key: 'f9', disabledBy: { row: 'framework:outline_key' } },
    { id: 'camera:toggle', key: 'f7', disabledBy: null }
  ]
});

test('hotkeys uses runtime file and owner indices, including zero, and keeps unapplied settings separate', async t => {
  const { root, write } = fixture(t);
  write('efmr-options.ini', '[native]\nmenu_only=on\nmenu=off\nhud_key=f8');
  write('efmr-camera.ini', '[camera]\nenabled=on\nhold=f6');
  write('Mods/A/Old/mod.ini', 'namespace=shared\n[KeyGhost]\nkey=f6');
  const control = { hotkeys: async () => snapshot(), list: () => assert.fail('list is unrelated to hotkeys') };
  const data = await efmrHotkeys(root, '1.1.0.258', { control });
  assert.deepEqual([data.source, data.generation, data.menuOnly, data.runtimeMenuOnly], ['game', 42, true, false]);
  const [first, second, menu, open, move] = data.rows.filter(item => item.source === 'mod');
  assert.notEqual(first.id, second.id);
  assert.equal(first.file, 'Mods\\A\\New\\Parts\\a.efpart');
  assert.equal(second.group.title, 'A / New');
  assert.equal(second.state.current, 0);
  assert.deepEqual([menu.type, menu.page, menu.group.title, menu.active, menu.state.enabled], ['active_shortcut', 0, 'B / Panel', true, false]);
  assert.deepEqual(menu.layout.xb, ['xb_start']);
  assert.equal(open.type, 'open_at');
  assert.deepEqual([move.dx, move.dy], [25, 0]);
  const hud = row(data, 'framework:hud_key'), hold = row(data, 'camera:hold');
  assert.deepEqual([hud.chords, hud.edit.value, hud.disabledBy.row], [['f6 no_modifiers'], 'f8', menu.id]);
  assert.deepEqual([hold.chords, hold.edit.value, hold.disabledBy.row], [['f9'], 'f6', 'framework:outline_key']);
  assert.equal(row(data, 'framework:mods_key').disabledBy.row, second.id);
  assert.equal(row(data, 'camera:toggle').disabledBy, null, 'an explicit null overrides local heuristics');
  assert.deepEqual(data.conflicts.find(item => item.key === 'f6').disabled, ['framework:hud_key']);
  assert.equal(data.rows.some(item => item.label === 'ghost'), false);
  control.hotkeys = async () => ({ ...snapshot(), generation: undefined, keys: [], menus: [], shortcuts: [], hidden: true });
  const empty = await efmrHotkeys(root, '1.1.0.258', { control });
  assert.equal(empty.hidden, true);
  assert.equal(empty.generation, null);
  assert.equal(empty.rows.some(item => item.source === 'mod'), false);
});

test('an old list supplies only script state, while too_large, partial keys and unreachable pipes retain the disk estimate', async t => {
  const { root, write } = fixture(t);
  write('Mods/A/B/old.ini', 'namespace=custom\n[KeyFile]\nkey=f6');
  write('Mods/A/B/ef-vulkan.mod', 'version=1\nrequires=base-textures,menu\nentry=menu.ini');
  write('Mods/A/B/menu.efvk', '[NativeMenuA]\nactive=1\ntoggle=f5\npanel=*,0,0,20,20,none');
  const remote = reason => { throw new ControlError('remote', { remote: reason }); };
  const list = { keys: [{ index: 0, scope: 'custom', section: 'keygame', type: 'toggle', keys: ['f9'], back: [], on: true }] };
  const control = { hotkeys: () => remote('unknown_command'), list: async () => ({ list, status: { menuOnly: true, hidden: true } }) };
  const load = () => efmrHotkeys(root, '1.1.0.257', { control });
  const legacy = await load();
  assert.deepEqual([legacy.source, legacy.generation, legacy.hidden], ['list', null, true]);
  assert.equal(row(legacy, 'mod:a\\b:keygame').inactive, 'menuOnly');
  assert.equal(row(legacy, 'mod:a\\b:keygame').state.on, true);
  assert.equal(row(legacy, 'menu:a\\b:nativemenua:0').file, 'Mods\\A\\B\\menu.efvk');
  control.list = () => remote('too_large');
  const disk = await load();
  assert.deepEqual([disk.source, disk.tooLarge, row(disk, 'mod:a\\b:keyfile').state], ['disk', true, null]);
  control.list = async () => ({ list: { ...list, truncated: true, totalKeys: 2 } });
  assert.equal((await load()).source, 'disk');
  control.hotkeys = () => { throw new ControlError('notRunning'); };
  control.list = () => assert.fail('do not probe an unavailable pipe twice');
  assert.equal((await load()).source, 'disk');
});

test('the camera pad editor shows the saved setting beside actual PS, Xbox and Switch positions and ignores pad overlaps', async t => {
  const { padDefaults } = require('../app/src/shared/efmr-camera-pad.mjs');
  const { root, write } = fixture(t);
  write('efmr-camera.ini', '[camera]\npad_toggle=off\npad_chord=x+y\npad_rise=b\npad_move=right\npad_turn=left\n');
  const info = snapshot();
  info.camera.pad = { ...padDefaults, pad_chord: 'a+rt', pad_rise: 'a', pad_zoom_out: 'off' };
  const control = { hotkeys: async () => info };
  const data = await efmrHotkeys(root, '1.1.0.261', { control });
  const pad = id => row(data, 'camera:pad:' + id);
  assert.equal(data.rows.filter(item => item.edit?.kind === 'cameraPad').length, 11);
  assert.deepEqual([pad('pad_toggle').key, pad('pad_toggle').edit.value], ['on', 'off']);
  assert.deepEqual([pad('chord').key, pad('chord').edit.value, pad('chord').active], ['a+rt', 'x+y', true]);
  assert.deepEqual(pad('chord').layout, { keyboard: [], ps: ['ps_cross ps_r2'], xb: ['xb_a xb_right_trigger'], ns: ['ns_b ns_zr'] });
  assert.deepEqual([pad('move').key, pad('move').edit.value], ['left', 'right']);
  assert.deepEqual([pad('rise').key, pad('rise').edit.value], ['a', 'b']);
  assert.equal(pad('zoom_out').active, false);
  assert.equal(pad('zoom_out').edit.value, 'down');
  assert.deepEqual(pad('zoom_out').chords, []);
  assert.ok(!data.conflicts.some(item => item.rows.some(id => id.startsWith('camera:pad:'))));
  const disk = await efmrHotkeys(root, '1.1.0.261');
  assert.equal(row(disk, 'camera:pad:chord').inactive, 'padOff');
  assert.equal(row(disk, 'camera:pad:rise').active, true);
  assert.deepEqual(row(disk, 'camera:pad:chord').layout.ns, ['ns_y ns_x']);
  delete info.camera.pad;
  const olderGame = await efmrHotkeys(root, '1.1.0.261', { control });
  const oldChord = row(olderGame, 'camera:pad:chord');
  assert.deepEqual([oldChord.reported, oldChord.legacyPad, oldChord.key, oldChord.edit.value], [false, true, 'l3+r3', 'x+y']);
  const older = await efmrHotkeys(root, '1.1.0.260', { control });
  assert.ok(!older.rows.some(item => item.edit?.kind === 'cameraPad'));
  assert.deepEqual(row(older, 'camera:pad:pad_toggle').layout.ps, ['ps_l3 ps_r3']);
  assert.equal(row(older, 'camera:pad:rise').fixed, 'game');
});
