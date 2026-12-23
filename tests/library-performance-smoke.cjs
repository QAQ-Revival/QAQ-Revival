const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, evaluate, waitFor, captureUI, handlers, root, passed, selectNativeAction }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const library = path.join(root, 'data/Arknights/Mods');
  const png = electron.nativeImage.createFromBitmap(Buffer.from([0x70, 0x90, 0xe0, 0xff]), { width: 1, height: 1 }).toPNG();
  const cover = Buffer.concat([png, Buffer.alloc(64 * 1024)]);
  for (let index = 0; index < 600; index++) {
    const char = path.join(library, '干员', `Perf${String(index).padStart(3, '0')}`);
    fs.mkdirSync(path.join(char, '原皮 · 动态立绘/DISABLED_fixture'), { recursive: true });
    fs.writeFileSync(path.join(char, '_cover.png'), cover);
  }
  const large = path.join(library, '干员/阿米娅/近卫原皮 · 动态立绘/DISABLED_fixture');
  fs.mkdirSync(large, { recursive: true });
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
  try { details = await call('get-mods', '阿米娅'); }
  finally { clearInterval(timer); }
  const detailMs = Math.round(performance.now() - detailStart);
  assert.equal(details.success, true, details.error);
  assert.equal(details.mods[0].name, '近卫原皮 · 动态立绘›fixture');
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
  await evaluate(`document.querySelector('.character-card[aria-label^="阿米娅，"]').click()`);
  await waitFor(`!!document.querySelector('[data-ak-version$="›fixture"]')`, 'large version rendered');
  let modReads = 0;
  const originalMods = handlers.get('get-mods');
  electron.ipcMain.removeHandler('get-mods');
  electron.ipcMain.handle('get-mods', async (...args) => {
    modReads++;
    await new Promise(resolve => setTimeout(resolve, 120));
    return originalMods(...args);
  });
  for (let index = 0; index < 100; index++) for (const window of electron.BrowserWindow.getAllWindows()) {
    window.webContents.send('mods-changed', { gameId: 'arknights', characterName: '阿米娅' });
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
  // Two packages dropped into the category's folder by hand. Reading the library files them by person.
  for (const name of ['npc-one', 'npc-two']) {
    const mod = path.join(library, 'NPC', name);
    fs.mkdirSync(mod, { recursive: true });
    // Synthetic IDs remain unassigned even with a real local story index.
    const resources = (name === 'npc-one' ? ['9999001', '9999002'] : ['9999001']).map(number => {
      const file = 'avg_npc_' + number + '.png';
      fs.writeFileSync(path.join(mod, file), png);
      return { file, target: file, bundle: 'avg/characters/avg_npc_' + number + '.ab' };
    });
    fs.writeFileSync(path.join(mod, '.qaqr-resources.json'), JSON.stringify({ schemaVersion: 1, resources }));
  }
  for (const window of electron.BrowserWindow.getAllWindows()) window.webContents.send('mods-changed', { gameId: 'arknights', characterName: '__all__', fullRefresh: true });
  await evaluate(`document.querySelector('.mod-view-back-btn').click()`);
  await waitFor(`!!document.querySelector('[data-arknights-category="story"]')`, 'operator and story categories');
  assert.equal(await evaluate(`!!document.querySelector('.character-card[aria-label^="NPC，"]')`), false);
  assert.equal(await evaluate(`!!document.querySelector('[data-arknights-category="cg"]')`), false);
  await evaluate(`document.querySelector('[data-arknights-category="story"]').click()`);
  await waitFor(`!!document.querySelector('[data-story="unassigned"]')`, 'unassigned story');
  await evaluate(`document.querySelector('[data-story="unassigned"]').click()`);
  const person = number => `[data-ak-part="avg/characters/avg_npc_${number}.ab"]`;
  await waitFor(`!!document.querySelector('${person('9999001')}') && !!document.querySelector('${person('9999002')}') && !!document.querySelector('.character-rail [data-story="unassigned"][aria-current]')`, 'each person is a part of the story');
  const people = path.join(library, 'NPC');
  assert.deepEqual(fs.readdirSync(people).sort(), ['NPC 9999001', 'NPC 9999002']);
  assert.deepEqual(fs.readdirSync(path.join(people, 'NPC 9999001/立绘 1')).sort(), ['DISABLED_npc-one', 'DISABLED_npc-two']);
  await evaluate(`document.querySelector('${person('9999001')}').click()`);
  const card = version => `.ak-part-card[data-ak-version$="›${version}"]`;
  await waitFor(`!!document.querySelector('${card('npc-one')} [data-ak-use]') && !!document.querySelector('${card('npc-two')} [data-ak-use]')`, 'both versions');
  await evaluate(`document.querySelector('${card('npc-one')} [data-ak-use]').click()`);
  await waitFor(`!!document.querySelector('${card('npc-one')}.is-used')`, 'one in use');
  await evaluate(`document.querySelector('${card('npc-two')} [data-ak-use]').click()`);
  // Both replace the same picture, so the one in use is named before it gives way.
  await waitFor(`document.querySelector('.ak-bundle-question')?.textContent.includes('npc-one')`, 'conflict question');
  await evaluate(`document.querySelector('.ak-bundle-question .btn-primary').click()`);
  await waitFor(`!!document.querySelector('${card('npc-two')}.is-used') && !document.querySelector('${card('npc-one')}.is-used')`, 'the other takes over');
  assert.deepEqual(fs.readdirSync(path.join(people, 'NPC 9999001/立绘 1')).sort(), ['DISABLED_npc-one', 'npc-two']);
  await captureUI('arknights-story-parts.png');
  passed('Packages dropped into the library are filed by what they hold, and a story is managed part by part');
};
