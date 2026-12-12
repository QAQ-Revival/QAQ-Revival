const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { createRequire } = require('node:module');

module.exports = async ({ electron, handlers, root, evaluate, waitFor, captureUI, passed }) => {
  const runtime = createRequire(path.join(process.resourcesPath, 'app/package.json'));
  const settings = runtime('./out/main/games/settings.cjs');
  const { createGameUpdates } = runtime('./out/main/games/updates.cjs');
  const call = (channel, payload) => handlers.get(channel)({}, payload);
  const gameId = 'wuthering-waves';
  const directory = path.join(root, 'update-game');
  fs.mkdirSync(directory, { recursive: true });
  const gamePath = path.join(directory, 'Wuthering Waves.exe');
  fs.writeFileSync(gamePath, 'Synthetic game, never executed');
  fs.writeFileSync(path.join(directory, 'launcherDownloadConfig.json'), JSON.stringify({ appId: '10003', version: '3.7.0' }));
  assert.equal((await call('game:update', { gameId, updates: { gamePath } })).success, true);
  let requests = 0, offline = false, batch = false;
  const installed = { Launcher: '2.4.9', XXMI: '1.2.3', WWMI: '1.1.0' };
  const localRows = () => Object.entries(installed).map(([id, version]) => ({ id, installed: version, latest: '', updateAvailable: false }));
  const service = createGameUpdates({ userData: root, getGame: id => settings.getGameById(id), supportsMi: () => true,
    fetch: async url => {
      requests++;
      assert.match(url, /kurogame\.com\/launcher\/game\/10003_[^/]+\/G152\//);
      if (offline) throw Error('offline');
      return new Response(JSON.stringify({ resourcePacks: { common: { version: '3.7.1' } }, predownload: { resourcePacks: { common: { version: '3.8.0' } } } }));
    },
    checkMi: async () => ({ success: true, components: [
      { id: 'Launcher', installed: '2.4.9', latest: '2.5.0', updateAvailable: true },
      { id: 'XXMI', installed: '1.2.3', latest: batch ? '1.2.4' : '1.2.3', updateAvailable: batch },
      { id: 'WWMI', installed: '1.1.0', latest: batch ? '1.1.1' : '1.1.0', updateAvailable: batch },
    ] }),
    readMi: async () => ({ success: true, components: localRows() }),
    onChange: state => { for (const window of electron.BrowserWindow.getAllWindows()) window.webContents.send('game-updates:changed', state); },
  });
  for (const [name, callback] of [['state', id => service.state(id)], ['check', options => service.check(options)], ['configure', options => service.configure(options)]]) {
    electron.ipcMain.removeHandler('game-updates:' + name);
    electron.ipcMain.handle('game-updates:' + name, (_, payload) => callback(payload));
  }
  await call('game-updates:check', { gameId });
  await waitFor(`document.querySelector('.topbar-update-button')?.getAttribute('aria-label')?.includes('2 项更新') && document.querySelector('.topbar-update-button .topbar-download-count')?.textContent === '2'`, 'client and MI update badge');
  await evaluate(`document.querySelector('.topbar-update-button').click()`);
  await waitFor(`document.querySelectorAll('.qaqm-update-panel [data-update]').length === 2`, 'updates open in a popover');
  assert.equal(await evaluate(`document.querySelector('.qaqm-update-panel [data-action="update-all"]').textContent.includes('1')`), true, 'the game client belongs to its official launcher');
  await captureUI('update-panel.png');
  await evaluate(`document.querySelector('[data-update="client"] [data-action="details"]').click()`);
  await waitFor(`document.querySelector('#settings-game-updates')?.textContent.includes('3.7.1')`, 'version details');
  const text = await evaluate(`document.querySelector('#settings-game-updates').textContent`);
  assert.match(text, /3\.7\.0/);
  assert.match(text, /3\.8\.0/);
  assert.equal(await evaluate(`document.querySelector('[data-section="game-updates"][aria-current="page"] .settings-category-count')?.textContent`), '1', 'the game page link carries the client update');
  assert.equal(await evaluate(`document.querySelector('[data-section="loader-components"] .settings-category-count')?.textContent`), '1', 'the loader components link carries the MI update');
  assert.equal(await evaluate(`document.querySelector('#settings-game-updates [data-channel="client"]').dataset.status`), 'update');
  assert.equal(requests, 1, 'opening details reuses the completed check');
  await evaluate(`document.querySelector('#settings-game-updates').scrollIntoView({ block: 'start' })`);
  await captureUI('game-updates.png');
  await evaluate(`document.querySelector('[aria-label="自动检查更新"]').click()`);
  await waitFor(`document.querySelector('[aria-label="自动检查更新"]').checked === false`, 'disable automatic checks');
  assert.equal(service.state(gameId).enabled, false);
  assert.equal(service.state(gameId).components[0].updateAvailable, true, 'changing the timer preserves checked versions');
  const checkButton = `document.querySelector('.settings-page[data-page="game-updates"] [data-action="check-updates"]')`;
  await evaluate(`${checkButton}.click()`);
  await waitFor(`${checkButton} && !${checkButton}.disabled && document.querySelector('.topbar-update-button')?.getAttribute('aria-label')?.includes('2 项更新')`, 'manual check while automatic checks are disabled');
  assert.equal(requests, 2);
  offline = true;
  await evaluate(`${checkButton}.click()`);
  await waitFor(`document.querySelector('#settings-game-updates')?.textContent.includes('无法连接官方版本来源')`, 'offline state is explicit');
  assert.equal(service.state(gameId).client.updateAvailable, false);
  assert.equal(service.state(gameId).components[0].updateAvailable, true, 'MI check is independent of client failure');
  passed('Game updates: client and MI badge, installed/latest versions, separate preload, persisted preferences, manual refresh and offline state');

  // Three updates. Fail one, proceed with the next, then retry just the failed row.
  batch = true;
  const attempted = [];
  async function install(id, version) {
    attempted.push(id);
    if (id === 'XXMI' && attempted.length === 2) return { success: false, error: 'offline fixture' };
    installed[id] = version;
    await service.refreshMi(gameId);
    return { success: true, version };
  }
  for (const [channel, action] of [
    ['xxmi:install', () => install('Launcher', '2.5.0')],
    ['xxmi:update-official', (_, { component }) => component === 'core' ? install('WWMI', '1.1.1') : install('XXMI', '1.2.4')],
  ]) {
    electron.ipcMain.removeHandler(channel);
    electron.ipcMain.handle(channel, action);
  }
  await evaluate(`document.querySelector('.topbar-update-button').click()`);
  await waitFor(`!!document.querySelector('.qaqm-update-panel [data-action="check-updates"]')`, 'open update menu');
  await evaluate(`document.querySelector('.qaqm-update-panel [data-action="check-updates"]').click()`);
  const rows = `document.querySelectorAll('.qaqm-update-panel [data-update]')`;
  await waitFor(`${rows}.length === 3`, 'three component updates');
  await evaluate(`document.querySelector('.qaqm-update-panel [data-action="update-all"]').click()`);
  await waitFor(`${rows}.length === 1 && document.querySelector('[data-update="runtime-official"] [role="alert"]')?.textContent.includes('offline fixture')`, 'only the failed item stays');
  assert.deepEqual(attempted, ['Launcher', 'XXMI', 'WWMI']);
  assert.equal(await evaluate(`document.querySelector('[data-section="loader-components"] .settings-category-count')?.textContent`), '1');
  await evaluate(`document.querySelector('[data-update="runtime-official"] [data-action="update"]').click()`);
  await waitFor(`${rows}.length === 0 && !document.querySelector('.topbar-update-button .topbar-download-count')`, 'remaining update completed');
  assert.equal(requests, 4, 'updating a row and retrying do not recheck upstream');
  passed('Update all continues past a failed component, keeps its badge, and retries without another network check');
};
