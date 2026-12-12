const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, runtimeRequire, handlers, root, evaluate, waitFor, captureUI, window, press, passed, launchRequests }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const xxmi = path.join(root, 'managed-XXMI');
  const loader = path.join(xxmi, 'Resources/Bin/XXMI Launcher.exe');
  const mods = path.join(xxmi, 'WWMI/Mods');
  fs.mkdirSync(path.dirname(loader), { recursive: true });
  // A real PE version resource is needed, but this copy is never launched.
  fs.copyFileSync(process.execPath, loader);
  fs.mkdirSync(mods, { recursive: true });
  const runtimeBundle = path.join(path.dirname(process.execPath), 'local-components/xxmi-runtime/d3d11.dll');
  fs.copyFileSync(runtimeBundle, path.join(path.dirname(mods), 'd3d11.dll'));
  fs.writeFileSync(path.join(path.dirname(mods), 'd3dx.ini'), '[Constants]\n');
  const officialDll = path.join(xxmi, 'Resources/Packages/XXMI/d3d11.dll');
  fs.mkdirSync(path.dirname(officialDll), { recursive: true });
  fs.writeFileSync(officialDll, 'Synthetic official runtime, never executed');
  fs.writeFileSync(path.join(path.dirname(officialDll), 'Manifest.json'), JSON.stringify({ version: '1.2.2' }));
  fs.writeFileSync(path.join(xxmi, 'XXMI Launcher Config.json'), JSON.stringify({ Importers: { WWMI: { Importer: { importer_folder: path.dirname(mods) } } } }));
  // Hold the local worker reply until the first paint, independent of machine speed.
  const originalStatus = handlers.get('xxmi:status');
  let showVersions;
  const versions = new Promise(resolve => { showVersions = resolve; });
  electron.ipcMain.removeHandler('xxmi:status');
  electron.ipcMain.handle('xxmi:status', async (_, gameId) => gameId === 'wuthering-waves' ? versions : originalStatus(_, gameId));
  assert.equal((await call('game:update', { gameId: 'wuthering-waves', updates: { modLoaderPath: loader, modFolderPath: mods } })).success, true);
  const state = await originalStatus({}, 'wuthering-waves');
  assert.equal(state.success, true, JSON.stringify(state));
  assert.equal(state.root, xxmi);
  assert.equal(state.components.length, 3);
  assert.deepEqual(state.components.map(item => item.id), ['Launcher', 'XXMI', 'WWMI']);
  assert.equal(state.components[0].id, 'Launcher');
  assert.ok(state.components[0].installed);
  assert.equal(state.fork.ready, true);
  assert.equal(state.fork.approval, false);
  assert.equal(state.fork.components.length, 2);
  assert.equal(state.fork.components[0].local.kind, 'fork');
  assert.equal((await call('xxmi:status', 'arknights')).success, false);
  const page = async id => { await waitFor(`!!document.querySelector('[data-section="${id}"]')`, 'settings page link ' + id); await evaluate(`document.querySelector('[data-section="${id}"]').click()`); await waitFor(`!!document.querySelector('.settings-page[data-page="${id}"]:not([hidden])')`, 'settings page ' + id); };
  await evaluate(`document.querySelector('.topbar-game-settings').click()`);
  await page('loader-components');
  await waitFor(`document.querySelectorAll('[data-page="loader-components"] .component-card .version-local .spinner').length === 4`, 'Launcher, both runtime variants and Core render before versions arrive');
  await captureUI('xxmi-settings-loading.png');
  electron.ipcMain.removeHandler('xxmi:status');
  electron.ipcMain.handle('xxmi:status', originalStatus);
  showVersions(state);
  await waitFor(`document.querySelector('#settings-xxmi-installer')?.textContent.includes('打开 Launcher')`, 'Launcher settings renders its installed version and open action');
  assert.equal(await evaluate(`!!document.querySelector('[aria-label="更新 WWMI-Package 本地原版"]') && !!document.querySelector('[aria-label="更新 XXMI-Libs 本地原版"]')`), true);
  assert.equal(await evaluate(`document.querySelector('.settings-page[data-page="loader-components"] [data-action="check-updates"]').textContent`), '检查更新');
  await evaluate(`document.querySelector('#settings-xxmi-installer').scrollIntoView({ block: 'start' })`);
  await captureUI('xxmi-settings.png');
  const variant = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-channel="${channel}"]')`;
  const useButton = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-channel="${channel}"] [data-action="use"]')`;
  await waitFor(`${variant('fork')}?.classList.contains('is-active') && !!${variant('official')} && !${variant('official')}.classList.contains('is-active') && document.querySelector('#settings-mi-forks').textContent.includes('Unsafe Mode')`, 'the installed fix is shown as active and asks for Launcher consent');
  const launcherConfig = path.join(xxmi, 'XXMI Launcher Config.json');
  const preservedConfig = fs.readFileSync(launcherConfig);
  await evaluate(`${useButton('official')}.click()`);
  await waitFor(`${variant('official')}.classList.contains('is-active') && ${variant('official')}.querySelector('.version-local').textContent === '1.2.2' && !!${variant('fork')}.querySelector('.version-local').textContent`, 'the official runtime from the Launcher cache is shown after switching');
  assert.deepEqual(fs.readFileSync(path.join(path.dirname(mods), 'd3d11.dll')), fs.readFileSync(officialDll));
  assert.deepEqual(fs.readFileSync(launcherConfig), preservedConfig);
  await captureUI('xxmi-official.png');
  assert.equal(await evaluate(`${useButton('fork')}.disabled`), true);
  fs.copyFileSync(runtimeBundle, path.join(path.dirname(mods), 'd3d11.dll'));
  for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('xxmi:changed', { gameId: 'wuthering-waves' });
  await waitFor(`${variant('fork')}.classList.contains('is-active')`, 'files changed outside QAQR are read back from disk');
  passed('XXMI-Libs switches between the Launcher official DLL and the packaged fix, shows what is on disk, and keeps Launcher preferences');
  await require('./component-release-smoke.cjs')({ electron, runtimeRequire, handlers, root, xxmi, runtimeBundle, launcherConfig, evaluate, waitFor, captureUI, passed });
  let installing = true;
  electron.ipcMain.removeHandler('xxmi:status');
  electron.ipcMain.handle('xxmi:status', async () => ({ ...state, busy: installing }));
  try {
    await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters' } }))`);
    await waitFor(`!document.querySelector('#settings-xxmi-installer')`, 'leave the installer settings');
    await evaluate(`document.querySelector('.topbar-game-settings').click()`);
    await waitFor(`!![...document.querySelectorAll('#settings-xxmi-installer button')].find(button => button.textContent === '打开 Launcher' && button.disabled)`, 'return during an active installation');
    installing = false;
    for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('xxmi:changed', { gameId: 'wuthering-waves', root: xxmi });
    await waitFor(`!![...document.querySelectorAll('#settings-xxmi-installer button')].find(button => button.textContent === '打开 Launcher' && !button.disabled)`, 'installation completion refreshes the remounted page');
  } finally {
    electron.ipcMain.removeHandler('xxmi:status');
    electron.ipcMain.handle('xxmi:status', originalStatus);
  }
  const games = (await call('game:list')).games;
  assert.equal(games.find(game => game.id === 'arknights').modFolderPath, path.join(root, 'data/Arknights/Mods'));
  assert.equal((await call('xxmi:status', 'neverness-to-everness')).success, false);
  passed('Launcher installation controls and maintained MI controls are separate; default Mods remain under data');
  passed('Leaving and reopening settings during an installation recovers enabled controls when the main process announces completion');

  const shared = path.join(root, 'shared-XXMI'), sharedLoader = path.join(shared, 'Resources/Bin/XXMI Launcher.exe'), sharedConfig = path.join(shared, 'XXMI Launcher Config.json');
  const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };
  const setMods = async (gameId, modFolderPath) => assert.equal((await call('game:update', { gameId, updates: { modLoaderPath: sharedLoader, modFolderPath } })).success, true);
  const detect = async gameId => {
    const result = await call('auto-detect-paths', gameId);
    assert.equal(result.success, true, result.error);
    return (await call('game:get-settings', gameId)).game.modFolderPath;
  };
  const xxmiGames = [['endfield', 'EFMI', 'Rossi', '洛茜'], ['zzz', 'ZZMI', 'Sunna', '千夏'], ['wuthering-waves', 'WWMI', 'Aalto', '秋水'], ['honkai-star-rail', 'SRMI', 'Acheron', '黄泉']];
  const defaultMods = importer => path.join(process.env.QAQR_DATA_DIR, 'XXMI', importer, 'Mods');
  write(sharedLoader, 'Synthetic launcher, never executed');
  write(sharedConfig, JSON.stringify({ Importers: Object.fromEntries(xxmiGames.map(([, importer]) => [importer, { Importer: { importer_folder: 'custom-' + importer } }])) }));
  for (const [gameId, importer, alias, displayName] of xxmiGames) {
    const customMods = path.join(shared, 'custom-' + importer, 'Mods'), adopted = path.join(defaultMods(importer), 'Adopted');
    write(path.join(customMods, alias, 'Original/mod.ini'), '[TextureOverrideFixture]\nhash = 12345678\n');
    write(path.join(adopted, 'mod.ini'), 'fixture');
    await setMods(gameId, defaultMods(importer));
    assert.equal(await detect(gameId), defaultMods(importer), gameId + ' keeps a default folder that already holds Mods');
    fs.rmSync(adopted, { recursive: true });
    assert.equal(await detect(gameId), customMods, gameId + ' replaces an unused default folder');
    assert.equal(fs.existsSync(path.join(customMods, displayName)), false, gameId + ' reuses the existing alias folder');
    await call('game:switch', gameId);
    assert.equal((await call('get-characters')).characters.find(item => item.name === displayName)?.modCount, 1, gameId + ' lists the existing Mod under its display name');
    if (gameId === 'endfield') assert.equal(JSON.parse(fs.readFileSync(path.join(electron.app.getPath('userData'), 'config.json'), 'utf8')).modsPath, customMods, 'Legacy Endfield path follows detection');
    const chosen = path.join(root, 'chosen-' + importer, 'Mods');
    fs.mkdirSync(chosen, { recursive: true });
    await setMods(gameId, chosen);
    assert.equal(await detect(gameId), chosen, gameId + ' never replaces a chosen folder');
  }
  write(sharedConfig, '{}');
  for (const [gameId, importer] of xxmiGames) {
    const fallback = path.join(shared, importer, 'Mods');
    fs.mkdirSync(fallback, { recursive: true });
    await setMods(gameId, defaultMods(importer));
    assert.equal(await detect(gameId), fallback, gameId + ' falls back to the importer folder when the launcher config names none');
  }
  const nevernessMods = (await call('game:get-settings', 'neverness-to-everness')).game.modFolderPath;
  assert.equal(await detect('neverness-to-everness'), nevernessMods);
  passed('Every XXMI game detects its Mods from a custom root; default folders holding Mods and chosen folders are kept; aliases are reused; non-XXMI games are unaffected');
  await require('./efmi-vulkan-smoke.cjs')({ handlers, root, evaluate, waitFor, captureUI, passed });
  await require('./eff-smoke.cjs')({ electron, handlers, evaluate, waitFor, captureUI, window, press, passed, launchRequests });
  await require('./mi-official-update-smoke.cjs')({ electron, handlers, root, evaluate, waitFor, captureUI, passed });
};
