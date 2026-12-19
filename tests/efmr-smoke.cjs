const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

// EFMR's module of Endfield's settings: install from the bundled package, take over from EFMI, the native features
// page and handing back to EFMI. Nothing here is ever launched.
module.exports = async ({ call, page, evaluate, waitFor, captureUI, passed, write }) => {
  const status = () => call('efmr:status');
  const overview = `document.querySelector('.settings-page[data-page="efmr"]')`;
  const nativePage = `document.querySelector('.settings-page[data-page="efmr-native"]')`;
  const efmrSwitch = `${overview}.querySelector('#settings-efmr input[role="switch"]')`;
  const efmiSwitch = `document.querySelector('.settings-page[data-page="loader-overview"] #settings-loader-switch input[role="switch"]')`;
  const label = `document.querySelector('.launch-button-direct')?.getAttribute('aria-label')`;

  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.game-settings-view .settings-module')].map(item => item.dataset.module)`),
    ['game', 'efmr', 'loader', 'eff'], 'Endfield lists EFMR, EFMI and EFF in this order');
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
  await evaluate(`document.querySelector('.launch-menu-trigger').click()`);
  await waitFor(`document.querySelector('.launch-menu-trigger').getAttribute('aria-expanded') === 'true'`, 'launch menu');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.launch-loaders [data-loader]')].map(item => item.dataset.loader)`).then(ids => ids.filter(id => id !== 'eff')), ['efmr', 'efmi']);
  assert.equal(await evaluate(`document.querySelector('.launch-loaders [data-loader="efmi"] input').checked`), false, 'EFMI is parked');
  assert.equal(await evaluate(`!!document.querySelector('[data-launch-mode="XXMI"]')`), false, 'XXMI does not start EFMR');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await waitFor(`document.querySelector('.launch-menu-trigger').getAttribute('aria-expanded') === 'false'`, 'launch menu closed');
  await captureUI('efmr-overview.png');
  passed('Switching EFMR on parks EFMI, relabels the launch and drops the XXMI option');

  // The former EFMI page id opens EFMR's native features.
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm:settings-section', { detail: { section: 'efmi-native' } }))`);
  await waitFor(`!!document.querySelector('.settings-page[data-page="efmr-native"]:not([hidden])')`, 'efmi-native opens efmr-native');
  const root = installed.paths.root;
  const details = `${nativePage}.querySelector('.efmr-runtime-status')`;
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
  for (const field of ['proportions', 'no_fade', 'radial_blur', 'lod0', 'block_log_upload']) assert.ok(options[field] !== undefined, field);
  const file = path.join(root, 'efmr-options.ini');
  const control = `${nativePage}.querySelector('[data-native-option="proportions"]')`;
  await waitFor(`${control}?.checked && !${control}.disabled`, 'character proportions default on');
  await evaluate(`${control}.click()`);
  await waitFor(`!${control}.checked && !${control}.disabled`, 'use default proportions');
  assert.match(fs.readFileSync(file, 'utf8'), /proportions=off/);
  const blockLog = `${nativePage}.querySelector('[data-native-option="block_log_upload"]')`;
  await waitFor(`${blockLog}?.checked && !${blockLog}.disabled`, 'crash log upload block default on');
  await evaluate(`${blockLog}.click()`);
  await waitFor(`!${blockLog}.checked && !${blockLog}.disabled`, 'crash log upload block toggled off');
  assert.match(fs.readFileSync(file, 'utf8'), /block_log_upload=off/);
  await evaluate(`${blockLog}.click()`);
  await waitFor(`${blockLog}.checked && !${blockLog}.disabled`, 'crash log upload block toggled back on');
  assert.match(fs.readFileSync(file, 'utf8'), /block_log_upload=on/);
  if (options.hud_key !== undefined) {
    const key = value => `${nativePage}.querySelector('[data-native-option="hud_key"] [data-value="${value}"]')`;
    await evaluate(`${key('f7')}.click()`);
    await waitFor(`${key('f7')}.getAttribute('aria-pressed') === 'true' && !${control}.disabled`, 'native HUD key selected');
    assert.match(fs.readFileSync(file, 'utf8'), /hud_key=f7/);
  }
  await evaluate(`${nativePage}.scrollIntoView({block:'start'})`);
  await captureUI('efmr-native-options.png');
  passed('EFMR native options persist in its own folder');

  const uidFile = path.join(root, 'efmr-uid.ini');
  assert.equal(fs.existsSync(uidFile), false, 'opening the page leaves UID overrides unset');
  const after = await status();
  if (after.uid) {
    const option = value => `${nativePage}.querySelector('[data-uid-field="menu"] [data-value="${value}"]')`;
    const reset = `${nativePage}.querySelector('[data-action="uid-inherit-all"]')`;
    const inherited = `${nativePage}.querySelectorAll('[data-uid-field] [data-value="inherit"][aria-pressed="true"]').length === 3 && !${reset}`;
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
      const name = `${nativePage}.querySelector('[data-name-field="card"] [data-value="hide"]')`;
      await waitFor(`${name} && !${name}.disabled`, 'nickname controls supported');
      await evaluate(`${name}.click()`);
      await waitFor(`${name}?.getAttribute('aria-pressed') === 'true' && ${reset} && !${reset}.disabled`, 'nickname saved');
      assert.equal(fs.readFileSync(namesFile, 'utf8').replace(/\r/g, ''), '[names]\nmenu=inherit\ncard=hide\n');
      await evaluate(`${reset}.click()`);
      await waitFor(`${inherited} && !${name}.disabled`, 'nickname controls restored');
    }
    passed('EFMR saves UID and nickname visibility in its own folder and restores them together');
  }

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
