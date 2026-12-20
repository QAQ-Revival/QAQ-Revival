const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, evaluate, waitFor, captureUI, handlers, root, passed, selectNativeAction }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const library = path.join(root, 'data/Arknights/Mods');
  const png = electron.nativeImage.createFromBitmap(Buffer.from([0x70, 0x90, 0xe0, 0xff]), { width: 1, height: 1 }).toPNG();
  const cover = Buffer.concat([png, Buffer.alloc(64 * 1024)]);
  for (let index = 0; index < 600; index++) {
    const char = path.join(library, `Perf${String(index).padStart(3, '0')}`);
    fs.mkdirSync(path.join(char, 'DISABLED_fixture'), { recursive: true });
    fs.writeFileSync(path.join(char, '_cover.png'), cover);
  }
  const large = path.join(library, 'Perf000/DISABLED_fixture');
  const resources = Array.from({ length: 1200 }, (_, i) => {
    const file = `char_1001_amiya2_2__page${i}.png`;
    fs.writeFileSync(path.join(large, file), png);
    return { file, target: file, bundle: 'arts/dynchars/char_1001_amiya2_2.ab' };
  });
  fs.writeFileSync(path.join(large, '.qaqr-resources.json'), JSON.stringify({ schemaVersion: 1, resources }));
  let refreshBeats = 0;
  const refreshTimer = setInterval(() => { refreshBeats++; }, 5);
  const started = performance.now();
  const list = await call('character:refresh').finally(() => clearInterval(refreshTimer));
  const refreshMs = Math.round(performance.now() - started);
  assert(list.characters.length > 1000);
  assert.ok(refreshMs < 16 || refreshBeats > 0, 'a long character refresh must yield the main event loop');
  assert(Buffer.byteLength(JSON.stringify(list)) < 1024 * 1024, 'Covers stay out of the IPC payload');
  const row = list.characters.find(c => c.name === 'Perf000');
  assert.match(row.coverUrl, /^file:/);
  let beats = 0;
  let timer;
  // Start from a live timer turn after the synchronous fixture setup. The
  // initial heartbeat must not count as progress during the detail read.
  await new Promise(resolve => { timer = setInterval(() => { beats++; resolve(); }, 5); });
  beats = 0;
  const detailStart = performance.now();
  let details;
  try { details = await call('get-mods', 'Perf000'); }
  finally { clearInterval(timer); }
  const detailMs = Math.round(performance.now() - detailStart);
  assert.equal(details.success, true, details.error);
  assert.equal(details.mods[0].appearanceSectionId, 'base');
  assert(beats > 0, `No event-loop heartbeat during the ${detailMs} ms detail read`);
  // These synthetic characters stand in for operators, not folders such as NPC.
  const originals = new Map();
  for (const channel of ['get-characters', 'character:refresh']) {
    const read = handlers.get(channel);
    originals.set(channel, read);
    electron.ipcMain.removeHandler(channel);
    electron.ipcMain.handle(channel, async (...args) => {
      const result = await read(...args);
      if (!result.characters) return result;
      return { ...result, characters: result.characters.map(item => /^Perf\d+$/.test(item.name)
        ? { ...item, searchTerms: [item.name, 'char_' + item.name.slice(4) + '_fixture'] } : item) };
    });
  }
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters' } }))`);
  await waitFor(`!!document.querySelector('.mod-view-back-btn')`, 'return to Mod view');
  await evaluate(`document.querySelector('.mod-view-back-btn').click()`);
  await waitFor(`!!document.querySelector('.library-heading .category-view-all') && Number(document.querySelector('.library-heading span').textContent) >= 600`, 'large operator overview');
  await waitFor(`(() => {
    const grid = document.querySelector('.character-grid');
    return grid.children.length === 3 * getComputedStyle(grid).gridTemplateColumns.split(' ').length;
  })()`, 'operator overview only mounts three rows');
  await evaluate(`document.querySelector('.library-heading .category-view-all').click()`);
  await waitFor(`!!document.querySelector('.character-card[aria-label^="Perf000，"]')`, 'large character list');
  assert.equal(await evaluate(`new Promise(resolve => { const image = new Image(); image.onload = () => resolve(image.naturalWidth); image.onerror = () => resolve(0); image.src = ${JSON.stringify(row.coverUrl)}; })`), 1);
  let reads = 0;
  const original = handlers.get('get-characters');
  electron.ipcMain.removeHandler('get-characters');
  electron.ipcMain.handle('get-characters', async (...args) => {
    reads++;
    await new Promise(resolve => setTimeout(resolve, 120));
    return original(...args);
  });
  for (let i = 0; i < 4; i++) {
    for (const window of electron.BrowserWindow.getAllWindows()) {
      window.webContents.send('mods-changed', { gameId: 'arknights', characterName: 'NPC', modName: 'card-' + i, reason: 'mod-preview-changed', resourcesChanged: false });
    }
    await new Promise(resolve => setTimeout(resolve, 80));
  }
  assert.equal(reads, 0, 'Card updates must not reload the entire character library');
  selectNativeAction('hide');
  await evaluate(`document.querySelector('.character-card[aria-label^="Perf000，"] .character-more-btn').click()`);
  await waitFor(`!document.querySelector('.character-card[aria-label^="Perf000，"]')`, 'hide responds in a large list');
  await new Promise(resolve => setTimeout(resolve, 500));
  assert(reads <= 2, `${reads} list reads for one hide`);
  await evaluate(`[...document.querySelectorAll('button')].find(b => b.textContent.includes('隐藏角色 (')).click()`);
  await waitFor(`!!document.querySelector('[aria-label="恢复显示 Perf000"]')`, 'hidden dialog');
  await evaluate(`document.querySelector('[aria-label="恢复显示 Perf000"]').click()`);
  await waitFor(`!!document.querySelector('.character-card[aria-label^="Perf000，"]')`, 'restored in large list');
  await evaluate(`document.querySelector('[aria-label="关闭隐藏角色"]').click()`);
  await captureUI('library-performance.png');
  electron.ipcMain.removeHandler('get-characters');
  electron.ipcMain.handle('get-characters', original);
  await evaluate(`document.querySelector('.character-card[aria-label^="Perf000，"]').click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="fixture"]')`, 'large Mod detail rendered');
  let modReads = 0;
  const originalMods = handlers.get('get-mods');
  electron.ipcMain.removeHandler('get-mods');
  electron.ipcMain.handle('get-mods', async (...args) => {
    modReads++;
    await new Promise(resolve => setTimeout(resolve, 120));
    return originalMods(...args);
  });
  for (let index = 0; index < 100; index++) for (const window of electron.BrowserWindow.getAllWindows()) {
    window.webContents.send('mods-changed', { gameId: 'arknights', characterName: 'Perf000' });
  }
  await new Promise(resolve => setTimeout(resolve, 1200));
  assert(modReads > 0 && modReads <= 2, `${modReads} scans for a burst of 100 notifications`);
  electron.ipcMain.removeHandler('get-mods');
  electron.ipcMain.handle('get-mods', originalMods);
  const metrics = { characters: list.characters.length, refreshMs, refreshBeats, detailMs, ipcBytes: Buffer.byteLength(JSON.stringify(list)), beats, hideListReads: reads, burstModReads: modReads };
  fs.writeFileSync(path.join(root, 'library-performance.json'), JSON.stringify(metrics, null, 2));
  passed(`Large library: ${metrics.characters} characters, ${refreshMs} ms refresh, ${detailMs} ms detail, ${metrics.ipcBytes} byte payload; hide/restore and local covers render correctly`);

  for (const [channel, read] of originals) {
    electron.ipcMain.removeHandler(channel);
    electron.ipcMain.handle(channel, read);
  }
  // Two packages affect one NPC, one of them also affects a second NPC.
  for (const name of ['npc-one', 'npc-two']) {
    const mod = path.join(library, 'NPC', `DISABLED_${name}`);
    fs.mkdirSync(mod, { recursive: true });
    // Synthetic IDs remain unassigned even with a real local story index.
    const resources = (name === 'npc-one' ? ['9999001', '9999002'] : ['9999001']).map(number => {
      const file = 'avg_npc_' + number + '.png';
      fs.writeFileSync(path.join(mod, file), png);
      return { file, target: file, bundle: 'avg/characters/avg_npc_' + number + '.ab' };
    });
    fs.writeFileSync(path.join(mod, '.qaqr-resources.json'), JSON.stringify({ schemaVersion: 1, resources }));
  }
  await call('character:refresh');
  // Direct fixture writes bypass the importer's notification. The rail and
  // grid deliberately keep the same subject index across navigation.
  for (const window of electron.BrowserWindow.getAllWindows()) {
    window.webContents.send('mods-changed', { gameId: 'arknights', characterName: 'NPC' });
  }
  await evaluate(`document.querySelector('.mod-view-back-btn').click()`);
  await waitFor(`!!document.querySelector('[data-arknights-category="story"]')`, 'operator and story categories');
  assert.equal(await evaluate(`!!document.querySelector('.character-card[aria-label^="NPC，"]')`), false);
  assert.equal(await evaluate(`!!document.querySelector('[data-arknights-category="cg"]')`), false);
  await evaluate(`document.querySelector('[data-arknights-category="story"]').click()`);
  const card = '.ak-workspace [data-subject-mod="npc-one"]';
  await waitFor(`!!document.querySelector('[data-story="unassigned"]')`, 'unassigned story');
  assert.equal(await evaluate(`!!document.querySelector('${card}')`), false, 'Mods appear only inside a story');
  await evaluate(`document.querySelector('[data-story="unassigned"]').click()`);
  await waitFor(`document.querySelectorAll('${card}').length === 1 && !!document.querySelector('[data-subject-mod="npc-two"]')`, 'one card per story Mod');
  const pack = '.ak-work-detail .ak-work-controls';
  await evaluate(`document.querySelector('${card}').click()`);
  await waitFor(`document.querySelectorAll('${pack} [data-ak-bundle]').length === 2 && !!document.querySelector('.character-rail [data-story="unassigned"][aria-current]')`, 'two independent resources in story details');
  assert.equal(await evaluate(`new Set([...document.querySelectorAll('.ak-work-row')].map(row => row.getBoundingClientRect().height)).size`), 1, 'single and multiple resources have equal-height rows');
  await evaluate(`document.querySelector('.ak-work-pager > button:last-of-type').click()`);
  await waitFor(`document.querySelector('.ak-work-pager small')?.textContent === '2 / 2'`, 'preview advances without changing selection');
  await evaluate(`document.querySelector('${pack} [data-ak-bundle]').click()`);
  await waitFor(`document.querySelectorAll('${pack} [data-ak-bundle][aria-checked="true"]').length === 1`, 'partial package');
  await captureUI('arknights-story-selection.png');
  await evaluate(`document.querySelector('${pack} .ak-bundle-actions button:last-child').click()`);
  await waitFor(`document.querySelectorAll('${pack} [data-ak-bundle][aria-checked="false"]').length === 2`, 'all resources disabled');
  let releaseRead, refreshStarted, npcReads = 0;
  const pendingRead = new Promise(resolve => { releaseRead = resolve; });
  const nextRefresh = new Promise(resolve => { refreshStarted = resolve; });
  electron.ipcMain.removeHandler('get-mods');
  electron.ipcMain.handle('get-mods', async (event, name) => {
    if (name === 'NPC') { if (++npcReads >= 2) refreshStarted(); await pendingRead; }
    return originalMods(event, name);
  });
  try {
    await evaluate(`document.querySelector('.ak-work-detail [data-open-package]').click()`);
    await waitFor(`!!document.querySelector('.appearance-section-loading')`, 'pending Mod read shows loading');
    assert.equal(await evaluate(`!!document.querySelector('.appearance-section-empty-state')`), false);
    await evaluate(`document.querySelector('.view-mode-toggle').click()`);
    assert.equal(await evaluate(`!!document.querySelector('.appearance-section-empty-state')`), false, 'Neither list nor gallery reports an empty library during loading');
    releaseRead();
    await waitFor(`document.querySelectorAll('[data-mod-name]').length === 2 && !document.querySelector('.appearance-section-loading')`, 'shared NPC Mods appear on entry');
    await evaluate(`document.querySelector('[data-ak-type="story"]').click()`);
    for (const window of electron.BrowserWindow.getAllWindows()) window.webContents.send('mods-changed', { gameId: 'arknights', characterName: 'NPC' });
    await nextRefresh;
    await waitFor(`!!document.querySelector('[data-ak-type="story"][aria-pressed="true"]') && document.querySelector('.mod-library-panel')?.getAttribute('aria-busy') === 'false'`, 'refresh preserves content selection');
    assert(npcReads >= 2);
    assert.equal(await evaluate(`document.querySelectorAll('[data-mod-name]').length`), 2);
    assert.equal(await evaluate(`!!document.querySelector('.mod-appearance-assignment')`), false);
    await captureUI('npc-sections.png');
    await evaluate(`document.querySelector('.mod-view-back-btn').click()`);
    await waitFor(`!!document.querySelector('${card}[aria-current="true"]') && document.querySelectorAll('${pack} [data-ak-bundle]').length === 2`, 'return to selected story Mod');
  } finally {
    releaseRead();
    electron.ipcMain.removeHandler('get-mods');
    electron.ipcMain.handle('get-mods', originalMods);
  }
  passed('Story cards deduplicate Mods, support partial and bulk selection, and keep the content tab on refresh');
};
