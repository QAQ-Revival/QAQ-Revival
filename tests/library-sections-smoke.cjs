const assert = require('node:assert/strict');

module.exports = async ({ evaluate, waitFor, captureUI, passed }) => {
  const button = id => `document.querySelector('[data-library-category="${id}"]')`;
  const tab = id => evaluate(`${button(id)}.click()`);
  await waitFor(`${button("all")}?.getAttribute('aria-pressed') === 'true' && document.querySelectorAll('.library-resource').length === 3`, 'open grouped library');
  assert.equal(await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').textContent.trim()`), '分类');
  const all = await evaluate(`[...document.querySelectorAll('.library-section')].map(el => el.dataset.resourceCategory)`);
  assert.deepEqual(all, ['interface', 'shared', 'utilities']);
  assert.equal(await evaluate(`[...document.querySelectorAll('.character-grid-truncated-text')].some(el => /^(UI|公用|功能)$/.test(el.textContent))`), false);
  await captureUI('categories-all.png');
  passed('All groups separates character cards from interface, shared and utility Mods');
  await tab('characters');
  await waitFor(`!document.querySelector('.library-section') && !!document.querySelector('.character-card:not(.add-card)')`, 'characters only');
  await tab('interface');
  await waitFor(`document.querySelector('.library-resource')?.textContent.includes('小地图') && !document.querySelector('.character-card')`, 'interface only');
  await captureUI('categories-ui.png');
  await evaluate(`document.querySelector('.library-resource').click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="小地图"]') && document.querySelector('.character-rail-category')?.value === 'interface'`, 'open the exact Mod in its group');
  await evaluate(`document.querySelector('.character-rail-back').click()`);
  await waitFor(`${button("interface")}?.getAttribute("aria-pressed") === "true"`, 'restore category');
  await tab('all');
  await waitFor(`document.querySelectorAll('.library-resource').length === 3`, 'return to All');
  passed('Category filters, direct navigation and returning to the original category work');
};
