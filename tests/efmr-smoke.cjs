const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

// EFMR's module of Endfield's settings: install from the bundled package, take over from EFMI, the pages of what the
// runtime reads, the keys page and handing back to EFMI. Nothing here is ever launched.
module.exports = async ({ call, page, evaluate, waitFor, captureUI, passed, write }) => {
  const status = () => call('efmr:status');
  const overview = `document.querySelector('.settings-page[data-page="efmr"]')`;
  const nativePage = `document.querySelector('.settings-page[data-page="efmr-native"]')`;
  const viewPage = `document.querySelector('.settings-page[data-page="efmr-view"]')`;
  const cameraPage = `document.querySelector('.settings-page[data-page="efmr-camera"]')`;
  const keysPage = `document.querySelector('.settings-page[data-page="efmr-hotkeys"]')`;
  const efmrSwitch = `${overview}.querySelector('#settings-efmr input[role="switch"]')`;
  const efmiSwitch = `document.querySelector('.settings-page[data-page="loader-overview"] #settings-loader-switch input[role="switch"]')`;
  const label = `document.querySelector('.launch-button-direct')?.getAttribute('aria-label')`;

  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.settings-nav-group:first-child .settings-module')].map(item => item.dataset.module)`),
    ['game', 'picture', 'efmr', 'loader', 'eff'], 'Endfield lists EFMR, EFMI and EFF in this order');
  const head = id => `document.querySelector('.settings-module[data-module="${id}"] .settings-module-head')`;
  const pages = id => `document.querySelector('.settings-module[data-module="${id}"] .settings-categories')`;
  assert.deepEqual(await evaluate(`[${head('loader')}.dataset.loaderState, ${pages('loader')}.hidden, ${head('efmr')}.dataset.loaderState, ${pages('efmr')}.hidden]`),
    ['enabled', false, 'disabled', true], 'the loader in use is open in the navigation, the other one folded');
  await evaluate(`${head('efmr')}.click()`);
  await waitFor(`!${pages('efmr')}.hidden && ${head('efmr')}.getAttribute('aria-expanded') === 'true'`, 'a folded loader opens');
  await page('efmr');
  const before = await status();
  assert.equal(before.current, false, 'EFMI is the current loader here');
  if (!before.installed) {
    await waitFor(`!!${overview}.querySelector('[data-action="install"]') && !${overview}.querySelector('[data-action="install"]').disabled`, 'EFMR offers to install');
    assert.equal(await evaluate(`${efmrSwitch}.disabled`), true, 'an uninstalled EFMR cannot be switched on');
    await evaluate(`${overview}.querySelector('[data-action="install"]').click()`);
  }
  const installed = await (async () => {
    await waitFor(`!${overview}.querySelector('[data-action="install"]') && !!${overview}.querySelector('[data-component="efmr"] [data-channel="native"] .version-build')`, 'EFMR installed with its build');
    return status();
  })();
  assert.equal(installed.installed, true);
  for (const name of ['efmr.dll', 'EFMRLoader.exe', 'd3dx.ini']) assert.ok(fs.existsSync(path.join(installed.paths.root, name)), name);
  assert.ok(fs.existsSync(installed.paths.mods), 'the Mods folder exists');
  assert.equal(await evaluate(`${overview}.querySelector('[data-component="efmr"] .version-build').textContent`), installed.build);
  assert.equal(await evaluate(`${overview}.querySelector('[data-component="efmr"] .version-number').textContent`), installed.version);
  assert.equal(await evaluate(`${overview}.querySelectorAll('#settings-efmr .settings-check').length`), installed.checks.length, 'every check is listed');
  assert.deepEqual(await evaluate(`[...${overview}.querySelectorAll('#settings-efmr-paths input.system-path')].map(item => item.value)`),
    [installed.paths.root, installed.paths.mods]);
  passed('EFMR installs from its bundled package and shows its version, build, checks and folders');

  // Switching EFMR on parks EFMI; the launch button and both switches follow.
  await waitFor(`!${efmrSwitch}.disabled && !${efmrSwitch}.checked`, 'EFMR can be switched on');
  await evaluate(`${efmrSwitch}.click()`);
  await waitFor(`${efmrSwitch}.checked && ${label} === 'EFMR 启动'`, 'EFMR takes over the launch');
  assert.equal((await status()).current, true);
  await waitFor(`${head('efmr')}.dataset.loaderState === 'enabled' && ${head('loader')}.dataset.loaderState === 'disabled' && ${pages('loader')}.hidden`, 'the navigation follows the loader in use');
  await evaluate(`document.querySelector('.launch-menu-trigger').click()`);
  await waitFor(`document.querySelector('.launch-menu-trigger').getAttribute('aria-expanded') === 'true'`, 'launch menu');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.launch-loaders [data-loader]')].map(item => item.dataset.loader)`).then(ids => ids.filter(id => id !== 'eff')), ['efmr', 'efmi']);
  assert.equal(await evaluate(`document.querySelector('.launch-loaders [data-loader="efmi"] input').checked`), false, 'EFMI is parked');
  assert.equal(await evaluate(`!!document.querySelector('[data-launch-mode="XXMI"]')`), false, 'XXMI does not start EFMR');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await waitFor(`document.querySelector('.launch-menu-trigger').getAttribute('aria-expanded') === 'false'`, 'launch menu closed');
  await captureUI('efmr-overview.png');
  passed('Switching EFMR on parks EFMI, relabels the launch and drops the XXMI option');

  const root = installed.paths.root;
  const details = `${overview}.querySelector('.efmr-runtime-status')`;
  await waitFor(`!!${details}`, 'native runtime record');
  const logFile = path.join(root, 'efmr.log');
  write(logFile, 'EFMR ready 0.1.0.90 2cbd8fc161c2\nUID controls requested=7 hidden=7\n' +
    'UID scripts verified=1 unrecognised=0\nscripts=7553 nativeEntries=26 fallbackPacks=0\nUID controls active confirmed=1\n');
  await evaluate(`${details}.querySelector('summary').click()`);
  await waitFor(`${details}.textContent.includes('2cbd8fc161c2') && ${details}.textContent.includes('26 个原生入口')`, 'last loaded runtime and entry count');
  write(logFile, 'EFMR ready 0.1.0.109 7fd445eff015\nUID controls requested=7 hidden=7\n' +
    'UID scripts verified=1 unrecognised=0\nscripts=7553 nativeEntries=26 fallbackPacks=0\n' +
    'UID controls active confirmed=1 seen=7 hiddenReadback=7 restored=0\n');
  await evaluate(`${details}.querySelector('button').click()`);
  await waitFor(`${details}.textContent.includes('已核实隐藏设置') && ${details}.textContent.includes('7fd445eff015')`, 'UID readback on explicit refresh');
  await evaluate(`${details}.scrollIntoView({block:"center"})`);
  await captureUI('efmr-native-runtime.png');
  await evaluate(`${details}.querySelector('summary').click()`);
  passed('The EFMR runtime inspector distinguishes installed and last loaded builds and refreshes UID history');

  const options = (await status()).options;
  const file = path.join(root, 'efmr-options.ini');
  const blockLog = `${overview}.querySelector('[data-native-option="block_log_upload"]')`;
  await waitFor(`${blockLog}?.checked && !${blockLog}.disabled`, 'crash log upload block default on');
  await evaluate(`${blockLog}.click()`);
  await waitFor(`!${blockLog}.checked && !${blockLog}.disabled`, 'crash log upload block toggled off');
  assert.match(fs.readFileSync(file, 'utf8'), /block_log_upload=off/);
  await evaluate(`${blockLog}.click()`);
  await waitFor(`${blockLog}.checked && !${blockLog}.disabled`, 'crash log upload block toggled back on');
  assert.match(fs.readFileSync(file, 'utf8'), /block_log_upload=on/);
  for (const field of ['proportions', 'no_fade', 'radial_blur', 'lod0', 'block_log_upload']) assert.ok(options[field] !== undefined, field);
  // The former EFMI page id opens what EFMR does with Mods.
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm:settings-section', { detail: { section: 'efmi-native' } }))`);
  await waitFor(`!!document.querySelector('.settings-page[data-page="efmr-native"]:not([hidden])')`, 'efmi-native opens efmr-native');
  assert.equal(await evaluate(`${nativePage}.querySelectorAll('[data-shortcut-action], .kbd-key').length`), 0, 'keys are only on the keys page');
  const control = `${nativePage}.querySelector('[data-native-option="proportions"]')`;
  await waitFor(`${control}?.checked && !${control}.disabled`, 'character proportions default on');
  await evaluate(`${control}.click()`);
  await waitFor(`!${control}.checked && !${control}.disabled`, 'use default proportions');
  assert.match(fs.readFileSync(file, 'utf8'), /proportions=off/);
  const choice = (field, value, from = nativePage) => `${from}.querySelector('[data-native-option="${field}"] [data-value="${value}"]')`;
  const shortcut = (container, action) => `${container}.querySelector('[data-shortcut-action="${action}"]')`;
  async function recordShortcut(container, code, ctrlKey = false) {
    const input = `${container}.querySelector('input')`;
    const submit = shortcut(container, 'save');
    await evaluate(`${shortcut(container, 'change')}.click()`);
    await waitFor(`!!${input} && ${submit}.disabled`, 'shortcut recorder opened');
    await evaluate(`${input}.dispatchEvent(new KeyboardEvent('keydown', { code: "${code}", ctrlKey: ${ctrlKey}, bubbles: true }))`);
    await waitFor(`!${submit}.disabled`, 'recorded shortcut is valid');
    await evaluate(`${submit}.click()`);
    await waitFor(`${shortcut(container, 'change')}?.disabled === false`, 'shortcut saved');
  }
  await waitFor(`${choice('texture_max_size', 'off')}?.getAttribute('aria-pressed') === 'true'`, 'texture size limit defaults to none');
  await evaluate(`${choice('texture_max_size', '2048')}.click()`);
  await waitFor(`${choice('texture_max_size', '2048')}.getAttribute('aria-pressed') === 'true' && !${control}.disabled`, 'texture size limit selected');
  assert.match(fs.readFileSync(file, 'utf8'), /texture_max_size=2048/);
  await evaluate(`${nativePage}.scrollIntoView({block:'start'})`);
  await captureUI('efmr-native-options.png');

  await page('efmr-view');
  await waitFor(`!!${viewPage}.querySelector('[data-native-option="radial_blur"]')`, 'screen effects page');
  // The bundled runtime reads the squad outline: its colour and width show once it is on, and each change is written.
  assert.equal(options.outline, 'off', 'the bundled runtime offers the squad outline, off by default');
  const outline = field => `${viewPage}.querySelector('[data-native-option="${field}"]')`;
  const typeInto = (input, value) => evaluate(`(() => { const input = ${input}; input.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, ${JSON.stringify(value)}); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  const enter = input => evaluate(`${input}.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
  await waitFor(`${outline('outline')} && !${outline('outline')}.checked && !${outline('outline_color')}`, 'outline off with its details folded');
  await evaluate(`${outline('outline')}.click()`);
  await waitFor(`${outline('outline')}.checked && !${outline('outline')}.disabled && !!${outline('outline_color')} && !!${outline('outline_width')}`, 'outline on with its details');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\noutline=on\r\n/);
  const hex = `${outline('outline_color')}.querySelector('.accent-hex')`;
  await typeInto(hex, 'FF8800');
  await enter(hex);
  await waitFor(`${hex}.value === 'FF8800' && !${outline('outline')}.disabled && ${outline('outline_color')}.querySelector('input[type=color]').value === '#ff8800'`, 'outline colour saved');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\noutline_color=FF8800\r\n/);
  const width = `${outline('outline_width')}.querySelector('.settings-range-number')`;
  await typeInto(width, '0.12');
  await enter(width);
  await waitFor(`${outline('outline_width')}.querySelector('input[type=range]').value === '0.12' && !${outline('outline')}.disabled`, 'outline width saved');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\noutline_width=0\.12\r\n/);
  passed('The squad outline switch, colour and width write efmr-options.ini');
  const slots = `${viewPage}.querySelector('[data-outline-slots]')`;
  if (options.outline_color_1 !== undefined) {
    assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /outline_(?:color|width)_[1-4]=/);
    await evaluate(`${slots}.querySelector('summary').click()`);
    const slot = i => `${slots}.querySelector('[data-value="${i}"]')`;
    const slotColor = i => `${outline('outline_color_' + i)}.querySelector('.accent-hex')`;
    const slotWidth = i => `${outline('outline_width_' + i)}.querySelector('.settings-range-number')`;
    await waitFor(`${slots}.open && ${slotColor(1)}.disabled && ${slotColor(1)}.value === 'FF8800' && ${slotWidth(1)}.value === '0.12'`, 'first slot follows both global settings');
    await evaluate(`${choice('outline_color_1', 'custom', viewPage)}.click()`);
    await waitFor(`!${slotColor(1)}.disabled`, 'first slot colour unlocked');
    await typeInto(slotColor(1), '1976AB');
    await enter(slotColor(1));
    await waitFor(`${outline('outline_color_1')}.querySelector('input[type=color]').value === '#1976ab' && !${slot(4)}.disabled`, 'first slot colour saved');
    await evaluate(`${slot(4)}.click()`);
    await waitFor(`!!${outline('outline_width_4')} && ${slotColor(4)}.disabled`, 'fourth slot still inherits');
    await evaluate(`${choice('outline_width_4', 'custom', viewPage)}.click()`);
    await waitFor(`!${slotWidth(4)}.disabled`, 'fourth slot width unlocked');
    await typeInto(slotWidth(4), '0.125');
    await enter(slotWidth(4));
    await waitFor(`!${slotWidth(4)}.disabled && ${slotWidth(4)}.value === '0.125'`, 'fourth slot width saved');
    const styled = (await status()).options;
    assert.deepEqual([styled.outline_color_1, styled.outline_width_1, styled.outline_color_4, styled.outline_width_4],
      ['1976AB', 'inherit', 'inherit', '0.125']);
    await evaluate(`${choice('outline_width_4', 'inherit', viewPage)}.click()`);
    await waitFor(`${slotWidth(4)}.disabled && ${slotWidth(4)}.value === '0.12' && !${slot(1)}.disabled`, 'fourth slot inherits the global width again');
    await evaluate(`${slots}.querySelector('summary').click()`);
    passed('EFMR squad outline colour and width can follow global settings independently in each position');
  } else assert.equal(await evaluate(`!!${slots}`), false);

  // Rain and wetness are one layer of water on the characters, snow another. Each choice writes every channel it needs at once.
  const layer = id => `${viewPage}.querySelector('[data-squad-weather="${id}"]')`;
  const look = (id, mode) => `${layer(id)}.querySelector('[data-value="${mode}"]')`;
  const weather = async () => {
    const { squad_rain: rain, squad_wet: wet, squad_wet_global: soaked, squad_snow: snow } = (await status()).options;
    return [rain, wet, soaked, snow];
  };
  const pick = async (id, mode, slider) => {
    await evaluate(`${look(id, mode)}.click()`);
    await waitFor(`${look(id, mode)}.getAttribute('aria-pressed') === 'true' && !${look(id, mode)}.disabled && !!${layer(id + '-strength')} === ${slider}`, `${id} ${mode}`);
  };
  assert.equal(await evaluate(`${viewPage}.querySelectorAll('[data-native-option^="squad_"]').length`), 0);
  await waitFor(`${look('water', 'game')}?.getAttribute('aria-pressed') === 'true' && ${look('snow', 'game')}.getAttribute('aria-pressed') === 'true'`, 'squad weather follows the game');
  await pick('water', 'running', true);
  assert.deepEqual(await weather(), ['1', 'off', 'off', 'off']);
  const strength = `${layer('water-strength')}.querySelector('.settings-range-number')`;
  await typeInto(strength, '0.25');
  await enter(strength);
  await waitFor(`${layer('water-strength')}.querySelector('input[type=range]').value === '0.25' && !${look('water', 'still')}.disabled`, 'water strength saved');
  await pick('water', 'still', true);
  assert.deepEqual(await weather(), ['0', 'off', '0.25', 'off'], 'still drops keep the strength and hold the rain');
  await pick('snow', 'snow', true);
  // Every control of the section ends on the same edge, with and without a strength beside it.
  const edges = await evaluate(`Array.from(document.querySelectorAll('#settings-efmr-native-weather .system-row-control'), el => Math.round(el.querySelector('.segmented, .settings-range-number').getBoundingClientRect().right))`);
  assert.equal(edges.length, 4);
  assert.equal(new Set(edges).size, 1, 'weather controls line up: ' + edges);
  await evaluate(`${layer('water')}.scrollIntoView({block:'center'})`);
  await captureUI('efmr-native-outline-weather.png');
  await pick('water', 'dry', false);
  await pick('snow', 'none', false);
  assert.deepEqual(await weather(), ['0', '0', '0', '0']);
  await pick('water', 'game', false);
  assert.deepEqual(await weather(), ['off', 'off', 'off', '0']);
  passed('Squad weather offers water and snow, and each look sets the channels behind it');
  passed('EFMR native options persist in its own folder');

  const uidFile = path.join(root, 'efmr-uid.ini');
  assert.equal(fs.existsSync(uidFile), false, 'opening the page leaves UID overrides unset');
  const after = await status();
  if (after.uid) {
    const option = value => `${viewPage}.querySelector('[data-uid-field="menu"] [data-value="${value}"]')`;
    const reset = `${viewPage}.querySelector('[data-action="uid-inherit-all"]')`;
    const inherited = `${viewPage}.querySelectorAll('[data-uid-field] [data-value="inherit"][aria-pressed="true"]').length === 3 && !${reset}`;
    await waitFor(`${inherited} && !${option('hide')}.disabled`, 'three independent UID defaults');
    await evaluate(`${option('hide')}.click()`);
    await waitFor(`${option('hide')}?.getAttribute('aria-pressed') === 'true' && ${reset} && !${reset}.disabled`, 'menu UID saved');
    assert.equal(fs.readFileSync(uidFile, 'utf8').replace(/\r/g, ''), '[uid]\nwatermark=inherit\nmenu=hide\ncard=inherit\n');
    await captureUI('efmr-native-uid.png');
    await evaluate(`${reset}.click()`);
    await waitFor(`${inherited} && !${option('hide')}.disabled`, 'all UID fields returned to the old rules');
    assert.equal(fs.readFileSync(uidFile, 'utf8').replace(/\r/g, ''), '[uid]\nwatermark=inherit\nmenu=inherit\ncard=inherit\n');
    if (after.names) {
      const namesFile = path.join(root, 'efmr-names.ini');
      const name = `${viewPage}.querySelector('[data-name-field="card"] [data-value="hide"]')`;
      await waitFor(`${name} && !${name}.disabled`, 'nickname controls supported');
      await evaluate(`${name}.click()`);
      await waitFor(`${name}?.getAttribute('aria-pressed') === 'true' && ${reset} && !${reset}.disabled`, 'nickname saved');
      assert.equal(fs.readFileSync(namesFile, 'utf8').replace(/\r/g, ''), '[names]\nmenu=inherit\ncard=hide\n');
      await evaluate(`${reset}.click()`);
      await waitFor(`${inherited} && !${name}.disabled`, 'nickname controls restored');
    }
    passed('EFMR saves UID and nickname visibility in its own folder and restores them together');
  }

  const cameraFile = path.join(root, 'efmr-camera.ini');
  assert.equal(fs.existsSync(cameraFile), false, 'opening the page leaves the free camera off');
  await page('efmr-camera');
  const camera = field => `${cameraPage}.querySelector('[data-camera-option="${field}"]')`;
  await waitFor(`${camera('enabled')} && !${camera('enabled')}.checked && ${camera('follow')}.disabled`, 'free camera off without its file');
  await evaluate(`${camera('enabled')}.click()`);
  await waitFor(`${camera('enabled')}.checked && !${camera('follow')}.disabled`, 'free camera turned on');
  assert.match(fs.readFileSync(cameraFile, 'utf8'), /enabled=on\r\ntoggle=f7\r\n/);
  await evaluate(`${camera('follow')}.click()`);
  await waitFor(`${camera('follow')}.checked && !${camera('follow')}.disabled`, 'free camera follows the character');
  assert.match(fs.readFileSync(cameraFile, 'utf8'), /follow=on/);
  await evaluate(`${camera('enabled')}.scrollIntoView({block:'center'})`);
  await captureUI('efmr-native-camera.png');
  // The bundled runtime reads the depth of field and keyframes, so both groups show and write their switch.
  const features = (await status()).camera.features;
  assert.equal(await evaluate(`${cameraPage}.querySelectorAll('[data-shortcut-action], .kbd-key, [data-camera-pad]').length`), 0, 'the camera page links to its keys instead of repeating them');
  assert.ok(features?.dof && features?.path, 'the bundled runtime offers depth of field and keyframes');
  for (const [field, row] of [['dof', 'dof_focus'], ['path', 'path_loop']]) {
    await waitFor(`${camera(field)} && !${camera(field)}.checked && !${camera(field)}.disabled && !${camera(row)}`, `${field} off by default`);
    await evaluate(`${camera(field)}.click()`);
    await waitFor(`${camera(field)}.checked && !${camera(field)}.disabled && !!${camera(row)}`, `${field} switched on`);
    assert.match(fs.readFileSync(cameraFile, 'utf8'), new RegExp(`\\r\\n${field}=on\\r\\n`));
  }
  if (features?.dolly) {
    const mode = value => `${camera('path_mode')}.querySelector('[data-value="${value}"]')`;
    const number = key => `${camera(key)}.querySelector('.settings-range-number')`;
    assert.equal(await evaluate(`${mode('normal')}.getAttribute('aria-pressed')`), 'true');
    assert.doesNotMatch(fs.readFileSync(cameraFile, 'utf8'), /path_(mode|subject_distance|target_fov)=/);
    await evaluate(`${mode('dolly_zoom')}.click()`);
    await waitFor(`!!${camera('path_target_fov')} && ${number('path_target_fov')}.value === '35' && !${camera('path')}.disabled`, 'Dolly Zoom controls open');
    for (const [field, value] of [['path_subject_distance', '8.5'], ['path_target_fov', '45']]) {
      await typeInto(number(field), value);
      await enter(number(field));
      await waitFor(`!${camera('path')}.disabled && ${number(field)}.value === '${value}'`, field + ' saved');
    }
    const shot = (await status()).camera;
    assert.deepEqual([shot.path_mode, shot.path_subject_distance, shot.path_target_fov], ['dolly_zoom', 8.5, 45]);
    await evaluate(`${camera('path_mode')}.scrollIntoView({block:'center'})`);
    await captureUI('efmr-native-dolly-zoom.png');
    await evaluate(`${cameraPage}.querySelector('[data-path-reset]').click()`);
    await waitFor(`${mode('normal')}.getAttribute('aria-pressed') === 'true' && !${camera('path_target_fov')} && !${camera('path')}.disabled`, 'normal playback restored');
    const reset = (await status()).camera;
    assert.deepEqual([reset.path, reset.path_mode, reset.path_subject_distance, reset.path_target_fov], ['on', 'normal', 5, 35]);
    passed('EFMR Dolly Zoom saves both camera parameters and resets without turning off keyframes');
  } else assert.equal(await evaluate(`!!${camera('path_mode')}`), false);
  await evaluate(`${camera('dof')}.scrollIntoView({block:'start'})`);
  await captureUI('efmr-native-camera-dof-path.png');
  passed('The free camera settings create and edit efmr-camera.ini');

  // The keys page lists the runtime's shortcuts, the free camera and the Mods' keys, and is the only one that edits them.
  await evaluate(`${cameraPage}.querySelector('[data-action="open-keys"]').click()`);
  const filter = value => `${keysPage}.querySelector('[data-efmr-keys-filter] [data-value="${value}"]')`;
  await waitFor(`${keysPage} && !${keysPage}.hidden && ${filter('camera')}?.getAttribute('aria-pressed') === 'true'`, 'the camera page opens its own keys');
  await evaluate(`${filter('all')}.click()`);
  const keySection = id => `${keysPage}.querySelector('#settings-efmr-keys-${id}')`;
  await waitFor(`!!${keySection('framework')} && !!${keySection('camera')} && !!${keySection('mods')}`, 'runtime, free camera and Mod keys listed');
  assert.equal(await evaluate(`${keysPage}.querySelector('[data-hotkey="framework:reload"]').textContent`), 'F10');
  const key = (field, value) => `${keysPage}.querySelector('[data-efmr-key="${field}"] [data-value="${value}"]')`;
  await waitFor(`${key('mods_key', 'f11')}?.getAttribute('aria-pressed') === 'true' && !${key('hud_key', 'f7')}.disabled`, 'hide-all-Mods key defaults to F11');
  await evaluate(`${key('hud_key', 'f7')}.click()`);
  await waitFor(`${key('hud_key', 'f7')}.getAttribute('aria-pressed') === 'true' && ${key('mods_key', 'f7')}.disabled && !${key('mods_key', 'f9')}.disabled`, 'HUD key selected and skipped by the hide-all-Mods key');
  assert.match(fs.readFileSync(file, 'utf8'), /hud_key=f7/);
  await evaluate(`${key('mods_key', 'f9')}.click()`);
  await waitFor(`${key('mods_key', 'f9')}.getAttribute('aria-pressed') === 'true' && !${key('mods_key', 'f8')}.disabled`, 'hide-all-Mods key selected');
  assert.match(fs.readFileSync(file, 'utf8'), /mods_key=f9/);
  const menuOnly = `${keysPage}.querySelector('[data-efmr-key="menu_only"]')`;
  await waitFor(`${menuOnly} && !${menuOnly}.checked && !${menuOnly}.disabled`, 'menu-only control defaults off');
  await evaluate(`${menuOnly}.click()`);
  await waitFor(`${menuOnly}.checked && !${menuOnly}.disabled`, 'menu-only control switched on');
  assert.match(fs.readFileSync(file, 'utf8'), /menu_only=on/);
  if (options.capture_key !== undefined) {
    assert.equal(options.capture_key, 'ctrl f8');
    await recordShortcut(`${keysPage}.querySelector('[data-efmr-key="capture_key"]')`, 'NumpadAdd', true);
    assert.equal((await status()).options.capture_key, 'ctrl add');
  }
  if (options.reload_key !== undefined) {
    const reload = `${keysPage}.querySelector('[data-efmr-key="reload_key"]')`;
    assert.equal(await evaluate(`${keysPage}.querySelector('[data-hotkey="framework:capture"]').textContent`), 'Ctrl + Num +');
    await recordShortcut(reload, 'KeyR');
    assert.equal((await status()).options.reload_key, 'r');
    await evaluate(`${shortcut(reload, 'restore')}.click()`);
    await waitFor(`${reload}.querySelector('kbd')?.textContent === 'F10' && !${shortcut(reload, 'change')}.disabled`, 'reload key restored');
    assert.equal((await status()).options.reload_key, 'f10');
    passed('EFMR records Ctrl with a keypad operator and restores a custom reload key');
  }
  assert.equal(await evaluate(`${keysPage}.querySelector('[data-hotkey="camera:forward"]').textContent`), 'W');
  const padControl = (container, field, selector) => `${container}.querySelector('[data-camera-pad="${field}"] ${selector}')`;
  const selectPad = (selector, value) => evaluate(`(() => {
    const input = ${selector};
    input.value = ${JSON.stringify(value)};
    input.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  if (features?.pad) {
    const stick = (field, value) => padControl(keysPage, field, `[data-value="${value}"]`);
    const rise = padControl(keysPage, 'pad_rise', 'select');
    const sink = padControl(keysPage, 'pad_sink', 'select');
    const chord = padControl(keysPage, 'pad_chord', '[data-pad-index="0"]');
    assert.doesNotMatch(fs.readFileSync(cameraFile, 'utf8'), /pad_(?!toggle)/);
    await waitFor(`${chord}?.value === 'l3' && !${chord}.disabled`, 'free camera gamepad controls');
    assert.equal(await evaluate(`${chord}.querySelector('option[value="r3"]').disabled`), true);
    await selectPad(chord, 'a');
    await waitFor(`${chord}.value === 'a' && !${chord}.disabled`, 'custom gamepad chord saved');
    const padSwitch = `${keysPage}.querySelector('[data-efmr-key="pad_toggle"]')`;
    await evaluate(`${padSwitch}.click()`);
    await waitFor(`!${padSwitch}.checked && !${padSwitch}.disabled && ${chord}.value === 'a'`, 'disabled switch remembers the chord');
    assert.equal((await status()).camera.pad_chord, 'a+r3');
    await evaluate(`${stick('pad_move', 'right')}.click()`);
    await waitFor(`${stick('pad_turn', 'left')}.getAttribute('aria-pressed') === 'true' && !${rise}.disabled`, 'sticks exchanged together');
    await selectPad(rise, 'lt');
    await waitFor(`${rise}.value === 'lt' && ${sink}.value === 'rt' && !${rise}.disabled`, 'trigger actions exchanged together');
    const saved = (await status()).camera;
    assert.deepEqual([saved.pad_move, saved.pad_turn, saved.pad_rise, saved.pad_sink], ['right', 'left', 'lt', 'rt']);
    await evaluate(`${keysPage}.querySelector('[data-pad-reset]').click()`);
    await waitFor(`${chord}.value === 'l3' && ${rise}.value === 'rt' && !${rise}.disabled && !${keysPage}.querySelector('[data-pad-reset]')`, 'gamepad defaults restored');
    const restored = (await status()).camera;
    assert.deepEqual([restored.pad_move, restored.pad_turn, restored.pad_chord, restored.pad_toggle], ['left', 'right', 'l3+r3', 'off']);
    passed('The EFMR camera gamepad switch preserves its chord and the keys page swaps and resets bindings');
  }
  const hudChoice = value => `${keysPage}.querySelector('[data-efmr-key="hud_key"] [data-value="${value}"]')`;
  await waitFor(`${hudChoice('f7')}?.getAttribute('aria-pressed') === 'true' && ${hudChoice('f9')}.disabled`, 'the HUD key still shows its value and skips the mods key');
  // F6 is also the free camera's default hold key: the HUD shortcut takes it and the page says so.
  await evaluate(`${hudChoice('f6')}.click()`);
  await waitFor(`${hudChoice('f6')}?.getAttribute('aria-pressed') === 'true' && !${hudChoice('f6')}.disabled && !!${keySection('conflicts')}`, 'HUD key moved to F6 with the hold key conflict shown');
  assert.match(fs.readFileSync(file, 'utf8'), /\r\nhud_key=f6\r\n/);
  assert.equal((await status()).options.hud_key, 'f6');
  await evaluate(`${keySection('conflicts')}.scrollIntoView({block:'start'})`);
  await captureUI('efmr-hotkeys.png');
  passed('The EFMR keys page lists every source, shows conflicts and writes efmr-options.ini');

  // Switching EFMI back on parks EFMR again.
  await page('loader-overview');
  await waitFor(`!!${efmiSwitch} && !${efmiSwitch}.checked && !${efmiSwitch}.disabled`, 'EFMI is parked on its page');
  await evaluate(`${efmiSwitch}.click()`);
  await waitFor(`${efmiSwitch}.checked && ${label} === 'DX11 启动'`, 'EFMI takes the launch back');
  assert.equal((await status()).current, false);
  await page('efmr');
  await waitFor(`!${efmrSwitch}.checked`, 'EFMR shows it is parked');
  passed('EFMR and EFMI take turns as the current loader');
};
