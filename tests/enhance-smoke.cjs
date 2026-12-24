// The enhancement page over a made-up card and driver: nothing here reads or writes the real NVIDIA profile.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { ipcMain, BrowserWindow } = require('electron');
const { DLSS5_PARAMETERS, dlss5Defaults } = require('../app/src/shared/dlss5.mjs');

module.exports = async function enhanceSmoke({ page, evaluate, waitFor, captureUI, passed }) {
  const profile = { model: 'inherit', quality: 'inherit', frames: 'inherit', global: { model: 'l', quality: 'game', frames: 'game' } };
  const injection = {
    available: true, kind: 'loader', enabled: false, blocked: null, neuralBlocked: null, model: { path: 'x', version: '310.8.0.0' }, lastRun: null,
    settings: { upscaler: 'dlss', neural: false, ...dlss5Defaults }, hotkey: { key: 0x75, modifiers: 1 }
  };
  let live = null, finish;
  const view = () => ({
    success: true, gameId: 'endfield', download: { version: '310.9.16', page: 'https://example.test/', active: false }, files: { upscaling: true, frameGeneration: true }, injection,
    driver: { supported: true, gpu: 'NVIDIA GeForce RTX 5080', driver: '621.47', series: 50, maxFrames: 6, profile, error: null }
  });
  const changes = [];
  const handlers = {
    'enhance:status': () => view(),
    'enhance:set-driver': ({ change }) => { changes.push(change); Object.assign(profile, change); return view(); },
    'enhance:set-options': ({ change }) => {
      changes.push(change);
      Object.assign(injection.settings, change);
      injection.enabled = injection.settings.upscaler === 'xess' || injection.settings.neural;
      return view();
    },
    'enhance:live': () => ({ success: true, live }),
    'enhance:set-live': ({ enabled }) => { changes.push({ live: enabled }); live = { ...live, enabled, running: enabled }; return { success: true, injection: { live } }; },
    'enhance:set-hotkey': ({ hotkey }) => { changes.push({ hotkey }); injection.hotkey = hotkey; return view(); },
    'enhance:download-model': () => new Promise(resolve => { finish = () => { injection.model = { path: 'x', version: '310.9.16.0' }; resolve(view()); }; })
  };
  for (const [channel, handler] of Object.entries(handlers)) {
    ipcMain.removeHandler(channel);
    ipcMain.handle(channel, (_, payload) => handler(payload));
  }
  await page('enhance');
  const control = name => `document.querySelector('[data-enhance="${name}"]')`;
  const option = (name, value) => `${control(name)}?.querySelector('[data-value="${value}"]')`;
  const neural = `${control('neural')}.querySelector('input')`;
  const dialog = `document.querySelector('[role=dialog]')`;
  const answer = index => evaluate(`Array.from(${dialog}.querySelectorAll('button')).at(${index}).click()`);
  await waitFor(`${option('upscaler', 'dlss')}?.getAttribute('aria-pressed') === 'true' && !${option('upscaler', 'dlss')}.disabled`, 'the enhancement page');
  // One section per feature, in order, and no word of how it gets into the game.
  assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll('[id^="settings-enhance-"]'), el => el.id.slice(17))`), ['upscaling', 'frames', 'neural']);
  assert.deepEqual(await evaluate(`Array.from(document.querySelector('#settings-enhance-upscaling').querySelectorAll('[data-enhance]'), el => el.dataset.enhance)`), ['upscaler', 'model', 'quality']);
  const edges = await evaluate(`Array.from(document.querySelectorAll('[data-enhance]'), el => Math.round(el.firstElementChild.getBoundingClientRect().right))`);
  assert.equal(new Set(edges).size, 1, 'enhancement controls line up: ' + edges);
  await captureUI('enhance-dlss.png');
  await evaluate(`${option('model', 'k')}.click()`);
  await waitFor(`${option('model', 'k')}.getAttribute('aria-pressed') === 'true' && !${option('model', 'k')}.disabled`, 'DLSS model saved');

  // XeSS asks first. Declining changes nothing.
  await evaluate(`${option('upscaler', 'xess')}.click()`);
  await waitFor(`${dialog}?.textContent.includes('XeSS')`, 'the risk is explained before XeSS');
  await captureUI('enhance-confirm.png');
  await answer(-2);
  await waitFor(`!${dialog} && ${option('upscaler', 'dlss')}.getAttribute('aria-pressed') === 'true'`, 'declined');
  assert.deepEqual(changes, [{ model: 'k' }]);
  await evaluate(`${option('upscaler', 'xess')}.click()`);
  await waitFor(`!!${dialog}`, 'asked again');
  await answer(-1);
  await waitFor(`!${dialog} && ${option('upscaler', 'xess')}.getAttribute('aria-pressed') === 'true' && !${control('model')} && !${control('quality')} && !!${control('frames')}`, 'XeSS leaves only what still applies');
  // The DLL is in already, so DLSS 5 joins without a second question.
  await evaluate(`${neural}.click()`);
  await waitFor(`${neural}.checked && !${neural}.disabled && !${dialog} && document.querySelectorAll('#settings-enhance-neural .settings-range').length === 2`, 'DLSS 5 on with its strengths');
  assert.equal(await evaluate(`document.querySelectorAll('#settings-enhance-neural .enhance-parameter').length`), Object.values(DLSS5_PARAMETERS).filter(item => item.basic).length);
  await captureUI('enhance-xess-neural.png');
  await evaluate(`${neural}.click()`);
  await waitFor(`!${neural}.checked && !${neural}.disabled`, 'DLSS 5 off');
  await evaluate(`${option('upscaler', 'dlss')}.click()`);
  await waitFor(`!!${control('model')} && !${dialog}`, 'back to DLSS without a question');
  assert.deepEqual(changes.slice(1), [{ upscaler: 'xess' }, { neural: true }, { neural: false }, { upscaler: 'dlss' }]);

  // DLSS 5 again, now with the game running: the switch in the game, every value, the key and the newer model.
  await evaluate(`${neural}.click()`);
  await waitFor(`!!${dialog}`, 'asked once more, OptiScaler was out');
  await answer(-1);
  await waitFor(`${neural}.checked && !${neural}.disabled`, 'DLSS 5 back on');
  const press = text => evaluate(`Array.from(document.querySelectorAll('#settings-enhance-neural button')).find(el => el.textContent === ${JSON.stringify(text)}).click()`);
  await evaluate(`document.querySelector('[data-action="download-model"]').click()`);
  await waitFor(`document.querySelector('#settings-enhance-neural').textContent.includes('正在下载')`, 'the download shows');
  finish();
  await waitFor(`document.querySelector('#settings-enhance-neural').textContent.includes('已导入 310.9.16.0') && !document.querySelector('[data-action="download-model"]')`, 'the model is in, with nothing newer to fetch');
  live = { enabled: true, running: true, cost: 2.5, reason: '' };
  await waitFor(`${control('live')}?.querySelector('input').checked && document.querySelector('#settings-enhance-neural').textContent.includes('2.5 毫秒')`, 'the running game reports');
  changes.length = 0;
  await evaluate(`${control('live')}.querySelector('input').click()`);
  await waitFor(`!${control('live')}.querySelector('input').checked && ${neural}.checked`, 'off in the game only');
  await press('展开');
  await waitFor(`document.querySelectorAll('#settings-enhance-neural .enhance-parameter').length === ${Object.keys(DLSS5_PARAMETERS).length}`, 'every value');
  await evaluate(`${option('style', '1')}.click()`);
  await waitFor(`${option('style', '1')}.getAttribute('aria-pressed') === 'true' && !${option('style', '1')}.disabled && document.body.textContent.includes('游戏里立即生效')`, 'applied in the game');
  await captureUI('enhance-live.png');
  await press('更改');
  await waitFor(`document.activeElement?.placeholder === '请按键'`, 'recording');
  await evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { code: 'F8', altKey: true, bubbles: true }))`);
  await waitFor(`document.querySelector('#settings-enhance-neural kbd')?.textContent === 'Alt + F8'`, 'the new shortcut');
  await evaluate(`document.querySelector('.system-settings-pane').scrollTo(0, 99999)`);
  await captureUI('enhance-live-parameters.png');
  assert.deepEqual(changes, [{ live: false }, { style: 1 }, { hotkey: { key: 0x77, modifiers: 2 } }]);
  passed('Picture enhancement is grouped by upscaling, frame generation and DLSS 5, and explains the risk once before a DLL is needed');
  await overlaySmoke(passed);
};

