const assert = require('node:assert/strict');

module.exports = async ({ evaluate, waitFor, captureUI, passed }) => {
  const button = id => `document.querySelector('[data-library-category="${id}"]')`;
  const tab = id => evaluate(`${button(id)}.click()`);
  await waitFor(`${button("all")}?.getAttribute('aria-pressed') === 'true' && document.querySelectorAll('.library-resource').length > 3`, 'open grouped library');
  assert.equal(await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').textContent.trim()`), '分类');
  const all = await evaluate(`[...document.querySelectorAll('.library-section')].map(el => el.dataset.resourceCategory)`);
  assert.deepEqual(all, ['interface', 'shared', 'utilities']);
  assert.equal(await evaluate(`[...document.querySelectorAll('.character-grid-truncated-text')].some(el => /^(UI|公用|功能)$/.test(el.textContent))`), false);
  const shared = '[data-resource-category="shared"]';
  const twoRows = selector => `(() => {
    const grid = document.querySelector('${selector}');
    return !!grid && grid.children.length === getComputedStyle(grid).gridTemplateColumns.split(' ').length * 2 &&
      new Set([...grid.children].map(item => item.offsetTop)).size === 2;
  })()`;
  const limited = `${twoRows('.character-grid')} && ${twoRows(shared + ' .library-resources')}`;
  await waitFor(limited, 'two rows per category, including shared resources from two directories');
  assert.equal(await evaluate(`document.querySelector('${shared} h2 span').textContent`), '41');
  assert.equal(await evaluate(`document.querySelectorAll('[data-resource-category="interface"] .library-resource').length`), 1);
  await captureUI('categories-all.png');
  await evaluate(`document.querySelector('.character-view').style.width = '540px'`);
  await waitFor(limited, 'overview adapts to a narrower grid');
  await evaluate(`document.querySelector('.character-view').style.removeProperty('width')`);
  await waitFor(limited, 'overview expands to the available columns');
  await evaluate(`document.querySelector('${shared} .category-view-all').click()`);
  await waitFor(`document.querySelectorAll('.library-resource').length === 41`, 'all resources across both directories');
  await tab('all');
  await waitFor(limited, 'overview is limited again');
  await evaluate(`document.querySelector('.library-heading .category-view-all').click()`);
  await waitFor(`!document.querySelector('.library-section') && document.querySelectorAll('.character-card:not(.add-card)').length >= 42`, 'full character list');
  passed('All limits each responsive grid to two rows and opens full categories with original counts');
  await tab('interface');
  await waitFor(`document.querySelector('.library-resource')?.textContent.includes('小地图') && !document.querySelector('.character-card')`, 'interface only');
  await captureUI('categories-ui.png');
  await evaluate(`document.querySelector('.library-resource').click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="小地图"]') && document.querySelector('.character-rail-category')?.value === 'interface'`, 'open the exact Mod in its group');
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`${button("interface")}?.getAttribute("aria-pressed") === "true"`, 'restore category');
  await tab('all');
  await waitFor(limited, 'return to All');
  passed('Category filters, direct navigation and returning to the original category work');
};
