// The enhancement page over a made-up card and driver: nothing here reads or writes the real NVIDIA profile.
const assert = require('node:assert/strict');
const { ipcMain } = require('electron');

module.exports = async function enhanceSmoke({ page, evaluate, waitFor, captureUI, passed }) {
  const profile = { model: 'inherit', quality: 'inherit', frames: 'inherit', global: { model: 'l', quality: 'game', frames: 'game' } };
  const injection = {
    available: true, kind: 'loader', enabled: false, blocked: null, neuralBlocked: null, model: { path: 'x', version: '310.8.0.0' }, lastRun: null,
    settings: { upscaler: 'dlss', neural: false, strength: 1, colour: 1, scale: 0.5 }
  };
  const view = () => ({
    success: true, gameId: 'endfield', files: { upscaling: true, frameGeneration: true }, injection,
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
    }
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
  await captureUI('enhance-xess-neural.png');
  await evaluate(`${neural}.click()`);
  await waitFor(`!${neural}.checked && !${neural}.disabled`, 'DLSS 5 off');
  await evaluate(`${option('upscaler', 'dlss')}.click()`);
  await waitFor(`!!${control('model')} && !${dialog}`, 'back to DLSS without a question');
  assert.deepEqual(changes.slice(1), [{ upscaler: 'xess' }, { neural: true }, { neural: false }, { upscaler: 'dlss' }]);
  passed('Picture enhancement is grouped by upscaling, frame generation and DLSS 5, and explains the risk once before a DLL is needed');
};
