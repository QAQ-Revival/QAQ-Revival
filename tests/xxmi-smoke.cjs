const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { installImporter, coreFiles, RUNTIME } = require('./importer-fixture.cjs');

const write = (file, text) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };
// The folder of an XXMI Launcher with importers in places of their own.
const launcherConfig = root => path.join(root, 'shared-XXMI/XXMI Launcher Config.json');
const XXMI_GAMES = [['endfield', 'EFMI', 'Rossi', '洛茜'], ['zzz', 'ZZMI', 'Sunna', '千夏'], ['wuthering-waves', 'WWMI', 'Aalto', '秋水'], ['honkai-star-rail', 'SRMI', 'Acheron', '黄泉']];

// A profile of an earlier version, which started Wuthering Waves through that launcher.
function prepare({ profile, root }) {
  const file = path.join(profile, 'config.json'), config = JSON.parse(fs.readFileSync(file)), launcher = path.join(root, 'shared-XXMI/Resources/Bin/XXMI Launcher.exe');
  write(launcher, 'Synthetic launcher, never executed');
  for (const [, importer] of XXMI_GAMES) installImporter(path.join(root, 'shared-XXMI/custom-' + importer), importer);
  write(launcherConfig(root), JSON.stringify({ Importers: Object.fromEntries(XXMI_GAMES.map(([, importer]) => [importer, { Importer: {
    importer_folder: 'custom-' + importer, ...(importer === 'WWMI' ? { use_launch_options: true, launch_options: '-SkipSplash', configure_game: false } : {})
  } }])) }));
  Object.assign(config.games.find(game => game.id === 'wuthering-waves'), { modLoaderPath: launcher, modFolderPath: '', launchMode: 'XXMI', supportedLaunchModes: ['WWMI', 'XXMI'], launchArgs: '' });
  Object.assign(config, { xxmiPath: launcher, randomLaunch: { manager: true, xxmi: true } });
  fs.writeFileSync(file, JSON.stringify(config));
}

