const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

// Endfield with EFF beside EFMI: the filter, the counts and the switches that decide what a launch loads, on the real
// page. EFF is installed from its bundle and off when this starts.
module.exports = async ({ electron, handlers, evaluate, waitFor, captureUI, window, press, launchRequests, passed }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const picture = (width, height, [blue, green, red]) => electron.nativeImage.createFromBitmap(Buffer.alloc(width * height * 4, Buffer.from([blue, green, red, 255])), { width, height }).toPNG();
  const { game } = await call('game:get-settings', 'endfield');
  const efmi = game.modFolderPath, eff = (await call('eff:status')).paths;
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); };
  // Hashes of their own, so that no switch waits for a conflict to be confirmed.
  let hash = 0x10000000;
  const ini = () => `[TextureOverrideTest]\nhash = ${(hash++).toString(16)}\n`;
  write(path.join(efmi, '佩丽卡/日常/mod.ini'), ini());
  write(path.join(efmi, '佩丽卡/日常/preview.png'), picture(1600, 900, [150, 90, 60]));
  write(path.join(efmi, '佩丽卡/DISABLED_围巾与长外套 · 完整版本 · 名字很长也不会挤掉后面的预览图/mod.ini'), ini());
  write(path.join(efmi, '佩丽卡/DISABLED_围巾与长外套 · 完整版本 · 名字很长也不会挤掉后面的预览图/preview.png'), picture(700, 1200, [70, 130, 200]));
  write(path.join(efmi, '佩丽卡/DISABLED_无预览/mod.ini'), ini());
  write(path.join(efmi, '别礼/礼服/mod.ini'), ini());
  write(path.join(eff.mods, '佩丽卡/泳装/mod.ini'), '[Mod]\nformat=3\nid=Swim\n[KeyStyle]\nkey=F7\n');
  write(path.join(eff.mods, '佩丽卡/泳装/preview.png'), picture(2400, 800, [120, 60, 140]));
  write(path.join(eff.mods, '佩丽卡/礼服/mod.ini.effmm-disabled'), '[Mod]\nformat=3\n');
  const text = selector => `document.querySelector(${JSON.stringify(selector)})?.textContent.trim()`;
  const counts = async expected => waitFor(`JSON.stringify([...document.querySelectorAll('.mod-view-titlebar .loader-filter button')].map(button => button.textContent.replace(/\\s+/g, ''))) === ${JSON.stringify(JSON.stringify(expected))}`, 'loader counts ' + expected.join(' '));
  const rows = async expected => waitFor(`JSON.stringify([...document.querySelectorAll('.mod-row')].map(row => row.dataset.modName).sort()) === ${JSON.stringify(JSON.stringify([...expected].sort()))}`, 'rows ' + expected.join(' '));
  const resize = async (width, height) => {
    window.setSize(width, height);
    await waitFor(`innerWidth === ${width}`, 'window ' + width).catch(() => {});
    await evaluate('new Promise(resolve => setTimeout(resolve, 200))');
  };
  const inside = async selector => assert.ok(await evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].every(item => { const r = item.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; })`), selector + ' stays inside the window');
  const long = '围巾与长外套 · 完整版本 · 名字很长也不会挤掉后面的预览图';
  const efmiMods = ['日常', long, '无预览'], effMods = ['泳装', '礼服'];

  // The character list.
  await evaluate(`[...document.querySelectorAll('.nav-item')][0].click()`);
  await waitFor(`!!document.querySelector('.character-grid') || !!document.querySelector('.mod-view-back-btn')`, 'characters page');
  await evaluate(`document.querySelector('.mod-view-back-btn')?.click()`);
  await waitFor(`!!document.querySelector('.character-toolbar-controls .loader-filter')`, 'loader filter in the character list');
  await call('character:refresh').catch(() => {});
  await evaluate(`[...document.querySelectorAll('button')].find(b => b.textContent.trim() === '刷新').click()`);
  const card = name => `document.querySelector('.character-card[aria-label^="${name}，"] .card-stats-badge')?.textContent.replace(/\\s+/g, '')`;
  // EFF is off: its enabled Mod counts on its own page, never under 全部.
  await waitFor(`${card('佩丽卡')} === '1/5' && ${card('别礼')} === '1/1'`, 'a card counts the Mods of all loaders, enabled as a launch loads them');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.character-toolbar-controls .loader-filter button')].map(button => button.textContent.trim())`), ['全部', 'EFMR', 'EFMI', 'EFF']);
  await captureUI('loaders-characters.png');
  await press('.character-toolbar-controls .loader-filter button', 'EFF');
  await waitFor(`${card('佩丽卡')} === '1/2' && !${card('别礼')} && document.querySelectorAll('.character-card[aria-roledescription]').length === 1`, 'EFF shows the characters that have EFF Mods');
  await captureUI('loaders-characters-eff.png');
  await press('.character-toolbar-controls .loader-filter button', 'EFMI');
  await waitFor(`${card('佩丽卡')} === '1/3' && ${card('别礼')} === '1/1'`, 'EFMI counts');
  await resize(1000, 720);
  await inside('.character-toolbar-controls .loader-filter, .character-toolbar-controls .segmented');
  await captureUI('loaders-characters-narrow.png');
  await resize(1440, 960);

  // Pins of both loaders last, however often the list is read.
  for (const modName of ['泳装', '无预览']) assert.equal((await call('pin-mod', { characterName: '佩丽卡', modName, pinned: true })).success, true);
  for (let read = 0; read < 2; read++) assert.deepEqual((await call('get-mods', '佩丽卡')).mods.filter(mod => mod.pinned).map(mod => mod.name), ['无预览', '泳装']);
  for (const modName of ['泳装', '无预览']) await call('pin-mod', { characterName: '佩丽卡', modName, pinned: false });

  // The Mod page shares the choice.
  await evaluate(`document.querySelector('.character-card[aria-label^="佩丽卡，"]').click()`);
  await counts(['全部1/5', 'EFMR0/0', 'EFMI1/3', 'EFF1/2']);
  await rows(efmiMods);
  const rail = `document.querySelector('.character-rail-item[title="佩丽卡"] .character-rail-count')?.textContent.replace(/\\s+/g, '')`;
  await waitFor(`${rail} === '1/3'`, 'the rail counts what is on view');
  await press('.mod-view-titlebar .loader-filter button', '全部');
  await rows([...efmiMods, ...effMods]);
  await waitFor(`${rail} === '1/5'`, 'the rail follows');
  assert.equal(await evaluate(text('.mod-row[data-mod-name="泳装"] .mod-row-loader')), 'EFF');
  assert.equal(await evaluate(text('.mod-row[data-mod-name="日常"] .mod-row-loader')), 'EFMI');
  const measure = name => evaluate(`(() => { const row = document.querySelector('.mod-row[data-mod-name="${name}"]'), image = row.querySelector('.mod-row-thumb'), r = row.getBoundingClientRect(); if (!image) return null; const i = image.getBoundingClientRect(); return { row: r.height, height: i.height, width: i.width, ratio: image.naturalWidth / image.naturalHeight, right: r.right - i.right, after: i.left > row.querySelector('.mod-row-info').getBoundingClientRect().left }; })()`);
  await waitFor(`[...document.querySelectorAll('.mod-row-thumb')].every(image => image.naturalWidth > 0) && document.querySelectorAll('.mod-row-thumb').length === 3`, 'row previews');
  const right = [];
  for (const name of ['日常', long, '泳装']) {
    const size = await measure(name);
    assert.ok(Math.abs(size.height - size.row) < 1, `${name}: the preview is as tall as its row (${size.height}/${size.row})`);
    assert.ok(Math.abs(size.width / size.height - size.ratio) < 0.05 || size.width >= 178, `${name}: the width follows the picture (${size.width}x${size.height})`);
    assert.ok(size.after, name + ': the preview comes after the name');
    right.push(Math.round(size.right));
  }
  assert.equal(new Set(right).size, 1, 'previews share one right edge');
  assert.equal(await measure('无预览'), null);
  await captureUI('loaders-mods.png');

  // Under 全部 the Mods of EFF, which is off, show as off and are switched on EFF's own page.
  const toggleOf = name => `document.querySelector('.mod-row[data-mod-name="${name}"] .mod-toggle-wrap')`;
  await waitFor(`${toggleOf('泳装')}?.matches('.dormant[aria-checked="false"]') && ${toggleOf('日常')}?.matches(':not(.dormant)[aria-checked="true"]')`, 'EFF Mods are dormant under 全部');
  await press('.mod-row[data-mod-name="礼服"] .mod-toggle-wrap');
  await waitFor(`document.querySelector('.toast-info')?.textContent.includes('EFF 已关闭')`, 'a dormant switch says why');
  assert.ok(fs.existsSync(path.join(eff.mods, '佩丽卡/礼服/mod.ini.effmm-disabled')), 'a dormant switch changes nothing');
  await counts(['全部1/5', 'EFMR0/0', 'EFMI1/3', 'EFF1/2']);
  // Switching a Mod of either loader moves the counts at once.
  await press('.mod-row[data-mod-name="无预览"] .mod-toggle-wrap');
  await counts(['全部2/5', 'EFMR0/0', 'EFMI2/3', 'EFF1/2']);
  await waitFor(`${rail} === '2/5'`, 'rail after an EFMI switch');
  await press('.mod-view-titlebar .loader-filter button', 'EFF');
  await rows(effMods);
  await waitFor(`${rail} === '1/2' && ${toggleOf('泳装')}?.matches(':not(.dormant)[aria-checked="true"]')`, 'EFF shows its own switches');
  await press('.mod-row[data-mod-name="礼服"] .mod-toggle-wrap');
  await counts(['全部2/5', 'EFMR0/0', 'EFMI2/3', 'EFF2/2']);
  await waitFor(`${rail} === '2/2' && document.querySelector('.mod-row.selected')?.dataset.modName && document.querySelector('.appearance-section-tab-stats')?.textContent.replace(/\\s+/g, '') === '2/2'`, 'sections and the rail follow EFF');
  await press('.mod-row[data-mod-name="泳装"] .mod-toggle-wrap');
  await counts(['全部2/5', 'EFMR0/0', 'EFMI2/3', 'EFF1/2']);
  // A Mod that arrives while another loader is on view is not hidden from the person who added it.
  write(path.join(efmi, '佩丽卡/新来的/mod.ini'), ini());
  await evaluate(`window.api.getCharacters()`);
  for (const target of electron.BrowserWindow.getAllWindows()) target.webContents.send('mods-changed', { characterName: '佩丽卡', gameId: 'endfield' });
  await rows([...efmiMods, ...effMods, '新来的']);
  await counts(['全部3/6', 'EFMR0/0', 'EFMI3/4', 'EFF1/2']);
  await resize(1000, 720);
  await inside('.mod-view-titlebar > *, .mod-row-thumb, .mod-row-more');
  await captureUI('loaders-mods-narrow.png');
  await resize(1440, 960);
  await evaluate(`document.documentElement.setAttribute('data-theme', 'light')`);
  await captureUI('loaders-mods-light.png');
  await evaluate(`document.querySelector('.view-mode-toggle').click()`);
  await waitFor(`document.querySelectorAll('.mod-gallery-card-name .mod-type-badge').length === 6`, 'gallery cards name the loader');
  await captureUI('loaders-gallery-light.png');
  await evaluate(`document.querySelector('.view-mode-toggle').click(); document.documentElement.setAttribute('data-theme', 'dark')`);
  passed('EFF and EFMI filter the character list and the Mod page with one remembered choice; counts follow every switch; rows end in full-height previews');

  // The switches of both loaders sit in the launch menu and decide what the launch button loads.
  const disabled = path.join(eff.plugin, 'disabled');
  assert.ok(fs.existsSync(disabled), 'EFF is off');
  const files = fs.readdirSync(eff.game), request = path.join(eff.plugin, '.launch-request');
  const loaderReady = setInterval(() => {
    try { fs.writeFileSync(path.join(eff.plugin, 'loader-status.json'), JSON.stringify({ request: fs.readFileSync(request, 'utf8'), state: 'waiting' })); } catch { /* Not requested yet. */ }
  }, 20);
  const direct = '.launch-button-direct';
  const toggle = id => `.launch-loader[data-loader="${id}"] input`;
  const openSwitches = async () => {
    await press('.launch-menu-trigger');
    await waitFor(`document.querySelector('.launch-menu-trigger').getAttribute('aria-expanded') === 'true' && document.querySelector('${toggle('eff')}').getBoundingClientRect().width > 0`, 'launch menu visible before pressing a switch');
  };
  const switches = async (effOn, efmiOn) => waitFor(`document.querySelector('${toggle('eff')}')?.checked === ${effOn} && document.querySelector('${toggle('efmi')}')?.checked === ${efmiOn} && !document.querySelector('${toggle('eff')}').disabled`, `switches EFF ${effOn}, EFMI ${efmiOn}`);
  const modes = async expected => waitFor(`[...document.querySelectorAll('.launch-actions .menu [data-launch-mode]')].map(item => item.dataset.launchMode).join() === '${expected}'`, 'launch modes ' + expected);
  const launched = async expected => {
    const before = launchRequests.length;
    await press(direct);
    // The button turns busy only once the click is handled; a launch has begun when its first request arrives.
    for (let waited = 0; launchRequests.length === before && waited < 5000; waited += 20) await new Promise(resolve => setTimeout(resolve, 20));
    await waitFor(`!document.querySelector('${direct}').disabled && !document.querySelector('.launch-error')`, 'launch finished');
    if (expected) assert.deepEqual(launchRequests.slice(before).map(item => path.basename(item.file)), expected);
    return launchRequests.slice(before);
  };
  try {
    assert.equal(await evaluate(text(direct)), 'DX11 启动');
    await openSwitches();
    await switches(false, true);
    assert.equal(await evaluate(`document.querySelector('.mod-view-titlebar [data-loader="eff"]').classList.contains('is-off')`), true, 'the Mod page shows that EFF is off');
    await modes('XXMI,OFFICIAL');
    await press(toggle('eff'));
    await switches(true, true);
    assert.equal(fs.existsSync(disabled), false);
    await counts(['全部4/6', 'EFMR0/0', 'EFMI3/4', 'EFF1/2']);
    await waitFor(`!document.querySelector('.mod-toggle-wrap.dormant')`, 'EFF Mods wake under 全部');
    // Both loaders on, each with an enabled Mod for the original appearance: the page says which Mods clash where.
    await waitFor(`(text => text?.includes('EFMI：') && text.includes('EFF：礼服'))(document.querySelector('.mod-loader-conflict')?.textContent)`, 'cross-loader notice');
    await captureUI('loaders-launch-both.png');
    await press(toggle('efmi'));
    await switches(true, false);
    await counts(['全部1/6', 'EFMR0/0', 'EFMI3/4', 'EFF1/2']);
    await waitFor(`!document.querySelector('.mod-loader-conflict')`, 'no cross-loader notice while EFMI is off');
    await modes('OFFICIAL');
    assert.equal(await evaluate(text(direct)), 'EFF 启动');
    assert.equal(await evaluate(`document.querySelector('.mod-view-titlebar [data-loader="efmi"]').classList.contains('is-off') && !document.querySelector('.mod-view-titlebar [data-loader="eff"]').classList.contains('is-off')`), true, 'the Mod page follows');
    await captureUI('loaders-launch-eff-only.png');
    await press('.mod-view-title');
    const alone = await launched(['EFFLoader.exe', 'Endfield.exe']);
    assert.deepEqual([alone[1].file, alone[1].args, alone[1].options], [game.gamePath, [], { windowsHide: false }]);
    await openSwitches();
    await press(toggle('eff'));
    await switches(false, false);
    assert.equal(await evaluate(text(direct)), '无 Mod 启动');
    await press('.mod-view-title');
    await launched(['Endfield.exe']);
    await openSwitches();
    await press(toggle('eff'));
    await switches(true, false);
    await press(toggle('efmi'));
    await switches(true, true);
    await press('.mod-view-title');
    assert.equal(await evaluate(text(direct)), 'DX11 启动');
    // XXMI runs under a random name; its folder and arguments identify it.
    const both = await launched(null);
    assert.deepEqual([both.length, path.basename(both[0].file), path.dirname(both[1].file)], [2, 'EFFLoader.exe', path.dirname(game.modLoaderPath)]);
    assert.deepEqual(both[1].args.slice(0, 3), ['--nogui', '--xxmi', 'EFMI']);
    assert.deepEqual(fs.readdirSync(eff.game), files, 'the game folder stays as it was');
  } finally { clearInterval(loaderReady); }
  // The same switch leads EFMI's own settings page, as EFF's does.
  await evaluate(`document.querySelector('.topbar-game-settings').click()`);
  await waitFor(`!!document.querySelector('[data-section="loader-overview"]')`, 'settings');
  await evaluate(`document.querySelector('[data-section="loader-overview"]').click()`);
  const own = `document.querySelector('[aria-label="终末地 EFMI"]')`;
  await waitFor(`${own}?.checked === true && !${own}.disabled`, 'EFMI switch in settings');
  await press('[aria-label="终末地 EFMI"]');
  await waitFor(`${own}.checked === false && !${own}.disabled && ${text(direct)} === 'EFF 启动'`, 'settings switch EFMI off');
  await captureUI('loaders-settings-efmi.png');
  await press('[aria-label="终末地 EFMI"]');
  await waitFor(`${own}.checked === true && !${own}.disabled && ${text(direct)} === 'DX11 启动'`, 'settings switch EFMI on');
  await waitFor(`!!document.querySelector('[data-section="loader-components"]')`, 'back to the settings');
  await evaluate(`document.querySelector('[data-section="loader-components"]').click()`);
  await waitFor(`!!document.querySelector('#settings-mi-forks')`, 'the components page the next check reads');
  passed('EFF and EFMI switch on and off as peers from the launch menu and settings, and every combination launches exactly what is on');
};
