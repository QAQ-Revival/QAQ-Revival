const assert = require('node:assert/strict');

module.exports = async ({ evaluate, waitFor, captureUI, passed, handlers, selectNativeAction }) => {
  const button = id => `document.querySelector('[data-library-category="${id}"]')`;
  const tab = id => evaluate(`${button(id)}.click()`);
  await waitFor(`${button("all")}?.getAttribute('aria-pressed') === 'true' && document.querySelectorAll('.library-section').length >= 4`, 'open grouped library');
  assert.equal(await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').textContent.trim()`), '分类');
  const all = await evaluate(`[...document.querySelectorAll('.library-section')].map(el => el.dataset.resourceCategory)`);
  assert.deepEqual(all, ['characters', 'interface', 'shared', 'utilities']);
  assert.equal(await evaluate(`[...document.querySelectorAll('[data-resource-category="characters"] .character-grid-truncated-text')].some(el => /^(UI|公用|功能)$/.test(el.textContent))`), false);
  const shared = '[data-resource-category="shared"]';
  const twoRows = selector => `(() => {
    const grid = document.querySelector('${selector}');
    return !!grid && grid.children.length === getComputedStyle(grid).gridTemplateColumns.split(' ').length * 2 &&
      new Set([...grid.children].map(item => item.offsetTop)).size === 2;
  })()`;
  const limited = twoRows('[data-resource-category="characters"] .character-grid');
  await waitFor(limited, 'two rows in a long category');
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
  passed('All limits each responsive grid to two rows and opens full categories with original counts');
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
};
