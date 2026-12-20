const assert = require('node:assert/strict');

module.exports = async ({ electron, evaluate, waitFor, captureUI, passed, handlers, selectNativeAction }) => {
  const button = id => `document.querySelector('[data-library-category="${id}"]')`;
  const tab = id => evaluate(`${button(id)}.click()`);
  await waitFor(`${button("all")}?.getAttribute('aria-pressed') === 'true' && document.querySelectorAll('.library-section').length >= 4`, 'open grouped library');
  assert.equal(await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').textContent.trim()`), '分类');
  const all = await evaluate(`[...document.querySelectorAll('.library-section')].map(el => el.dataset.resourceCategory)`);
  assert.deepEqual(all, ['characters', 'interface', 'shared', 'utilities']);
  assert.equal(await evaluate(`[...document.querySelectorAll('[data-resource-category="characters"] .character-grid-truncated-text')].some(el => /^(UI|公用|功能)$/.test(el.textContent))`), false);
  const shared = '[data-resource-category="shared"]';
  const threeRows = selector => `(() => {
    const grid = document.querySelector('${selector}');
    return !!grid && grid.children.length === getComputedStyle(grid).gridTemplateColumns.split(' ').length * 3 &&
      new Set([...grid.children].map(item => item.offsetTop)).size === 3;
  })()`;
  const limited = threeRows('[data-resource-category="characters"] .character-grid');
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
  assert.equal(await evaluate(`document.querySelector('.page-subtitle').textContent.trim()`), '2 个分组 · 41 个 Mod');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.card-name span')].map(el => el.textContent).sort()`), ['公用', '模块依赖']);
  await tab('all');
  await waitFor(limited, 'overview is limited again');
  await evaluate(`document.querySelector('.library-heading .category-view-all').click()`);
  await waitFor(`!document.querySelector('.library-section') && document.querySelectorAll('.character-card:not(.add-card)').length >= 42`, 'full character list');
  passed('All limits each responsive grid to three rows and opens full categories with original counts');
  await tab('interface');
  await waitFor(`!!document.querySelector('.character-card[aria-label^="UI，"] .character-more-btn') && !!document.querySelector('.add-card')`, 'interface only');
  await captureUI('categories-ui.png');
  await evaluate(`document.querySelector('.character-card[aria-label^="UI，"]').click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="小地图"]') && document.querySelector('.character-rail-category')?.value === 'interface'`, 'open the exact Mod in its group');
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`${button("interface")}?.getAttribute("aria-pressed") === "true"`, 'restore category');
  await tab('all');
  await waitFor(limited, 'return to All');
  passed('Category filters, direct navigation and returning to the original category work');
  await handlers.get('game:switch')({}, 'endfield');
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('终末地') && !!${button('shared')}`, 'Endfield categories');
  await evaluate(`document.documentElement.setAttribute('data-theme','light');
    [...document.querySelectorAll('.character-toolbar-controls .loader-filter button')].find(b=>b.textContent.trim()==='EFMR').click()`);
  await tab('shared');
  const mods = ['ModularFollow', 'ModularMenuFocus', 'ModularPalette'];
  await waitFor(`document.querySelectorAll('${tiles}').length === 3`, 'one tile per independent dependency folder');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.card-name span')].map(el => el.textContent).sort()`), mods);
  assert.equal(await evaluate(`[...document.querySelectorAll('${tiles}')].every(el => el.classList.contains('is-lit') &&
    el.querySelector('.card-stats-badge')?.textContent === '1/1' && el.querySelector('.character-more-btn'))`), true);
  await captureUI('endfield-shared.png');
  for (const name of mods) {
    await waitFor(`!!document.querySelector('.character-card[aria-label^="${name}，"]')`, 'resource tile ' + name);
    await evaluate(`document.querySelector('.character-card[aria-label^="${name}，"]').click()`);
    await waitFor(`document.querySelector('.mod-detail-name')?.textContent.trim() === '${name}'`, 'open selected detail ' + name);
    assert.deepEqual(await evaluate(`[...document.querySelectorAll('[data-mod-name]')].map(el=>el.dataset.modName)`), [name]);
    assert.equal(await evaluate(`document.querySelectorAll('.character-rail-item').length`), 3);
    await evaluate(`document.querySelector('.character-rail-back').click()`);
    await waitFor(`${button("shared")}?.getAttribute("aria-pressed") === "true" && document.querySelectorAll('${tiles}').length === 3`, 'return to Shared');
  }
  selectNativeAction('category:utilities');
  await evaluate(`document.querySelector('.character-card[aria-label^="ModularPalette，"] .character-more-btn').click()`);
  await waitFor(`document.querySelectorAll('${tiles}').length === 2 && !!${button('utilities')}`, 'move only Palette to utilities');
  await tab('utilities');
  await waitFor(`document.querySelectorAll('${tiles}').length === 1 && !!document.querySelector('[aria-label^="ModularPalette，"]')`, 'independent folder assignment');
  passed('Endfield dependency folders share the character grid, menus, rail and detail view and can change category independently');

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
  await waitFor(`document.querySelector('.mod-view-title')?.textContent === '流形' && !!document.querySelector('[data-ak-view="whole"]')`, 'single summon detail');
  await evaluate(`document.querySelector('[data-ak-view="whole"]').click()`);
  await waitFor(`document.querySelector('[data-subject-mod] strong')?.textContent.includes('召唤物 · 流形')`, 'resolved package label');
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`!!document.querySelector('[data-ak-filter="status-game"]')`, 'back to the resource grid');
  passed('Summons open as named items, include unmodified game resources and keep long sections virtualized');
};
