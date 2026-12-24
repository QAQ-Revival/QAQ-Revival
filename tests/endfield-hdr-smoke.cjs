const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { installImporter, loaderRequest } = require('./importer-fixture.cjs');
module.exports = async ({ evaluate, waitFor, captureUI, window, root, handlers, passed, hdrPreferences, launchRequests }) => {
  const call = (channel, ...args) => handlers.get(channel)({ sender: window.webContents }, ...args);
  const gamePath = path.join(root, 'hdr-game/Endfield.exe'), modFolderPath = installImporter(path.join(root, 'hdr/EFMI'), 'EFMI');
  fs.mkdirSync(path.dirname(gamePath), { recursive: true });
  fs.writeFileSync(gamePath, 'Synthetic game');
  // The DLLs a start loads into the game ahead of the runtime.
  const loadedFirst = async () => {
    const result = await call('launch-game', { gameId: 'endfield', launchMode: 'DIRECT' });
    assert.equal(result.success, true, result.error);
    return loaderRequest(launchRequests.at(-1)).before;
  };
  const updated = await call('game:update', { gameId: 'endfield', updates: { modFolderPath, gamePath } });
  assert.equal(updated.success, true, JSON.stringify(updated));
  await call('game:switch', 'endfield');
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters' } }))`);
  await evaluate(`document.querySelector('.topbar-game-settings').click()`);
  await waitFor(`!!document.querySelector('[data-section="endfield-hdr"]')`, 'Endfield HDR navigation');
  await evaluate(`document.querySelector('[data-section="endfield-hdr"]').click()`);
  const auto = `document.querySelector('[aria-label="Windows Auto HDR"]')`;
  const native = `document.querySelector('[aria-label="RenoDX HDR（EFMI DX11）"]')`;
  const vulkan = `document.querySelector('[aria-label="EFMR 原生 HDR"]')`;
  await waitFor(`!!${auto} && !${auto}.disabled && !${native}.disabled`, 'HDR controls ready');
  const efmrInstalled = (await call('efmr:status')).installed;
  if (!efmrInstalled) assert.equal(await evaluate(`${vulkan}.disabled && ${vulkan}.closest('.system-row').textContent.includes('需要先安装 EFMR')`), true, 'EFMR native HDR needs EFMR installed');
  assert.equal(await evaluate(`!!document.querySelector('#settings-endfield-hdr-vulkan')`), false);
  assert.equal(await evaluate(`${auto}.checked`), true);
  assert.equal(hdrPreferences.has(gamePath), false, 'opening the page does not write the registry');
  await captureUI('endfield-hdr-auto.png');
  await evaluate(`${native}.click()`);
  await waitFor(`${native}.checked && !${native}.disabled && !${auto}.checked`, 'native HDR excludes Auto HDR');
  assert.match(hdrPreferences.get(gamePath), /AutoHDREnable=2096;/);
  const nativeState = await call('endfield:hdr-status');
  assert.equal(nativeState.installed, true);
  assert.ok(fs.existsSync(path.join(nativeState.paths.root, 'renodx-endfield.addon64')));
  assert.deepEqual(await loadedFirst(), [path.join(nativeState.paths.root, 'dxgi.dll')], 'RenoDX comes along ahead of EFMI');
  await captureUI('endfield-hdr-native.png');
  await evaluate(`${auto}.click()`);
  await waitFor(`${auto}.checked && !${auto}.disabled && !${native}.checked`, 'Auto HDR removes managed native injection');
  assert.deepEqual(await loadedFirst(), []);
  assert.match(hdrPreferences.get(gamePath), /AutoHDREnable=2097;/);
  await evaluate(`${auto}.click()`);
  await waitFor(`!${auto}.checked && !${auto}.disabled && !${native}.checked`, 'both HDR modes off');
  assert.equal((await call('endfield:hdr-status')).mode, 'off');
  assert.deepEqual(fs.readdirSync(path.dirname(gamePath)), ['Endfield.exe']);
  await captureUI('endfield-hdr-off.png');
  passed('Endfield HDR switches exclusively, a start loads RenoDX ahead of EFMI only while it is on, and the game directory stays clean');

  // EFMR's own HDR output: available once EFMR is installed, saved in EFMR's folder, and said to be idle while EFMI
  // is the current loader.
  if (!efmrInstalled) assert.equal((await call('efmr:install')).installed, true);
  await waitFor(`!${vulkan}.disabled`, 'EFMR native HDR available after installing EFMR');
  await evaluate(`${vulkan}.click()`);
  await waitFor(`${vulkan}.checked && !${vulkan}.disabled && !!document.querySelector('#settings-endfield-hdr-vulkan')`, 'EFMR native HDR on with its tuning');
  const efmrRoot = (await call('efmr:status')).paths.root;
  assert.match(fs.readFileSync(path.join(efmrRoot, 'efmr-hdr.ini'), 'utf8'), /enabled=on/);
  const { game } = await call('game:get-settings', 'endfield');
  const idle = `${vulkan}.closest('.system-row').textContent.includes('当前加载器是 EFMI')`;
  assert.equal(await evaluate(idle), game.primaryLoader === 'efmi', 'the EFMR HDR row says when EFMI is the current loader');
  await captureUI('endfield-hdr-efmr.png');
  await evaluate(`${vulkan}.click()`);
  await waitFor(`!${vulkan}.checked && !${vulkan}.disabled`, 'EFMR native HDR off');
  assert.match(fs.readFileSync(path.join(efmrRoot, 'efmr-hdr.ini'), 'utf8'), /enabled=off/);
  passed('EFMR native HDR is offered once EFMR is installed and is saved in its own folder');
};
