const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { coreFiles, RUNTIME } = require('./importer-fixture.cjs');

module.exports = async ({ electron, handlers, root, evaluate, waitFor, captureUI, passed, importerReleases }) => {
  const mi = path.join(root, 'vulkan/EFMI');
  const bundle = path.join(path.dirname(process.execPath), 'local-components/efmi-core');
  const manifest = JSON.parse(fs.readFileSync(path.join(bundle, 'component.json')));
  // Keep this fixture older than whichever Core version was built for the run.
  const older = manifest.official.version.split('.').map(Number);
  assert(older.length === 3 && older.every(Number.isSafeInteger));
  const changedPart = older.findLastIndex(value => value > 0);
  assert(changedPart >= 0);
  older[changedPart]--;
  const oldVersion = older.join('.');
  const write = (file, bytes) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, bytes); };
  for (const relative of manifest.official.files) write(path.join(mi, relative), fs.readFileSync(path.join(bundle, relative)));
  write(path.join(mi, 'Core/EFMI/main.ini'), 'global $version = ' + oldVersion.replace(/\.(\d+)$/, '$1') + '\n');
  importerReleases.publish('EFMI', manifest.official.version, { ...coreFiles('EFMI', manifest.official.version),
    ...Object.fromEntries(manifest.official.files.map(relative => [relative, fs.readFileSync(path.join(bundle, 'official', relative))])) });
  importerReleases.publish('XXMI', '1.4.1', { 'd3d11.dll': RUNTIME + ' 1.4.1' });
  for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send('xxmi:changed', { gameId: 'endfield' });
  const coreButton = '[aria-label="更新 EFMI-Package 本地原版"]';
  const coreVariant = channel => `document.querySelector('#settings-mi-forks [data-component="core"] [data-channel="${channel}"]')`;
  await evaluate(`document.querySelector('[data-section="loader-components"]').click()`);
  await evaluate(`document.querySelector('.settings-page[data-page="loader-components"] [data-action="check-updates"]').click()`);
  await waitFor(`${coreVariant('official')}?.dataset.status === 'update' && ${coreVariant('fork')}?.classList.contains('is-active') && ${coreVariant('official')}.querySelector('.version-local').textContent === '${oldVersion}' && !!document.querySelector('${coreButton}') && !document.querySelector('${coreButton}').disabled`, 'old Core shows its actual version and an enabled official updater');
  await evaluate(`document.querySelector('#settings-mi-forks').scrollIntoView({ block: 'start' })`);
  await captureUI('mi-official-update-before.png');
  // The fix sits on a Core of another version. Either switch goes through and says so once, under the component.
  const coreUse = channel => `${coreVariant(channel)}.querySelector('[data-action="use"]')`;
  const notes = `(document.querySelector('#settings-mi-forks [data-component="core"] .component-notes')?.textContent || '')`;
  assert.equal(await evaluate(`${notes}.includes('${oldVersion}')`), false, 'nothing is said before a switch');
  await evaluate(`${coreUse('official')}.click()`);
  await waitFor(`${coreVariant('official')}.classList.contains('is-active') && ${notes}.includes('本地是 ${oldVersion}')`, 'the official files go onto the older Core with a note');
  await evaluate(`${coreUse('fork')}.click()`);
  await waitFor(`${coreVariant('fork')}.classList.contains('is-active') && ${coreVariant('fork')}.querySelector('.version-local').textContent.startsWith('${manifest.version}') && ${notes}.includes('本地是 ${oldVersion}')`, 'the fix goes back on with its own version and the same note');
  await captureUI('mi-version-note.png');
  const original = handlers.get('xxmi:update-official'), requests = [];
  let finish;
  const pending = new Promise(resolve => { finish = resolve; });
  electron.ipcMain.removeHandler('xxmi:update-official');
  electron.ipcMain.handle('xxmi:update-official', async (_, payload) => {
    requests.push(payload);
    await pending;
    return original(_, payload);
  });
  try {
    await evaluate(`document.querySelector('${coreButton}').click()`);
    await waitFor(`document.querySelector('${coreButton}').disabled`, 'the update action is locked while applying');
    assert.deepEqual(requests, [{ gameId: 'endfield', component: 'core' }]);
    finish();
    await waitFor(`!document.querySelector('${coreButton}') && ${coreVariant('fork')}.classList.contains('is-active') && ${coreVariant('official')}.querySelector('.version-local').textContent === '${manifest.official.version}' && !${notes}.includes('本地是')`, 'the official Core is updated under the fix, which stays in use, and the note is gone');
    for (const relative of manifest.official.files) assert.ok(fs.readFileSync(path.join(mi, relative)).equals(fs.readFileSync(path.join(bundle, relative))), relative);
    assert.equal(fs.readFileSync(path.join(mi, 'Mods/kept.ini'), 'utf8'), 'keep mod');
    await captureUI('mi-official-update-after.png');
    const runtimeRow = `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-channel="official"]')`, before = fs.readFileSync(path.join(mi, 'd3d11.dll'));
    await evaluate(`document.querySelector('[aria-label="更新 XXMI-Libs 本地原版"]').click()`);
    await waitFor(`${runtimeRow}.querySelector('.version-local').textContent === '1.4.1' && !document.querySelector('[aria-label="更新 XXMI-Libs 本地原版"]')`, 'runtime update finishes');
    assert.deepEqual(requests.at(-1), { gameId: 'endfield', component: 'runtime' });
    assert.ok(fs.readFileSync(path.join(mi, 'd3d11.dll')).equals(before), 'the fix in use stays; its official counterpart is only kept for switching back');
  } finally {
    finish();
    electron.ipcMain.removeHandler('xxmi:update-official');
    electron.ipcMain.handle('xxmi:update-official', original);
  }
  passed('Component rows update Core and runtime independently from signed releases; older Core reports its real version on the official line, and completion refreshes state');
};
