const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, root, evaluate, waitFor, captureUI, passed, handlers, selectNativeAction }) => {
  const button = id => `document.querySelector('[data-library-category="${id}"]')`;
  const tab = id => evaluate(`${button(id)}.click()`), all = '*';
  const pressed = id => `${button(id)}?.getAttribute('aria-pressed') === 'true'`;
  const waves = path.join(root, 'WWMI/Mods'), native = path.join(root, 'data/EFMR/Mods');
  await waitFor(`${pressed(all)} && document.querySelectorAll('.library-section').length >= 5`, 'open the sorted library');
  // The older library was sorted on disk before it was shown, and the folder that only had a cover went.
  assert.deepEqual(fs.readdirSync(waves, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name).sort(),
    ['NPC', '_场景与载具_', '公用', '其他', '功能', '武器', '界面', '角色'].sort());
  assert.deepEqual([fs.readdirSync(path.join(waves, '武器')), fs.readdirSync(path.join(waves, '_场景与载具_')).sort(), fs.readdirSync(path.join(waves, '公用')).sort()],
    [[], ['大世界', '滑翔翼', '载具'].sort(), ['公用', '模块依赖'].sort()]);
  assert.ok(fs.existsSync(path.join(waves, '角色/安可/DISABLED_测试模组/mod.ini')) && fs.existsSync(path.join(native, '公用/ModularPalette/ModularPalette/mod.ini')));
  assert.equal(await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').textContent.trim()`), '分类');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('[data-library-category]')].map(el => el.textContent)`),
    ['全部', '角色', 'NPC', '武器', '场景与载具', '界面', '公用', '功能', '其他']);
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.library-section')].map(el => el.dataset.resourceCategory)`), ['角色', '场景与载具', '界面', '公用', '功能']);
  passed('An older library is sorted into tabs on disk at the start and opens with them');
  const shared = '[data-resource-category="公用"]';
  const threeRows = selector => `(() => {
    const grid = document.querySelector('${selector}');
    return !!grid && grid.children.length === getComputedStyle(grid).gridTemplateColumns.split(' ').length * 3 &&
      new Set([...grid.children].map(item => item.offsetTop)).size === 3;
  })()`;
  const limited = threeRows('[data-resource-category="角色"] .character-grid');
  await waitFor(limited, 'three rows in a long category');
  assert.equal(await evaluate(`document.querySelector('${shared} h2 span').textContent`), '2');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('${shared} .card-stats-badge')].map(el => el.textContent).sort()`), ['0/20', '1/21']);
  await captureUI('categories-all.png');
  await evaluate(`document.querySelector('.character-view').style.width = '540px'`);
  await waitFor(limited, 'overview adapts to a narrower grid');
  await evaluate(`document.querySelector('.character-view').style.removeProperty('width')`);
  await waitFor(limited, 'overview expands to the available columns');
  await evaluate(`document.querySelector('${shared} .category-view-all').click()`);
  const tiles = '.character-grid .character-card:not(.add-card)';
  await waitFor(`document.querySelectorAll('${tiles}').length === 2`, 'one card per directory, not per Mod');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.card-name span')].map(el => el.textContent).sort()`), ['公用', '模块依赖']);
  await tab(all);
  await waitFor(limited, 'overview is limited again');
  passed('All limits each responsive grid to three rows and opens full categories with original counts');
  // A tab with kinds shows each of them, also the empty ones, and a new folder goes into the kind it was added to.
  await tab('场景与载具');
  await waitFor(`document.querySelectorAll('[data-library-kind]').length === 3`, 'kinds of a tab');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('[data-library-kind]')].map(el => el.dataset.libraryKind)`), ['场景与载具/大世界', '场景与载具/滑翔翼', '场景与载具/载具']);
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('[data-library-kind="场景与载具/滑翔翼"] .card-name span')].map(el => el.textContent)`), ['零散 Mod']);
  await captureUI('categories-kinds.png');
  await evaluate(`document.querySelector('[data-library-kind="场景与载具/载具"] .add-card').click()`);
  await waitFor(`document.querySelector('.library-group-type select')?.value === '场景与载具/载具'`, 'the kind is chosen');
  await evaluate(`(() => { const input = document.querySelector('input.dialog-body');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '机车'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  await evaluate(`document.querySelector('.dialog-actions .btn-primary').click()`);
  await waitFor(`!!document.querySelector('[data-library-kind="场景与载具/载具"] [aria-label^="机车，"]')`, 'the new folder in its kind');
  assert.ok(fs.existsSync(path.join(waves, '_场景与载具_/载具/机车')));
  passed('Kinds are sections of their tab, and a folder added to one lies in it on disk');
  await tab('界面');
  await waitFor(`!!document.querySelector('.character-card[aria-label^="UI，"] .character-more-btn, .character-card[aria-label^="零散 Mod，"] .character-more-btn') && !!document.querySelector('.add-card')`, 'interface only');
  await captureUI('categories-ui.png');
  await evaluate(`document.querySelector('${tiles}').click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="小地图"]') && document.querySelector('.character-rail-category')?.value === '界面'`, 'open the exact Mod in its group');
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(pressed('界面'), 'restore category');
  await tab(all);
  await waitFor(limited, 'return to All');
  passed('Category filters, direct navigation and returning to the original category work');
  // A folder made in Explorer is a tab.
  fs.mkdirSync(path.join(waves, '宠物/橘猫/样本'), { recursive: true });
  await handlers.get('game:switch')({}, 'endfield');
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('终末地') && !!${button('公用')} && !${button('宠物')}`, 'Endfield categories');
  await evaluate(`document.documentElement.setAttribute('data-theme','light');
    [...document.querySelectorAll('.character-toolbar-controls .loader-filter button')].find(b=>b.textContent.trim()==='EFMR').click()`);
  await tab('公用');
  const mods = ['ModularFollow', 'ModularMenuFocus', 'ModularPalette'];
  await waitFor(`document.querySelectorAll('${tiles}').length === 3`, 'one tile per independent dependency folder');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.card-name span')].map(el => el.textContent).sort()`), mods);
  await captureUI('endfield-shared.png');
  await evaluate(`document.querySelector('.character-card[aria-label^="ModularFollow，"]').click()`);
  await waitFor(`document.querySelector('.mod-detail-name')?.textContent.trim() === 'ModularFollow'`, 'open selected detail');
  assert.equal(await evaluate(`document.querySelectorAll('.character-rail-item').length`), 3);
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`${pressed('公用')} && document.querySelectorAll('${tiles}').length === 3`, 'return to Shared');
  selectNativeAction('place:功能');
  await evaluate(`document.querySelector('.character-card[aria-label^="ModularPalette，"] .character-more-btn').click()`);
  await waitFor(`document.querySelectorAll('${tiles}').length === 2`, 'move only Palette to utilities');
  await tab('功能');
  await waitFor(`document.querySelectorAll('${tiles}').length === 1 && !!document.querySelector('[aria-label^="ModularPalette，"]')`, 'independent folder assignment');
  assert.ok(fs.existsSync(path.join(native, '功能/ModularPalette/ModularPalette/mod.ini')) && !fs.existsSync(path.join(native, '公用/ModularPalette')));
  await handlers.get('game:switch')({}, 'wuthering-waves');
  await waitFor(`!!${button('宠物')}`, 'a tab made on disk');
  passed('Folders move between tabs from their menu, and a folder made in the library is a tab');

  // Keep the full catalogue path through IPC, the inventory worker, category
  // grid and detail rail. Use synthetic resources, never the user's library.
  const refresh = handlers.get('character:refresh');
  const token = 'token_10030_mlyss_wtrman', key = 'skinpack/' + token + '.ab';
  const second = 'skinpack/token_10034_ray_sndbst.ab';
  const files = [key, second, ...Array.from({ length: 900 }, (_, i) => 'scenes/obt/main/map' + i + '.ab')];
  const catalogue = { names: { tokens: { [token]: '流形', token_10034_ray_sndbst: '沙地兽' } }, refs: {}, stories: {}, albums: {} };
  const resources = { success: true, storyVersion: 'catalogue', catalogue, conflicts: {}, mods: [
    { modName: '召唤物 · ' + token, characterName: '其他', enabled: false, subjects: [{ key, category: 'other' }],
      bundles: [{ key, bundle: key, kind: 'bundle', enabled: false }] }
  ] };
  electron.ipcMain.removeHandler('character:refresh');
  electron.ipcMain.handle('character:refresh', (event, options) => {
    if (!options?.arknightsSubjects || options.cover) return refresh(event, options);
    if (typeof options.gameBundles === 'string') return { success: true, bundles: files };
    return options.storyTitles ? { success: true, ...catalogue } : resources;
  });
  await handlers.get('game:switch')({}, 'arknights');
  await waitFor(`!!document.querySelector('[data-arknights-category="other"]')`, 'Arknights inventory');
  await evaluate(`document.querySelector('[data-arknights-category="other"]').click()`);
  await waitFor(`document.querySelector('[data-ak-filter="status-all"]')?.getAttribute('aria-pressed') === 'true' && !!document.querySelector('[data-item="${key}"]')`, 'disabled installed Mods still select With Mods by default');
  assert.equal(await evaluate(`document.querySelectorAll('[data-item]').length`), 1);
  await evaluate(`document.querySelector('[data-ak-filter="status-game"]').click()`);
  await waitFor(`document.querySelector('[data-item="${second}"]')?.textContent.includes('沙地兽')`, 'unmodified summon listed by game name');
  assert.equal(await evaluate(`document.querySelector('[data-ak-filter="status-game"]')?.getAttribute('aria-pressed')`), 'true');
  assert.equal(await evaluate(`document.querySelector('[data-item] strong').textContent`), '流形');
  await waitFor(`!!document.querySelector('.ak-grid-page [data-item]')`, 'visible page mounted');
  assert.ok(await evaluate(`document.querySelectorAll('[data-item]').length < 140 && document.querySelectorAll('.ak-grid-page').length > 5`));
  await captureUI('summons.png');
  await evaluate(`document.querySelector('[data-ak-filter="section-summons"]').click();document.querySelector('[data-ak-filter="sort-name"]').click()`);
  await evaluate(`document.querySelector('[data-arknights-category="namecards"]').click()`);
  await waitFor(`document.querySelector('[data-ak-filter="status-game"]')?.getAttribute('aria-pressed') === 'true'`, 'empty tab shows game by default');
  await evaluate(`document.querySelector('[data-arknights-category="other"]').click()`);
  await waitFor(`['status-game','section-summons','sort-name'].every(id=>document.querySelector('[data-ak-filter="'+id+'"]')?.getAttribute('aria-pressed') === 'true') && document.querySelectorAll('[data-item]').length === 2`, 'filter, section and sort survive category changes');
  assert.equal(await evaluate(`document.querySelectorAll('.ak-library-filters select').length`), 0);
  await evaluate(`document.querySelector('[data-ak-filter="status-all"]').click()`);
  await waitFor(`document.querySelectorAll('[data-item]').length === 1`, 'filter to installed Mods');
  await evaluate(`document.querySelector('[data-item="${key}"]').click()`);
  await waitFor(`document.querySelector('.mod-view-title')?.textContent === '流形' && document.querySelectorAll('[data-ak-version]').length === 2`, 'single summon detail');
  assert.equal(await evaluate(`document.querySelector('[data-ak-view="whole"]')`), null);
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`!!document.querySelector('[data-ak-filter="status-game"]')`, 'back to the resource grid');
  passed('Summons open as named items, include unmodified game resources and keep long sections virtualized');
};
