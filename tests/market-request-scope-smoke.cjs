const assert = require('node:assert/strict');
const path = require('node:path');
module.exports = async ({ evaluate, waitFor, window, passed }) => {
  const requests = [];
  const originalFetch = global.fetch;
  global.fetch = async address => {
    const url = new URL(address);
    requests.push(url.pathname);
    const gameId = url.searchParams.get('gameId') || 'wuthering-waves';
    return new Response(JSON.stringify({ success: true, version: 'scope-v1', marketVersion: 'scope-v1', timestamp: new Date().toISOString(),
      mods: [{ id: 'scope-fixture', name: 'Scope fixture', characterName: '安可', gameId, downloadUrl: 'https://example.invalid/mod.zip' }] }), { headers: { 'content-type': 'application/json' } });
  };
  if (!window.webContents.debugger.isAttached()) window.webContents.debugger.attach('1.3');
  await window.webContents.debugger.sendCommand('Page.enable');
  const script = await window.webContents.debugger.sendCommand('Page.addScriptToEvaluateOnNewDocument', { source: `
    const polls = new Map(); const requests = []; let timerId = -100;
    const originalSetTimeout = window.setTimeout.bind(window), originalClearTimeout = window.clearTimeout.bind(window);
    window.setTimeout = (callback, delay, ...args) => {
      if (String(callback).includes('marketPoll')) { const id = timerId--; polls.set(id, callback); return id; }
      return originalSetTimeout(callback, delay, ...args);
    };
    window.clearTimeout = id => { polls.delete(id); originalClearTimeout(id); };
    document.hasFocus = () => true;
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'visible' });
    window.fetch = async address => {
      const pathname = new URL(address, location.href).pathname; requests.push(pathname);
      const data = ['/api/announcements', '/api/blocks'].includes(pathname)
        ? { success: true, announcements: [{ id: 'retired-announcement', title: 'REMOTE_OPERATIONS_FIXTURE' }], blocks: [{ id: 'retired-banner', type: 'banner', title: 'REMOTE_OPERATIONS_FIXTURE', config: { linkUrl: 'https://example.invalid/promotion' } }] }
        : { success: true, versions: [], popular: [], likedModIds: [], counts: {} };
      return new Response(JSON.stringify(data), { headers: { 'content-type': 'application/json' } });
    };
    window.__marketScope = { polls, requests };
  ` });
  const pause = () => new Promise(resolve => setTimeout(resolve, 1200));
  async function selectSource(source) {
    await waitFor(`!!document.querySelector('.mod-download-source-option[data-source="${source}"]')`, 'source menu');
    await evaluate(`document.querySelector('.mod-download-source-option[data-source="${source}"]').click()`);
    await waitFor(`document.querySelector('.mod-download-provider:not([hidden])')?.dataset.source === '${source}'`, 'source ' + source);
  }
  async function expectQuiet(label) {
    const mainCount = requests.length;
    const rendererCount = await evaluate('window.__marketScope.requests.length');
    await pause();
    assert.equal(requests.length, mainCount, label + ': main must not request');
    assert.equal(await evaluate('window.__marketScope.requests.length'), rendererCount, label + ': renderer must not request');
    assert.equal(await evaluate('window.__marketScope.polls.size'), 0, label + ': polling stopped');
  }
  try {
    await window.loadFile(path.join(process.resourcesPath, 'app/out/renderer/index.html'));
    await waitFor(`!!document.querySelector('.nav-item[aria-label="Mod 下载"]')`, 'scope test loaded');
    await expectQuiet('startup on character list');
    assert.deepEqual(requests, []);
    assert.deepEqual(await evaluate('window.__marketScope.requests'), []);
    // The QAQR market source was retired from Mod 下载 in 7c644c4 (Kemono is the default source now).
    // Its request/poll wiring still exists in App.jsx and preload, so guard that it never wakes up.
    await evaluate(`document.querySelector('.nav-item[aria-label="Mod 下载"]').click()`);
    await waitFor(`document.querySelector('.mod-download-provider:not([hidden])')?.dataset.source === 'kemono'`, 'Mod 下载 opens on Kemono');
    assert.equal(await evaluate(`!!document.querySelector('.mod-download-source-option[data-source="qaqm"], .mod-download-provider[data-source="qaqm"]')`), false, 'QAQR market source stays retired');
    await expectQuiet('Mod 下载 opened');
    assert.equal(await evaluate(`!!document.querySelector('.announcements-area, .dynamic-blocks-area') || document.body.textContent.includes('REMOTE_OPERATIONS_FIXTURE')`), false);
    passed('Mod 下载 has no QAQR market source and does not request or render remote announcements and banners');
    await selectSource('pawchive');
    await expectQuiet('Pawchive selected');
    await evaluate(`window.api.gameSwitch('zzz')`);
    await waitFor(`document.querySelector('.game-selector-trigger').textContent.includes('绝区零')`, 'game changed on Mod 下载');
    await expectQuiet('game change on Mod 下载');
    await selectSource('kemono');
    await expectQuiet('back to Kemono');
    await evaluate(`document.querySelector('.topbar-settings').click()`);
    await waitFor(`!!document.querySelector('.settings-view')`, 'leave downloads');
    await expectQuiet('settings page');
    assert.deepEqual(requests, [], 'main never requests the QAQR market');
    assert.deepEqual(await evaluate('window.__marketScope.requests'), [], 'renderer never requests the QAQR market');
    passed('QAQR request scope: no market request or poll at startup, on any Mod 下载 source, on game change or after leaving the page');
  } finally {
    global.fetch = originalFetch;
    await window.webContents.debugger.sendCommand('Page.removeScriptToEvaluateOnNewDocument', { identifier: script.identifier });
  }
};
