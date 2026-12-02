const assert = require('node:assert/strict');
const path = require('node:path');
module.exports = async ({ evaluate, waitFor, captureUI, window, passed }) => {
  const retired = [];
  const likedClientIds = [];
  window.webContents.session.webRequest.onBeforeRequest({ urls: ['http://*/*', 'https://*/*'] }, (request, callback) => {
    const pathname = new URL(request.url).pathname;
    if (/\/api\/(features|skins|supporters|server-support|announcements|blocks)(\/|$)/.test(pathname)) retired.push(request.url);
    const likedRequest = pathname.match(/^\/api\/mods\/liked\/([^/]+)$/);
    if (likedRequest) likedClientIds.push(decodeURIComponent(likedRequest[1]));
    callback({ cancel: true });
  });
  await evaluate(`localStorage.setItem('clientId', 'legacy-client-for-test')`);
  const canonical = (await evaluate('window.api.getConfig()')).config.clientId;
  assert.ok(canonical && canonical !== 'legacy-client-for-test', 'Config provides a distinct canonical client id');
  const openDownloads = async expected => {
    await waitFor(`!!document.querySelector('.nav-item[aria-label="Mod 下载"]')`, 'download navigation');
    await evaluate(`document.querySelector('.nav-item[aria-label="Mod 下载"]').click()`);
    await waitFor(`document.querySelector('.mod-download-provider:not([hidden])')?.dataset.source === ${JSON.stringify(expected)}`, 'remembered source ' + expected);
  };
  await openDownloads('kemono');
  await captureUI('window-titlebar-integrated.png');
  await waitFor(`document.querySelectorAll('.mod-download-source-option').length === 3`, 'source menu');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.mod-download-source-option')].map(el => el.dataset.source)`), ['kemono', 'pawchive', 'gamebanana']);
  await evaluate(`document.querySelector('[data-source="pawchive"].mod-download-source-option').click()`);
  await waitFor(`localStorage.getItem('qaqm.downloadSource') === 'pawchive'`, 'source selection saved');
  await window.loadFile(path.join(process.resourcesPath, 'app/out/renderer/index.html'));
  await openDownloads('pawchive');
  for (const [taskId, task] of Object.entries({
    slow: { status: 'downloading', limited: true, downloadMode: 'standard', speed: 1024, elapsedMs: 20000 },
    denied: { status: 'error', code: 'SPONSOR_REQUIRED', error: '赞助获取高速下载' },
    offline: { status: 'error', code: 'DOWNLOAD_STALLED', error: '下载超时' }
  })) {
    await evaluate(`window.dispatchEvent(new CustomEvent('qaqm:download-task-queued', { detail: ${JSON.stringify({ taskId, name: taskId, ...task })} }))`);
  }
  await waitFor(`document.querySelectorAll('.qaqm-download-item').length === 3`, 'download status UI');
  const downloadText = await evaluate(`document.querySelector('.qaqm-download-list').textContent`);
  assert.doesNotMatch(downloadText, /赞助|高速通道|权益|Plus|支持服务器/);
  assert.match(downloadText, /下载(?:速度)?较慢/);
  assert.match(downloadText, /下载源暂不可用/);
  assert.match(downloadText, /检查网络/);
  assert.deepEqual(retired, []);
  passed('Sources default to Kemono, expose only the active 3 sources and remember selection after restart; retired service requests stay absent, download errors have actionable neutral guidance');
};
