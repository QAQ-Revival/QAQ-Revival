const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
module.exports = async ({ call, click, evaluate, waitFor, captureUI, root, launchRequests, passed, gameRoot, xxmi }) => {
  const win64 = path.join(gameRoot, 'Client/Binaries/Win64'), wwmi = path.join(xxmi, 'WWMI');
  fs.mkdirSync(win64, { recursive: true }); fs.writeFileSync(path.join(win64, 'Client-Win64-Shipping.exe'), 'Synthetic game, never executed');
  fs.mkdirSync(path.join(wwmi, 'Mods'), { recursive: true }); fs.mkdirSync(path.join(wwmi, 'Core/WWMI'), { recursive: true }); fs.writeFileSync(path.join(wwmi, 'd3dx.ini'), '[Include]\n');
  await call('game:update', { gameId: 'wuthering-waves', updates: { modFolderPath: path.join(wwmi, 'Mods') } });
  // The backend is switched at the head of the runtime card, which lists the runtime of the one in use.
  const card = `document.querySelector('#settings-mi-forks [data-component="runtime"]')`;
  const backend = value => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-backend-switch] [data-value="${value}"]')`;
  const inUse = value => `${backend(value)}?.getAttribute('aria-pressed') === 'true' && !${backend(value)}.disabled && ${card}.dataset.backend === '${value}'`;
  const moveTo = `(() => { const pane = document.querySelector('.game-settings-view .system-settings-pane'), section = document.querySelector('#settings-mi-forks'); pane.style.scrollBehavior = 'auto'; pane.scrollTop += section.getBoundingClientRect().top - pane.getBoundingClientRect().top; })()`;
  await waitFor(inUse('dx11'), 'the runtime card reads its backend');
  assert.equal(await evaluate(`!!document.querySelector('[data-section="wuwa-dx12"]')`), false, 'DX12 has no page of its own');
  assert.equal(await evaluate(`!!document.querySelector('[data-dx12-component]')`), false, 'on DX11 the DX12 components stay out of the way');
  assert.equal(await evaluate(`${card}.querySelector('.component-actions').firstElementChild.matches('[data-backend-switch]')`), true, 'the switch leads the head of the card');
  assert.equal((await call('wuwa:dx12-status')).sources.reshade.source, 'missing');
  assert.equal(fs.existsSync(path.join(win64, 'dxgi.dll')), false, 'opening settings never installs');
  await evaluate(moveTo);
  await captureUI('wuwa-backend-dx11.png');
  await evaluate(`${backend('dx12')}.click()`);
  await waitFor(inUse('dx12'), 'DX12 built-in installation');
  assert.equal(await evaluate(`${card}.dataset.dx12Component === 'addon' && ${card}.nextElementSibling.dataset.dx12Component === 'reshade' && !${card}.querySelector('.settings-checks')`), true, 'on DX12 the add-on takes the runtime card cleanly when ready, and ReShade follows it');
  let state = await call('wuwa:dx12-status');
  assert.equal(state.ready, true); assert.equal(state.sources.reshade.source, 'managed'); assert.equal(state.sources.addon.source, 'managed');
  assert.equal((await call('get-config')).config.games.find(game => game.id === 'wuthering-waves').wuwaDx12Enabled, true);
  const configFile = path.join(root, 'AppData/QAQ-Revival/config.json');
  assert.equal(JSON.parse(fs.readFileSync(configFile)).games.find(game => game.id === 'wuthering-waves').wuwaDx12Enabled, true, 'DX12 switch is saved on disk');
  await waitFor(`document.querySelector('[data-launch-mode="DIRECT"]')?.getAttribute('aria-label') === 'DX12 启动'`, 'DX12 launch label');
  // The page's one check also asks about the DX12 components.
  await click('.settings-page[data-page="loader-components"] [data-action="check-updates"]');
  await waitFor(`document.querySelector('[data-dx12-component="addon"] [data-channel="official"]')?.dataset.status === 'update' && !document.querySelector('[aria-label="更新 wwmi-dx12 本地原版"]').disabled`, 'official updater available', 60000);
  assert.equal(await evaluate(`document.querySelector('[aria-label="更新 ReShade 本地原版"]').disabled`), false);
  await click('[aria-label="更新 wwmi-dx12 本地原版"]');
  await waitFor(`${inUse('dx12')} && document.querySelector('[data-dx12-component="addon"] [data-channel="official"] .version-local').textContent.includes('2026.11.1')`, 'component update installed');
  // A new installation takes the QAQR build, so the upstream update is only kept ready until that build is chosen.
  const updated = () => fs.readFileSync(path.join(win64, 'wwmi_dx12.addon64')).includes(Buffer.from('smoke component update'));
  if ((await call('wuwa:dx12-status')).channel.current === 'fork') {
    assert.equal(updated(), false);
    await click('[data-dx12-component="addon"] [data-channel="official"] [data-action="use"]');
    await waitFor(`document.querySelector('[data-dx12-component="addon"] [data-channel="official"]').classList.contains('is-active') && ${inUse('dx12')}`, 'upstream add-on chosen');
  }
  assert.ok(updated());
  assert.equal((await call('wuwa:dx12-status')).enabled, true);
  await evaluate(moveTo);
  await captureUI('wuwa-backend-dx12.png');
  const requestCount = launchRequests.length;
  await click('[aria-label="DX12 启动"]');
  await waitFor(`!document.querySelector('[aria-label="DX12 启动"]').disabled`, 'DX12 launch request');
  assert.equal(launchRequests.length, requestCount + 1);
  assert.match(launchRequests.at(-1).file, /powershell.exe$/i);
  assert.ok(launchRequests.at(-1).args.some(arg => arg.endsWith('wuwa-dx12-launch.ps1')));
  // Exercise the actual Windows process launcher from Electron, not the UI's mock.
  // The isolated request has no game executable, so only the helper's failure path runs.
  const probe = path.join(root, 'DX12 helper probe'); fs.mkdirSync(probe);
  const probeEngine = path.join(probe, 'Engine.ini'), probeResult = path.join(probe, 'result.json'), probeRequest = path.join(probe, 'request.json');
  fs.writeFileSync(probeEngine, '[SystemSettings]');
  fs.writeFileSync(probeRequest, JSON.stringify({ gameRoot: probe, engine: probeEngine, resultFile: probeResult, arguments: '-dx12', engineReadOnly: false }));
  const helper = launchRequests.at(-1), nativeLauncher = require('../app/out/main/system/launch.cjs').createWindowsLauncher({ isElevated: () => true });
  const helperArgs = [...helper.args]; helperArgs[helperArgs.length - 1] = probeRequest;
  assert.equal((await nativeLauncher.launch(helper.file, helper.cwd, helperArgs, { requireElevation: false })).success, true);
  for (let i = 0; i < 50 && !fs.existsSync(probeResult); i++) await new Promise(resolve => setTimeout(resolve, 100));
  assert.ok(fs.existsSync(probeResult), 'PowerShell must execute the script and write a result');
  assert.equal(JSON.parse(fs.readFileSync(probeResult)).success, false);
  assert.equal(JSON.parse(fs.readFileSync(probeResult)).started, false);
  assert.ok(fs.statSync(probeEngine).mode & 0o200, 'helper restored the writable attribute after failure');
  passed('Native PowerShell helper executes from Electron and reports failures; DX12 selection is persisted to disk');
  assert.ok(fs.readFileSync(path.join(win64, 'wwmi_dx12.ini')).toString('utf16le').includes(wwmi));
  await click('[aria-label="XXMI 启动"]');
  await waitFor(`!document.querySelector('[aria-label="XXMI 启动"]').disabled`, 'XXMI UI still available');
  assert.deepEqual(launchRequests.at(-1).args, []);
  // A user-supplied replacement has no matching ownership hash and must survive disable.
  fs.appendFileSync(path.join(win64, 'dxgi.dll'), '\nuser replacement');
  await evaluate(`[...${card}.querySelectorAll('button')].find(b => b.textContent === '重新检测').click()`);
  await waitFor(`document.querySelector('[data-dx12-component="reshade"]').textContent.includes('用户安装') && ${inUse('dx12')}`, 'the replacement is labelled as user-installed');
  await evaluate(moveTo);
  await captureUI('wuwa-backend-dx12-mixed.png');
  await evaluate(`${backend('dx11')}.click()`);
  await waitFor(inUse('dx11'), 'DX12 deactivated');
  state = await call('wuwa:dx12-status');
  assert.equal(state.sources.reshade.source, 'user'); assert.equal(state.sources.addon.source, 'managed'); assert.equal(state.sources.addon.active, false);
  assert.ok(fs.readFileSync(path.join(win64, 'dxgi.dll')).includes(Buffer.from('user replacement')));
  assert.equal(fs.existsSync(path.join(win64, 'wwmi_dx12.addon64')), false);
  assert.equal(await evaluate(`!!document.querySelector('[data-dx12-component]')`), false, 'back on DX11 the card lists the DX11 runtime again');
  await click('[aria-label="DX11 启动"]');
  await waitFor(`!document.querySelector('[aria-label="DX11 启动"]').disabled`, 'WWMI route restored');
  assert.deepEqual(launchRequests.at(-1).args, ['--nogui', '--xxmi', 'WWMI']);
  passed('DX12 installs verified real packages, updates a simulated new release, labels ownership, routes direct launch, and preserves user replacements when disabled');
};
