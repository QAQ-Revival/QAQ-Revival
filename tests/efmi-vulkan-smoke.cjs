const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');

// The real runtime card and IPC against a synthetic MI folder. Nothing here is ever launched.
module.exports = async ({ handlers, root, evaluate, waitFor, captureUI, passed }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const xxmi = path.join(root, 'vulkan-XXMI'), efmi = path.join(xxmi, 'EFMI'), loader = path.join(xxmi, 'Resources/Bin/XXMI Launcher.exe');
  const write = (file, value) => { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, value); return file; };
  const official = Buffer.from('Synthetic official runtime, never executed');
  write(loader, fs.readFileSync(process.execPath));
  write(path.join(efmi, 'd3dx.ini'), '[Constants]\n');
  write(path.join(efmi, 'd3d11.dll'), official);
  write(path.join(efmi, 'Mods/kept.ini'), 'keep mod');
  write(path.join(xxmi, 'Resources/Packages/XXMI/d3d11.dll'), official);
  write(path.join(xxmi, 'Resources/Packages/XXMI/Manifest.json'), JSON.stringify({ version: '1.2.2' }));
  const gamePath = write(path.join(root, 'vulkan-game/Endfield.exe'), 'Synthetic game, never executed');
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'secp384r1' });
  write(path.join(xxmi, 'Resources/Security/public_key.der'), publicKey.export({ type: 'spki', format: 'der' }).toString('base64'));
  const signature = crypto.sign('sha256', Buffer.from(os.userInfo().username), privateKey).toString('base64');
  const configFile = write(path.join(xxmi, 'XXMI Launcher Config.json'), JSON.stringify({
    Launcher: { customPreference: 'keep' },
    Importers: { EFMI: { Importer: { importer_folder: efmi, game_folder: path.dirname(gamePath), d3d11_mode_cmd_args: '-force-d3d11' }, Migoto: { unsafe_mode: true, unsafe_mode_signature: signature } } }
  }));
  const argument = () => JSON.parse(fs.readFileSync(configFile, 'utf8')).Importers.EFMI.Importer.d3d11_mode_cmd_args;
  const bundle = path.join(root, 'vulkan-release-fixture/1.2.2-nhd.27');
  const forkDir = path.join(path.dirname(process.execPath), 'local-components/xxmi-runtime-vulkan');
  assert.equal((await call('game:update', { gameId: 'endfield', updates: { modLoaderPath: loader, modFolderPath: path.join(efmi, 'Mods'), gamePath } })).success, true);
  await call('game:switch', 'endfield');
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters' } }))`);
  const page = async id => { await waitFor(`!!document.querySelector('[data-section="${id}"]')`, 'settings page link ' + id); await evaluate(`document.querySelector('[data-section="${id}"]').click()`); await waitFor(`!!document.querySelector('.settings-page[data-page="${id}"]:not([hidden])')`, 'settings page ' + id); };
  await evaluate(`document.querySelector('.topbar-game-settings').click()`);
  await page('loader-components');
  // The backend is switched at the head of the XXMI-Libs card, which lists the runtime of the one in use.
  const card = `document.querySelector('#settings-mi-forks [data-component="runtime"]')`;
  const backend = value => `document.querySelector('#settings-mi-forks [data-component="runtime"] [data-backend-switch] [data-value="${value}"]')`;
  const inUse = value => `${backend(value)}?.getAttribute('aria-pressed') === 'true' && ${card}.querySelector('[data-active-backend]')?.dataset.activeBackend === '${value}' && !${card}.querySelector('.backend-switch .spinner') && ${card}.dataset.backend === '${value}'`;
  const apply = `${card}.querySelector('[data-action="apply-backend"]')`;
  await waitFor(`${inUse('dx11')} && !!${card}.querySelector('[data-channel="official"].is-active')`, 'the runtime card reads its backend');
  assert.equal((await call('efmi:vulkan-status')).enabled, false);
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), official, 'opening settings never installs');
  assert.equal(await evaluate(`!!document.querySelector('[data-section="efmi-vulkan"]')`), false, 'Vulkan has no page of its own');
  assert.equal(await evaluate(`${card}.querySelector('[data-channel="official"]').classList.contains('is-active') && !${card}.querySelector('.settings-checks')`), true, 'on DX11 the card lists the DX11 runtime');
  assert.equal(await evaluate(`${card}.querySelector('.component-actions').firstElementChild.matches('[data-backend-switch]')`), true, 'the switch leads the head of the card');

  const moveTo = `(() => { const pane = document.querySelector('.game-settings-view .system-settings-pane'), section = document.querySelector('#settings-mi-forks'); pane.style.scrollBehavior = 'auto'; pane.scrollTop += section.getBoundingClientRect().top - pane.getBoundingClientRect().top; })()`;
  await evaluate(moveTo);
  await captureUI('efmi-backend-dx11.png');

  await evaluate(`${backend('vulkan')}.click()`);
  await waitFor(`${apply} && !${apply}.disabled`, 'Vulkan preview ready');
  assert.equal(argument(), '-force-d3d11');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), official, 'preview leaves the active DLL alone');
  await captureUI('efmi-vulkan-preview.png');
  await evaluate(`${apply}.click()`);
  await waitFor(inUse('vulkan'), 'Vulkan turns on');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), fs.readFileSync(path.join(forkDir, 'd3d11.dll')));
  assert.equal(argument(), '');
  for (const name of ['dxcompiler.dll', 'dxil.dll', 'SPIRV-Tools-shared.dll']) if (fs.existsSync(path.join(forkDir, name))) assert.deepEqual(fs.readFileSync(path.join(efmi, name)), fs.readFileSync(path.join(forkDir, name)));
  assert.equal(JSON.parse(fs.readFileSync(configFile, 'utf8')).Launcher.customPreference, 'keep');
  assert.equal(fs.readFileSync(path.join(efmi, 'Mods/kept.ini'), 'utf8'), 'keep mod');
  const variant = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"][data-backend="vulkan"] [data-channel="${channel}"]')`;
  const useButton = channel => `document.querySelector('#settings-mi-forks [data-component="runtime"][data-backend="vulkan"] [data-channel="${channel}"] [data-action="use"]')`;
  await waitFor(`${variant('fork')}?.classList.contains('is-active') && !!${useButton('official')} && !${useButton('official')}.disabled`, 'the QAQR build is the default channel');
  assert.equal(await evaluate(`document.querySelectorAll('#settings-mi-forks [data-component="runtime"]').length`), 1, 'one runtime card, whichever backend is in use');
  assert.equal(await evaluate(`${card}.textContent.includes('Vulkan over DX12') && !${card}.querySelector('[data-channel="vulkan"]') && !${card}.querySelector('.settings-checks')`), true, 'the former Vulkan backend is the DX12 bridge');
  await waitFor(`document.querySelector('.launch-button-direct')?.getAttribute('aria-label') === 'Vulkan over DX12 启动'`, 'topbar identifies the bridge');
  await evaluate(moveTo);
  await captureUI('efmi-backend-vulkan.png');

  const forkDll = path.join(path.dirname(process.execPath), 'local-components/xxmi-runtime-vulkan/d3d11.dll');
  await evaluate(`${useButton('official')}.click()`);
  await waitFor(`${variant('official')}.classList.contains('is-active')`, 'an explicit upstream choice remains available');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), fs.readFileSync(path.join(bundle, 'd3d11.dll')));
  await evaluate(`${useButton('fork')}.click()`);
  await waitFor(`${variant('fork')}.classList.contains('is-active')`, 'the QAQR build becomes active');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), fs.readFileSync(forkDll));
  assert.equal((await call('efmi:vulkan-status')).channel, 'fork');
  assert.equal(argument(), '');

  await evaluate(`${backend('vulkan-native')}.click()`);
  await waitFor(`${apply} && !${apply}.disabled && ${card}.textContent.includes('EF-Vulkan-Libs')`, 'native Vulkan preview');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), fs.readFileSync(forkDll), 'preview keeps the bridge');
  assert.equal(await evaluate(`!!${card}.querySelector('[data-channel="fork"],[data-channel="official"]')`), false);
  const nativePage = `document.querySelector('.settings-page[data-page="efmi-native"]')`;
  assert.equal(await evaluate(`!!document.querySelector('[data-section="efmi-native"]')`), false, 'a preview lists no native features page');
  assert.equal(await evaluate(`!!${card}.querySelector('[data-uid-field], [data-native-option], .efmi-runtime-status')`), false, 'the card lists versions only');
  await evaluate(`${apply}.click()`);
  await waitFor(`${inUse('vulkan-native')} && ${card}.querySelector('[data-channel="native"].is-active')`, 'native Vulkan active');
  await waitFor(`document.querySelector('.launch-button-direct')?.getAttribute('aria-label') === 'Vulkan 启动'`, 'native launch label');
  assert.equal(await evaluate(`!!${card}.querySelector('.notice-success')`), true, 'the switch reports its result on the card');
  const nativeDll = path.join(path.dirname(process.execPath), 'local-components/ef-vulkan-libs/d3d11.dll');
  assert.deepEqual(fs.readFileSync(path.join(efmi, 'd3d11.dll')), fs.readFileSync(nativeDll));
  assert.equal(argument(), '');
  await evaluate(moveTo);
  await captureUI('efmi-backend-native.png');

  // Native features, UID visibility and the runtime record have a page of their own while native Vulkan is in use.
  await page('efmi-native');
  const details = `${nativePage}.querySelector('.efmi-runtime-status')`;
  const logFile = path.join(efmi, 'ef-vulkan.log');
  write(logFile, 'EF-Vulkan-Libs ready 0.1.0.90 2cbd8fc161c2\nUID controls requested=7 hidden=7\n' +
    'UID scripts verified=1 unrecognised=0\nscripts=7553 nativeEntries=26 fallbackPacks=0\nUID controls active confirmed=1\n');
  assert.equal(await evaluate(`${details}.open`), false);
  await evaluate(`${details}.querySelector('summary').click()`);
  await waitFor(`${details}.textContent.includes('2cbd8fc161c2') && ${details}.textContent.includes('26 个原生入口')`, 'last loaded runtime and entry count');
  assert.equal(await evaluate(`${details}.textContent.includes('已核实隐藏设置')`), false);
  write(logFile, 'EF-Vulkan-Libs ready 0.1.0.109 7fd445eff015\nUID controls requested=7 hidden=7\n' +
    'UID scripts verified=1 unrecognised=0\nscripts=7553 nativeEntries=26 fallbackPacks=0\n' +
    'UID controls active confirmed=1 seen=7 hiddenReadback=7 restored=0\n');
  await evaluate(`${details}.querySelector('button').click()`);
  await waitFor(`${details}.textContent.includes('已核实隐藏设置') && ${details}.textContent.includes('7fd445eff015')`, 'UID readback on explicit refresh');
  await evaluate(`${details}.scrollIntoView({block:"center"})`);
  await captureUI('efmi-native-runtime.png');
  await evaluate(`${details}.querySelector('summary').click()`);
  passed('The native runtime inspector distinguishes installed and last loaded builds and refreshes UID history');

  const uidFile = path.join(efmi, 'ef-vulkan-uid.ini');
  if ((await call('efmi:vulkan-status')).options) {
    const file = path.join(efmi, 'ef-vulkan-options.ini');
    assert.equal(fs.existsSync(file), false);
    const glow = `${nativePage}.querySelector('[data-native-option="glow"]')`;
    const key = value => `${nativePage}.querySelector('[data-native-option="hud_key"] [data-value="${value}"]')`;
    await waitFor(`${glow}?.checked && !${glow}.disabled`, 'native features loaded');
    await evaluate(`${glow}.click()`);
    await waitFor(`!${glow}.checked && !${key('f7')}.disabled`, 'native glow disabled');
    await evaluate(`${key('f7')}.click()`);
    await waitFor(`${key('f7')}.getAttribute('aria-pressed') === 'true' && !${glow}.disabled`, 'native HUD key selected');
    assert.match(fs.readFileSync(file,'utf8'), /hud_key=f7\r?\nglow=off/);
    if ((await call('efmi:vulkan-status')).options.proportions) {
      const control = `${nativePage}.querySelector('[data-native-option="proportions"]')`;
      await waitFor(`${control}?.checked && !${control}.disabled`, 'character proportions default on');
      await evaluate(`${control}.click()`);
      await waitFor(`!${control}.checked && !${control}.disabled`, 'use default proportions');
      assert.match(fs.readFileSync(file,'utf8'), /proportions=off/);
      passed('Author proportions can be selected independently of native glow and the HUD key');
    }
    await evaluate(`${nativePage}.scrollIntoView({block:'start'})`);
    await captureUI('efmi-native-options.png');
    passed('Native material and HUD controls persist independently without creating UID overrides');
  }
  assert.equal(fs.existsSync(uidFile), false, 'opening the native card leaves UID overrides unset');
  if ((await call('efmi:vulkan-status')).uid) {
    const option = value => `${nativePage}.querySelector('[data-uid-field="menu"] [data-value="${value}"]')`;
    const reset = `${nativePage}.querySelector('[data-action="uid-inherit-all"]')`;
    const inherited = `${nativePage}.querySelectorAll('[data-uid-field] [data-value="inherit"][aria-pressed="true"]').length === 3 && !${reset}`;
    await waitFor(`${inherited} && !${option('hide')}.disabled`, 'three independent UID defaults');
    await evaluate(`${option('hide')}.click()`);
    await waitFor(`${option('hide')}?.getAttribute('aria-pressed') === 'true' && ${reset} && !${reset}.disabled`, 'menu UID saved');
    assert.equal(fs.readFileSync(uidFile, 'utf8').replace(/\r/g, ''), '[uid]\nwatermark=inherit\nmenu=hide\ncard=inherit\n');
    await captureUI('efmi-native-uid.png');
    await evaluate(`${reset}.click()`);
    await waitFor(`${inherited} && !${option('hide')}.disabled`, 'all UID fields returned to the old rules');
    assert.equal(fs.readFileSync(uidFile, 'utf8').replace(/\r/g, ''), '[uid]\nwatermark=inherit\nmenu=inherit\ncard=inherit\n');
    passed('Native Vulkan saves the menu UID independently and restores all three fields together');
    if ((await call('efmi:vulkan-status')).names) {
      const namesFile = path.join(efmi, 'ef-vulkan-names.ini');
      assert.equal(fs.existsSync(namesFile), false);
      const control = `${nativePage}.querySelector('[data-name-field="card"] [data-value="hide"]')`;
      await waitFor(`${control} && !${control}.disabled`, 'nickname controls supported');
      await evaluate(`${control}.click()`);
      await waitFor(`${control}?.getAttribute('aria-pressed') === 'true' && ${reset} && !${reset}.disabled`, 'nickname saved');
      assert.equal(fs.readFileSync(namesFile, 'utf8').replace(/\r/g, ''), '[names]\nmenu=inherit\ncard=hide\n');
      await evaluate(`${reset}.click()`);
      await waitFor(`${inherited} && !${control}.disabled`, 'nickname controls restored');
      assert.equal(fs.readFileSync(namesFile, 'utf8').replace(/\r/g, ''), '[names]\nmenu=inherit\ncard=inherit\n');
      passed('Profile nickname visibility can change without overriding the three UID settings');
    }
  } else {
    assert.equal(await evaluate(`!!${nativePage}.querySelector('[data-uid-field]')`), false, 'older runtime has no UID controls');
  }
  await page('loader-components');
  assert.equal(await evaluate(`!!${card}.querySelector('.notice-success')`), false, 'an action result does not outlive leaving the page');

  await evaluate(`${backend('dx11')}.click()`);
  await waitFor(`${apply} && !${apply}.disabled && !!${card}.querySelector('[data-channel="official"] [data-action="update"]')`, 'inactive DX11 has its own available actions');
  assert.equal(await evaluate(`!!document.querySelector('[data-section="efmi-native"]')`), true, 'the page stays until DX11 is applied');
  assert.equal(argument(), '');
  assert.equal(await evaluate(`!!${card}.querySelector('.is-active, [data-action="use"]')`), false);
  await evaluate(`${apply}.click()`);
  await waitFor(`${inUse('dx11')} && !!${card}.querySelector('[data-channel="official"]')`, 'Vulkan turns off');
  await waitFor(`document.querySelector('.launch-button-direct')?.getAttribute('aria-label') === 'DX11 启动'`, 'topbar launch label returns to DX11 启动');
  assert.equal(await evaluate(`!!document.querySelector('[data-section="efmi-native"]')`), false, 'DX11 lists no native features page');
  assert.equal(argument(), '-force-d3d11');
  for (const name of ['dxcompiler.dll', 'dxil.dll', 'SPIRV-Tools-shared.dll']) assert.equal(fs.existsSync(path.join(efmi, name)), false, name);
  const onDisk = fs.readFileSync(path.join(efmi, 'd3d11.dll'));
  assert.ok(onDisk.equals(official) || onDisk.equals(fs.readFileSync(path.join(path.dirname(process.execPath), 'local-components/xxmi-runtime/d3d11.dll'))));
  assert.equal(onDisk.includes(Buffer.from('extended_rendering', 'utf16le')), false, 'the DX11 build is back');
  await evaluate(moveTo);
  await captureUI('efmi-backend-dx11-again.png');
  passed('Endfield switches DX11, Vulkan over DX12 and native Vulkan independently, preserving Mods and launcher preferences');

  const gameId = 'endfield';
  await call('game-updates:configure', { gameId, enabled: true, region: 'auto' });
  const checked = await call('game-updates:check', { gameId });
  assert.ok(checked.lastCheckedAt);
  await waitFor(`document.querySelector('[data-section="eff-components"] .settings-category-count')?.textContent === '1'`, 'automatic Endfield check includes EFF before the page is opened');
  await evaluate(`document.querySelector('.topbar-update-button').click()`);
  await waitFor(`!!document.querySelector('[data-update="eff-official"] [data-action="details"]')`, 'EFF update in the top bar');
  await evaluate(`document.querySelector('[data-update="eff-official"] [data-action="details"]').click()`);
  await waitFor(`document.querySelector('#settings-eff-components [data-channel="official"] .version-latest')?.textContent.includes('99.0.1')`, 'EFF immediately shows the previously checked version');
  assert.equal((await call('game-updates:state', gameId)).lastCheckedAt, checked.lastCheckedAt);
  await call('game-updates:configure', { gameId, enabled: false, region: 'auto' });
  passed('Automatic Endfield check covers inactive EFF and opens its checked version from the top bar');
};