module.exports = async ({ electron, runtimeRequire, handlers, root, profile, evaluate, waitFor, captureUI, window, press, passed, launchRequests, importerReleases, launcherRoots }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const announce = gameId => { for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('xxmi:changed', { gameId }); };
  const launcherBytes = fs.readFileSync(launcherConfig(root)), saved = JSON.parse(fs.readFileSync(path.join(profile, 'config.json'))), taken = saved.games.find(game => game.id === 'wuthering-waves');
  assert.deepEqual([taken.modFolderPath, taken.launchMode, taken.launchArgs, taken.adjustGameSettings], [path.join(root, 'shared-XXMI/custom-WWMI/Mods'), 'WWMI', '-SkipSplash', false]);
  assert.deepEqual(['modLoaderPath' in taken, 'xxmiPath' in saved, saved.randomLaunch], [false, false, { manager: true }]);
  passed('A profile that started the game through the XXMI Launcher takes over its Mods folder, launch options and game settings choice');

  const importers = path.join(root, 'importers'), mi = path.join(importers, 'WWMI'), mods = path.join(mi, 'Mods');
  write(path.join(mods, '安可/保留/mod.ini'), 'keep mod');
  const runtimeBundle = path.join(path.dirname(process.execPath), 'local-components/xxmi-runtime/d3d11.dll');
  const onDisk = () => fs.readFileSync(path.join(mi, 'd3d11.dll'));
  // Hold the local versions until the first paint, independent of machine speed.
  const originalStatus = handlers.get('xxmi:status');
  let showVersions;
  const versions = new Promise(resolve => { showVersions = resolve; });
  const replaceStatus = handler => { electron.ipcMain.removeHandler('xxmi:status'); electron.ipcMain.handle('xxmi:status', handler); };
  replaceStatus(async (_, gameId) => gameId === 'wuthering-waves' ? versions : originalStatus(_, gameId));
  assert.equal((await call('game:update', { gameId: 'wuthering-waves', updates: { modFolderPath: mods, launchArgs: '', adjustGameSettings: true } })).success, true);
  const missing = await originalStatus({}, 'wuthering-waves');
  assert.deepEqual([missing.success, missing.root, missing.installed, missing.fork.ready], [true, mi, false, false], JSON.stringify(missing));
  assert.equal((await call('xxmi:status', 'arknights')).success, false);
  const page = async id => { await waitFor(`!!document.querySelector('[data-section="${id}"]')`, 'settings page link ' + id); await evaluate(`document.querySelector('[data-section="${id}"]').click()`); await waitFor(`!!document.querySelector('.settings-page[data-page="${id}"]:not([hidden])')`, 'settings page ' + id); };
  await evaluate(`document.querySelector('.topbar-game-settings').click()`);
  await page('loader-components');
  await waitFor(`document.querySelectorAll('[data-page="loader-components"] .component-card .version-local .spinner').length === 3`, 'both runtime variants and Core render before versions arrive');
  await captureUI('importer-loading.png');
  replaceStatus(originalStatus);
  showVersions(missing);
  const install = `document.querySelector('#settings-importer [data-action="install"]')`;
  await waitFor(`${install} && !${install}.disabled`, 'a missing importer can be installed');
  assert.equal(await evaluate(`document.querySelector('[data-section="loader-components"][aria-current="page"]') && document.querySelector('.settings-page[data-page="loader-components"]').textContent.includes('Launcher')`), false, 'the page has nothing of the XXMI Launcher');
  await captureUI('importer-missing.png');
  await evaluate(`${install}.click()`);
  await waitFor(`document.querySelector('#settings-importer [role="alert"]')?.textContent.includes('GitHub') && !${install}.disabled`, 'an unreachable GitHub is told and leaves the button');
  assert.equal(fs.existsSync(path.join(mi, 'd3dx.ini')), false);
  importerReleases.publish('XXMI', '1.4.0', { 'd3d11.dll': RUNTIME });
  importerReleases.publish('WWMI', '1.2.0', coreFiles('WWMI', '1.2.0'));
  await evaluate(`${install}.click()`);
  const variant = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-channel="${channel}"]')`;
  const useButton = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-channel="${channel}"] [data-action="use"]')`;
  await waitFor(`!document.querySelector('#settings-importer') && ${variant('fork')}?.classList.contains('is-active') && document.querySelector('[data-component="core"] .version-local').textContent === '1.2.0'`, 'the importer is installed with the QAQR runtime', 30000);
  assert.ok(onDisk().equals(fs.readFileSync(runtimeBundle)));
  assert.match(fs.readFileSync(path.join(mi, 'd3dx.ini'), 'utf8'), /^hunting = 0\r$/m);
  assert.equal(fs.readFileSync(path.join(mods, '安可/保留/mod.ini'), 'utf8'), 'keep mod');
  const store = path.join(process.env.QAQR_DATA_DIR, 'Components/Official');
  assert.deepEqual(['XXMI/1.4.0', 'WWMI/1.2.0'].map(name => fs.existsSync(path.join(store, name, 'package.json'))), [true, true], 'the downloads stay for use offline');
  const state = await originalStatus({}, 'wuthering-waves');
  assert.deepEqual([state.installed, state.components.map(item => item.id), state.fork.components.map(item => item.local.kind)], [true, ['XXMI', 'WWMI'], ['fork', 'official']]);
  assert.equal(await evaluate(`document.querySelector('#settings-importer-directory input').value`), mi);
  assert.equal(await evaluate(`document.querySelector('.settings-page[data-page="loader-components"] [data-action="check-updates"]').textContent`), '检查更新');
  await captureUI('importer-installed.png');
  passed('A missing importer is offered for installation, tells a failed download, and installs from signed releases with the QAQR runtime, keeping Mods');

  await waitFor(`${useButton('official')} && !${useButton('official')}.disabled`, 'the official runtime can be chosen');
  await evaluate(`${useButton('official')}.click()`);
  await waitFor(`${variant('official')}.classList.contains('is-active') && ${variant('official')}.querySelector('.version-local').textContent === '1.4.0' && !!${variant('fork')}.querySelector('.version-local').textContent`, 'the downloaded official runtime is shown after switching');
  assert.equal(onDisk().toString(), RUNTIME);
  await captureUI('importer-official.png');
  assert.equal(await evaluate(`${useButton('fork')}.disabled`), false, 'no consent of a launcher is asked for');
  fs.copyFileSync(runtimeBundle, path.join(mi, 'd3d11.dll'));
  announce('wuthering-waves');
  await waitFor(`${variant('fork')}.classList.contains('is-active')`, 'files changed outside QAQR are read back from disk');
  passed('XXMI-Libs switches between the downloaded official DLL and the packaged fix and shows what is on disk');
  await require('./component-release-smoke.cjs')({ electron, runtimeRequire, handlers, mi, runtimeBundle, evaluate, waitFor, captureUI, passed });
  let installing = true;
  replaceStatus(async () => ({ ...state, busy: installing }));
  try {
    await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters' } }))`);
    await waitFor(`!document.querySelector('#settings-mi-forks')`, 'leave the component settings');
    await evaluate(`document.querySelector('.topbar-game-settings').click()`);
    await waitFor(`${useButton('official')}?.disabled === true && ${variant('fork')}.classList.contains('is-active')`, 'return during an active installation');
    installing = false;
    announce('wuthering-waves');
    await waitFor(`${useButton('official')}?.disabled === false`, 'installation completion refreshes the remounted page');
  } finally { replaceStatus(originalStatus); }
  const games = (await call('game:list')).games;
  assert.equal(games.find(game => game.id === 'arknights').modFolderPath, path.join(root, 'data/Arknights/Mods'));
  assert.equal((await call('xxmi:status', 'neverness-to-everness')).success, false);
  passed('Leaving and reopening settings during an installation recovers enabled controls when the main process announces completion; default Mods remain under data');

  launcherRoots.push(path.dirname(launcherConfig(root)));
  const setMods = async (gameId, modFolderPath) => assert.equal((await call('game:update', { gameId, updates: { modFolderPath } })).success, true);
  const detect = async gameId => {
    const result = await call('auto-detect-paths', gameId);
    assert.equal(result.success, true, result.error);
    return (await call('game:get-settings', gameId)).game.modFolderPath;
  };
  const defaultMods = importer => path.join(process.env.QAQR_DATA_DIR, 'XXMI', importer, 'Mods');
  for (const [gameId, importer, alias, displayName] of XXMI_GAMES) {
    const customMods = path.join(root, 'shared-XXMI/custom-' + importer, 'Mods'), adopted = path.join(defaultMods(importer), 'Adopted');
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
  const nevernessMods = (await call('game:get-settings', 'neverness-to-everness')).game.modFolderPath;
  assert.equal(await detect('neverness-to-everness'), nevernessMods);
  assert.ok(fs.readFileSync(launcherConfig(root)).equals(launcherBytes), 'the launcher keeps its configuration');
  passed('Every importer game finds the Mods someone keeps for the XXMI Launcher; default folders holding Mods and chosen folders are kept; aliases are reused; other games are unaffected');
  await require('./efmi-vulkan-smoke.cjs')({ handlers, root, evaluate, waitFor, captureUI, passed, launchRequests, importerReleases });
  await require('./eff-smoke.cjs')({ electron, handlers, evaluate, waitFor, captureUI, window, press, passed, launchRequests });
  await require('./mi-official-update-smoke.cjs')({ electron, handlers, root, evaluate, waitFor, captureUI, passed, importerReleases });
};
module.exports.prepare = prepare;