// The panel over the game: dragging a slider reaches the game while it moves, and the game's own key shows up.
async function overlaySmoke(passed) {
  let state = { available: true, live: { enabled: true, running: true, cost: 2.5, reason: '' }, hotkey: { key: 0x75, modifiers: 1 }, settings: { upscaler: 'dlss', neural: true, ...dlss5Defaults } };
  const sent = [];
  const handlers = {
    'overlay-dlss5': () => ({ success: true, ...state }),
    'overlay-dlss5-set': change => {
      sent.push(change);
      const { live, ...values } = change;
      state = { ...state, settings: { ...state.settings, ...values }, live: live === undefined ? state.live : { ...state.live, enabled: live, running: live } };
      return { success: true, ...state };
    }
  };
  for (const [channel, handler] of Object.entries(handlers)) {
    ipcMain.removeHandler(channel);
    ipcMain.handle(channel, (_, payload) => handler(payload));
  }
  const overlay = new BrowserWindow({ show: false, width: 420, height: 720, webPreferences: { preload: path.join(process.resourcesPath, 'app/out/preload/overlay.js'), sandbox: false, contextIsolation: true, offscreen: true } });
  const evaluate = script => overlay.webContents.executeJavaScript(script, true);
  const wait = async (script, label) => {
    for (const end = Date.now() + 8000; Date.now() < end; await new Promise(resolve => setTimeout(resolve, 50))) if (await evaluate(script)) return;
    throw Error('Timed out: ' + label + '\n' + await evaluate(`document.querySelector('#dlss5Body')?.textContent`));
  };
  const input = title => `document.querySelector('#dlss5Body input[aria-label="${title}"]')`;
  try {
    await overlay.loadFile(path.join(process.resourcesPath, 'app/out/renderer/overlay/index.html'));
    await wait(`!document.querySelector('#dlss5Btn').hidden`, 'the button of a game with DLSS 5');
    await evaluate(`document.querySelector('#dlss5Btn').click()`);
    await wait(`${input('游戏内开关')}?.checked && document.querySelector('#dlss5Body').textContent.includes('2.5 毫秒') && document.querySelector('#dlss5Body').textContent.includes('Ctrl + F6')`, 'the state of the game');
    assert.equal(await evaluate(`document.querySelectorAll('#dlss5Body .mod-control-group .mod-control-row').length`), Object.keys(DLSS5_PARAMETERS).length);
    await evaluate(`(async () => { const slider = ${input('细节强度')}; for (let step = 20; step >= 8; step--) { slider.value = step / 20; slider.dispatchEvent(new Event('input')); await new Promise(resolve => setTimeout(resolve, 30)); } })()`);
    await new Promise(resolve => setTimeout(resolve, 250));
    const drag = sent.map(change => change.strength);
    assert.ok(drag.length >= 3 && drag.length <= 8, 'a drag is felt while it moves, without a request per step: ' + drag);
    assert.equal(Math.round(state.settings.strength * 100), 40, 'the last position counts');
    await evaluate(`Array.from(document.querySelectorAll('#dlss5Body button')).find(el => el.textContent === '电影').click()`);
    await wait(`Array.from(document.querySelectorAll('#dlss5Body button')).find(el => el.textContent === '电影').getAttribute('aria-pressed') === 'true'`, 'the style');
    if (process.env.QAQR_TEST_RESULTS) fs.writeFileSync(path.join(process.env.QAQR_TEST_RESULTS, 'overlay-dlss5.png'), (await overlay.webContents.capturePage()).toPNG());
    await evaluate(`${input('游戏内开关')}.click()`);
    await wait(`document.querySelector('#dlss5Body').textContent.includes('已在游戏里关闭')`, 'switched off');
    state = { ...state, live: { ...state.live, enabled: true, running: true } };
    await wait(`${input('游戏内开关')}.checked`, 'the key in the game switched it back');
    await evaluate(`Array.from(document.querySelectorAll('#dlss5Body button')).find(el => el.textContent === '恢复默认参数').click()`);
    await wait(`${input('细节强度')}.value === '1'`, 'defaults');
    assert.deepEqual([state.settings.style, state.settings.strength], [0, 1]);
    state = { ...state, live: null };
    await wait(`${input('游戏内开关')}.disabled && document.querySelector('#dlss5Body').textContent.includes('下次启动生效')`, 'the game ended');
    await evaluate(`document.querySelector('#dlss5Close').click()`);
    assert.equal(await evaluate(`document.querySelector('#dlss5Panel').classList.contains('visible')`), false);
  } finally {
    overlay.destroy();
  }
  passed('The overlay switches and tunes DLSS 5 in the running game and follows its own key');
}
