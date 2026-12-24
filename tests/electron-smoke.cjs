const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const { createRequire } = require('node:module');
const runtimeRequire = createRequire(path.join(process.resourcesPath, 'app/package.json'));
const { createImporterReleases, installWuwa, coreFiles, loaderRequest, answerLoader, RUNTIME } = require('./importer-fixture.cjs');
const electron = runtimeRequire('electron');
const { app, BrowserWindow, ipcMain } = electron;
const liveImageFetch = electron.net.fetch.bind(electron.net);
const nativeMenus = [];
let nextNativeMenuAction = null;
// Inspect the real native Menu while avoiding a blocking OS popup in offscreen tests.
electron.Menu.prototype.popup = function (options) {
  nativeMenus.push({ menu: this, options });
  const action = nextNativeMenuAction;
  nextNativeMenuAction = null;
  if (action) {
    const item = this.getMenuItemById(action);
    assert.ok(item?.enabled, 'Native menu action is enabled');
    item.click();
  }
  options.callback?.();
};
const root = process.env.QAQR_TEST_RESULTS;
const hdrPreferences = new Map();
if (process.env.QAQR_SMOKE_SCOPE === 'endfield-hdr') {
  runtimeRequire('./out/main/games/endfield/hdr-windows.cjs').createWindowsHdrPreferences = () => ({
    read: async game => ({ app: hdrPreferences.get(game) ?? null, global: 'AutoHDREnable=1;' }),
    write: async (game, value) => { if (value === null) hdrPreferences.delete(game); else hdrPreferences.set(game, value); }
  });
}
const profile = process.env.QAQR_USER_DATA;
const mods = path.join(root, 'WWMI/Mods'), endfield = path.join(root, 'EFMI/Mods');
const officialLauncher = path.join(root, 'official', 'launcher.exe');
const fixerExe = path.join(root, "独立修复器 & Tester's tool.exe");
const replacementFixerExe = path.join(root, '另一个修复器.exe');
const attachmentRequests = [], externalLinks = [];
const softwareUpdateRequests = [];
let softwareReleaseVersion = require('../app/package.json').version;
const attachmentZip = new (runtimeRequire('adm-zip'))();
attachmentZip.addFile('FixtureMod/mod.ini', Buffer.from('[TextureOverrideFixture]\nhash = 12345678\n'));
const attachmentBytes = attachmentZip.toBuffer();
const protectedNormal = 'https://mega.nz/folder/AbcdEF12#' + Buffer.alloc(16, 7).toString('base64url');
const protectedSalt = Buffer.alloc(32, 3), protectedDerived = crypto.pbkdf2Sync('smoke-password', protectedSalt, 100000, 64, 'sha512');
const protectedData = Buffer.concat([Buffer.from([2, 0]), Buffer.from('AbcdEF12', 'base64url'), protectedSalt, Buffer.from(Buffer.alloc(16, 7).map((b,i)=>b ^ protectedDerived[i]))]);
const protectedLink = 'https://mega.nz/#P!' + Buffer.concat([protectedData, crypto.createHmac('sha256', protectedDerived.subarray(32)).update(protectedData).digest()]).toString('base64url');
fs.mkdirSync(profile, { recursive: true });
fs.mkdirSync(path.dirname(officialLauncher), { recursive: true });
fs.writeFileSync(officialLauncher, 'Synthetic official launcher, never executed');
fs.writeFileSync(fixerExe, 'Synthetic fixer, never executed');
fs.writeFileSync(replacementFixerExe, 'Synthetic replacement fixer, never executed');
app.setPath('userData', profile);
app.setPath('sessionData', profile);
app.disableHardwareAcceleration();
function fixture(relative, contents = '[TextureOverrideTest]\nhash = 12345678\n') {
  const file = path.join(mods, relative);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, contents);
}
fixture('安可/DISABLED_测试模组/mod.ini');
fixture('洛瑟菈/已有模组/mod.ini');
if (process.env.QAQR_SMOKE_SCOPE === 'library-sections') {
  fixture('UI/DISABLED_小地图/mod.ini');
  fixture('公用/公共材质/mod.ini');
  fixture('功能/辅助设置/mod.ini');
  fixture('武器/_cover.png', 'cover');
  fixture('滑翔翼/DISABLED_云海/mod.ini');
  for (const name of ['ModularFollow', 'ModularMenuFocus', 'ModularPalette']) {
    const folder = path.join(root, 'data/EFMR/Mods', name, name);
    fs.mkdirSync(folder, { recursive: true });
    fs.writeFileSync(path.join(folder, 'mod.ini'), '[TextureOverrideTest]\nhash = 12345678\n');
  }
  for (let i = 0; i < 40; i++) {
    fixture(`演示角色${i}/DISABLED_样本/mod.ini`);
    fixture(`${i % 2 ? '公用' : '模块依赖'}/DISABLED_共享组件${i}/mod.ini`);
  }
}
fs.mkdirSync(path.join(mods, '女主'), { recursive: true });
fs.mkdirSync(path.join(endfield, '佩丽卡/测试模组'), { recursive: true });
fs.writeFileSync(path.join(endfield, '佩丽卡/测试模组/mod.ini'), '[TextureOverrideTest]\nhash = 12345678\n');
fs.writeFileSync(path.join(profile, 'config.json'), JSON.stringify({
  activeGameId: 'wuthering-waves', modsPath: mods, compatibilityMode: true, compatibilityLevel: 'strong',
  persistBridgeEnabled: false, closeBehavior: 'exit', serverUrl: 'http://127.0.0.1:9',
  independentFixerPaths: { 'wuthering-waves': path.join(root, 'missing-fixer.exe'), endfield: path.join(root, 'missing-endfield-fixer.exe') },
  games: [
    { id: 'wuthering-waves', name: '鸣潮', shortName: '鸣潮', modFolderPath: mods, officialLauncherPath: path.join(root, 'missing-official', 'launcher.exe'), launchMode: 'WWMI', supportedLaunchModes: ['WWMI'] },
    { id: 'endfield', name: '明日方舟终末地', shortName: '终末地', modFolderPath: endfield, officialLauncherPath: officialLauncher, launchMode: 'EFMI', supportedLaunchModes: ['EFMI'],
      ...(process.env.QAQR_SMOKE_SCOPE === 'library-sections' ? { primaryLoader: 'efmr' } : {}) },
    ...(process.env.QAQR_SMOKE_SCOPE === 'hidden-characters' ? [{ id: 'neverness-to-everness', name: '异环', shortName: '异环',
      gamePath: path.join(root, 'nte-game', 'NTELauncher.exe'), modFolderPath: path.join(root, 'nte-mods'),
      launchMode: 'PAK', supportedLaunchModes: ['PAK'] }] : [])
  ]
}));
if (process.env.QAQR_SMOKE_SCOPE === 'persist') require('./persist-smoke.cjs').prepare({ profile, mods, endfield });
if (process.env.QAQR_SMOKE_SCOPE === 'xxmi') require('./xxmi-smoke.cjs').prepare({ profile, root });
// Background checks are covered by game-updates-smoke; no other scope starts one.
fs.writeFileSync(path.join(profile, 'game-updates.json'), JSON.stringify({ games: Object.fromEntries(
  ['wuthering-waves', 'endfield', 'genshin-impact', 'zzz', 'honkai-star-rail', 'arknights', 'neverness-to-everness', 'silver-palace', 'azur-promilia'].map(id => [id, { enabled: false, region: 'auto' }])
) }));
if (process.env.QAQR_SMOKE_SCOPE === 'translation') {
  fs.writeFileSync(path.join(profile, 'hotkeys.json'), JSON.stringify({
    '安可/GroupedMod': { version: 8, scanned: true, hotkeys: [{ description: 'old merged cache', keys: ['8'] }] }
  }));
}
// This smoke test exercises the real Electron main, preload, React DOM and filesystem
// with synthetic data. Keep windows hidden and external network calls offline.
const offscreenElectron = Object.create(electron);
Object.defineProperty(offscreenElectron, 'BrowserWindow', { value: new Proxy(BrowserWindow, {
  construct(Target, [options]) {
    return new Target({ ...options, show: false, webPreferences: { ...options.webPreferences, offscreen: true, backgroundThrottling: false } });
  }
}) });
runtimeRequire.cache[runtimeRequire.resolve('electron')].exports = offscreenElectron;
BrowserWindow.prototype.show = function () {};
BrowserWindow.prototype.focus = function () {};
app.on('browser-window-created', (_, createdWindow) => createdWindow.webContents.setBackgroundThrottling(false));
electron.dialog.showMessageBox = async () => ({ response: 1 });
electron.dialog.showErrorBox = (title, content) => console.error(title, content);
electron.shell.openExternal = async url => { externalLinks.push(url); };
const trashedPaths = [];
electron.shell.trashItem = async target => {
  trashedPaths.push(target);
  fs.rmSync(target, { recursive: true, force: true });
};
const fixerSelections = [];
let nextFixerSelection = { canceled: false, filePaths: [fixerExe] };
electron.dialog.showOpenDialog = async (_window, options) => {
  fixerSelections.push(options);
  return nextFixerSelection;
};
const { EventEmitter } = require('node:events');
const retiredMainRequests = [];
global.fetch = async address => {
  if (/\/api\/(heartbeat|skins|features|server-support|games\/tutorial-urls)(\/|$)/.test(new URL(address).pathname)) retiredMainRequests.push(address);
  throw new Error('Smoke test is offline');
};
const pawMegaFolder = 'https://mega.nz/folder/AbcdEF12#' + 'a'.repeat(22);
const pawCreators = [{ id: '123', service: 'patreon', name: 'Moonholder · 测试作者', updated: 1786440000, favorited: 1234 },
  { id: '123', service: 'fanbox', name: 'Moonholder · 测试作者', updated: 1786440000, favorited: 500 },
  ...Array.from({ length: 26 }, (_, i) => ({ id: String(200 + i), service: i % 2 ? 'fanbox' : 'patreon', name: `创作者 ${i + 1}`, updated: 1786400000 - i * 86400, favorited: 560 - i * 10 }))];
const pawPosts = Array.from({ length: 51 }, (_, i) => ({ id: String(1000 - i), user: '123', service: 'patreon',
  title: `历史模组 ${i}`, content: '<p>用于界面验证的测试内容。</p>', published: '2026-08-11T00:25:35', edited: '2026-08-11T00:25:35', attachments: [] }));
pawPosts[0].file = { name: '晨光预览.png', path: '/smoke/cover.png' };
pawPosts[0].attachments = [pawPosts[0].file, { name: '细节预览.png', path: '/smoke/detail.png' }, { name: 'mod.zip', path: '/smoke/mod.zip' }];
pawPosts[0].content = '<p>用于界面验证的测试内容。</p><img src="/data/smoke/inline.png"><img src="javascript:window.pawXss=true"><p>' + protectedLink + '</p>';
const kemonoPosts = [{ ...pawPosts[0], title: 'Kemono 测试 MOD' }];
let pawOffline = false;
let delayedPost = '';
let catalogRequests = 0, catalogOffline = false;
const characterImageRequests = [];
const characterImageBytes = electron.nativeImage.createFromBitmap(Buffer.from([0x70, 0x90, 0xe0, 0xff]), { width: 1, height: 1 }).toPNG();
let characterImagesOffline = false;
const importerReleases = createImporterReleases(runtimeRequire);
electron.net.fetch = async (address, options = {}) => {
  const importerRelease = importerReleases.respond(address);
  if (importerRelease) return importerRelease;
  if (String(address) === 'https://api.github.com/repos/ssice-a/EFF/releases?per_page=10') {
    return Response.json([{ tag_name: 'v99.0.1', assets: [{ name: 'EFF_v99.0.1_dll.zip', digest: 'sha256:' + 'b'.repeat(64), size: 1 }] }]);
  }
  // Later than any ReShade the manager ships, so the update stays on offer whatever is bundled.
  if (String(address) === 'https://reshade.me/') return new Response('<a href="/downloads/ReShade_Setup_99.0.0_Addon.exe">Full add-on support</a>');
  if (String(address).startsWith('https://api.github.com/repos/lekarsenten/wwmi-dx12/') || String(address) === 'https://github.com/lekarsenten/wwmi-dx12/releases/download/v2026.11.1/wwmi-dx12-2026.11.1.zip') {
    // A synthetic future release exercises the updater without any live download or execution.
    const zip = new (runtimeRequire('adm-zip'))(path.join(path.dirname(process.execPath), 'local-components/wwmi-dx12/wwmi-dx12-2026.10.3.zip'));
    zip.updateFile('wwmi_dx12.addon64', Buffer.concat([zip.readFile('wwmi_dx12.addon64'), Buffer.from('smoke component update')]));
    const bytes = zip.toBuffer(), url = 'https://github.com/lekarsenten/wwmi-dx12/releases/download/v2026.11.1/wwmi-dx12-2026.11.1.zip';
    return String(address) === url ? new Response(bytes) : Response.json({ tag_name: 'v2026.11.1', assets: [{ name: 'wwmi-dx12-2026.11.1.zip', browser_download_url: url, digest: 'sha256:' + crypto.createHash('sha256').update(bytes).digest('hex') }] });
  }
  const url = new URL(address);
  if (options.redirect === 'manual' && ['api.encore.moe', 'enka.network', 'raw.githubusercontent.com', 'web.hycdn.cn', 'wiki.mysqil.com', 'static.wikia.nocookie.net'].includes(url.hostname)) {
    characterImageRequests.push(url.href);
    if (characterImagesOffline) throw Error('Synthetic character images offline');
    return new Response(characterImageBytes, { headers: { 'Content-Type': 'image/png' } });
  }
  if (url.href === 'https://api.github.com/repos/QAQ-Revival/QAQ-Revival/releases/latest') {
    softwareUpdateRequests.push(options);
    return new Response(JSON.stringify({ tag_name: 'v' + softwareReleaseVersion, html_url: 'https://github.com/QAQ-Revival/QAQ-Revival/releases/tag/v' + softwareReleaseVersion,
      published_at: '2026-10-06T00:00:00Z', draft: false, prerelease: false, body: 'Smoke update fixture' }), { headers: { 'content-type': 'application/json' } });
  }
  if (['file.pawchive.pw', 'n3.kemono.cr'].includes(url.hostname) && url.pathname === '/data/smoke/mod.zip') {
    attachmentRequests.push(url.href);
    return new Response(attachmentBytes, { headers: { 'content-type': 'application/zip', 'content-length': String(attachmentBytes.length) } });
  }
  if (url.origin === 'https://api.encore.moe') {
    catalogRequests++;
    if (catalogOffline) throw Error('Synthetic catalog offline');
    return new Response(JSON.stringify({ roleList: ['安可', '今汐', '吟霖', '散华', '在线新增角色'].map((Name, index) => ({ Id: index, Name, RoleHeadIcon: 'https://api.encore.moe/example.webp' })) }), { headers: { 'content-type': 'application/json' } });
  }
  if (!['https://pawchive.pw', 'https://kemono.cr'].includes(url.origin)) throw new Error('Smoke test is offline');
  if (url.origin === 'https://kemono.cr') {
    let data;
    if (url.pathname.endsWith('/creators')) data = [{ ...pawCreators[0], name: 'Kemono 测试作者' }];
    else if (url.pathname.endsWith('/profile')) data = { ...pawCreators[0], name: 'Kemono 测试作者' };
    else if (url.pathname.includes('/post/')) data = { post: kemonoPosts[0], attachments: kemonoPosts[0].attachments.map(file => ({ ...file, server: 'https://n3.kemono.cr' })) };
    else data = url.pathname.includes('/user/') ? { results: kemonoPosts, props: { count: 1 } } : { posts: kemonoPosts, count: 1 };
    return new Response(JSON.stringify(data), { headers: { 'content-type': 'text/css; charset=utf-8' } });
  }
  if (pawOffline) return new Response('{}', { status: 503, headers: { 'content-type': 'application/json' } });
  const endpoint = url.pathname.replace('/api/v1', '');
  let data;
  if (endpoint === '/creators') data = pawCreators;
  else if (endpoint.endsWith('/profile')) data = pawCreators.find(author => endpoint === `/${author.service}/user/${author.id}/profile`);
  else if (endpoint.includes('/post/')) {
    data = pawPosts.find(post => endpoint.endsWith('/' + post.id));
    if (data?.id === delayedPost) await new Promise(resolve => setTimeout(resolve, 350));
  }
  else {
    const identity = /^\/([^/]+)\/user\/([^/]+)$/.exec(endpoint);
    data = pawPosts.slice(Number(url.searchParams.get('o') || 0), Number(url.searchParams.get('o') || 0) + 50)
      .map(post => identity ? { ...post, service: identity[1], user: identity[2] } : post);
  }
  return new Response(JSON.stringify(data), { headers: { 'content-type': 'application/json' } });
};
for (const module of ['node:http', 'node:https']) {
  const network = require(module);
  network.request = () => {
    const request = new EventEmitter();
    request.write = () => true;
    request.end = () => process.nextTick(() => request.emit('error', new Error('Smoke test is offline')));
    request.setTimeout = () => request;
    request.setHeader = () => {};
    request.destroy = () => {};
    return request;
  };
  network.get = (...args) => { const req = network.request(...args); req.end(); return req; };
}
const handlers = new Map();
const register = ipcMain.handle.bind(ipcMain);
ipcMain.handle = (name, fn) => { handlers.set(name, fn); register(name, fn); };
const checks = [];
const launchRequests = [];
const revivalRequests = [];
const revivalChildren = [];
fs.writeFileSync(path.join(profile, 'market-download-settings.json'), JSON.stringify({ cacheDir: path.join(root, 'download-cache') }));
const revivalModulePath = runtimeRequire.resolve('./out/main/market/mega/task-manager.cjs');
const revivalModule = runtimeRequire(revivalModulePath);
runtimeRequire.cache[revivalModulePath].exports = { ...revivalModule,
  registerRevivalIpc: options => revivalModule.registerRevivalIpc({ ...options,
    spawn: (file, args, options) => {
      const { PassThrough } = require('node:stream');
      const child = new EventEmitter(); child.stdin = new PassThrough(); child.stdout = new PassThrough(); child.stderr = new PassThrough(); child.requests = [];
      child.progress = data => child.stdout.write(JSON.stringify(data) + '\n'); child.kill = () => child.emit('close');
      child.stdin.on('data', bytes => {
        const request = JSON.parse(bytes.toString());
        child.requests.push(request);
        if (request.url) { revivalRequests.push({ file, args, options, ...request }); child.progress({ status: 'downloading', downloaded: 1048576, total: 5242880, percent: 20, currentFile: 'SubA/测试模组.zip', filesCompleted: 0, filesTotal: 2 }); }
        else if (request.action === 'pause') child.progress({ status: 'paused' });
        else if (request.action === 'resume') child.progress({ status: 'downloading', percent: 40 });
        else if (request.action === 'cancel') { child.progress({ status: 'canceled' }); child.kill(); }
      });
      revivalChildren.push(child);
      process.nextTick(() => child.emit('spawn')); return child;
    } })
};
let launchFailure = false;
let fixerLaunchFailure = false;
const launchModulePath = runtimeRequire.resolve('./out/main/system/launch.cjs');
const launchModule = runtimeRequire(launchModulePath);
runtimeRequire.cache[launchModulePath].exports = {
  ...launchModule,
  createWindowsLauncher: () => ({ launch: async (file, cwd, args, options) => {
    launchRequests.push({ file, cwd, args, options });
    if (fixerLaunchFailure) return { success: false, error: '模拟：修复器启动失败' };
    if (launchFailure) return { success: false, error: '模拟：用户取消管理员授权' };
    if (path.basename(file) === 'EFMRLoader.exe') answerLoader({ args });
    return { success: true };
  } })
};
const antiCrashRequests = [];
const arknightsComponentPath = runtimeRequire.resolve('./out/main/games/arknights/component.cjs');
const arknightsComponent = runtimeRequire(arknightsComponentPath);
runtimeRequire.cache[arknightsComponentPath].exports = { ...arknightsComponent,
  runNative: async args => {
    // The isolated fixture has no running game, even if the user has one open.
    if (args[0] === '--status') return { success: true, running: false };
    if (args[0] === '--launch') {
      launchRequests.push({ arknights: true, args });
      return { success: true, runtimePending: true };
    }
    return arknightsComponent.runNative(args);
  }
};
const inFixture = file => { const relative = path.relative(root, file); return !!relative && !relative.startsWith('..') && !path.isAbsolute(relative); };
const replaceModule = (id, change) => {
  const file = runtimeRequire.resolve(id), original = runtimeRequire(file);
  runtimeRequire.cache[file].exports = { ...original, ...change(original) };
};
// The games, launchers and settings of the person at this machine have nothing to do with the fixture: nothing of
// theirs is found, taken for running or changed.
const registry = new Map(), launcherRoots = [];
replaceModule('./out/main/games/running-programs.cjs', () => ({ runningPrograms: () => [] }));
// Only the smoke of the tabs starts with a library from before them that is sorted; the others keep the flat one of their fixtures.
if (process.env.QAQR_SMOKE_SCOPE !== 'library-sections') replaceModule('./out/main/characters/libraries.cjs', () => ({ initialize() {}, open: async () => {} }));
replaceModule('./out/main/system/registry.cjs', () => ({ readBinary: (key, name) => registry.get(key + '\\' + name) || null, writeBinary: (key, name, bytes) => { registry.set(key + '\\' + name, bytes); } }));
replaceModule('./out/main/games/detection.cjs', detection => ({
  buildClientPathCandidates: () => Object.fromEntries(Object.keys(detection.buildClientPathCandidates()).map(id => [id, []])),
  buildEndfieldGamePathCandidates: () => [], buildGenshinGamePathCandidates: () => [], buildHonkaiStarRailGamePathCandidates: () => []
}));
replaceModule('./out/main/games/importers/migration.cjs', migration => ({ findLauncherSettings: (game, options) => migration.findLauncherSettings(game, { ...options, roots: launcherRoots }) }));
replaceModule('./out/main/games/importers/game-settings.cjs', gameSettings => ({ adjust: (gameId, options) => {
  assert(inFixture(options.gamePath), 'only the settings of fixture games are changed');
  return gameSettings.adjust(gameId, options);
} }));
replaceModule('./out/main/games/endfield/vulkan.cjs', vulkan => ({
  assertEndfieldStopped: async () => {},
  createEfmiVulkanService: options => vulkan.createEfmiVulkanService({ ...options, readPresent: async () => ({ vendor: 'nvidia', value: 1 }),
    assertStopped: async paths => assert([paths.mi, paths.game].every(inFixture), 'Vulkan operation stays inside the test fixture') })
}));
if (process.env.QAQR_SMOKE_SCOPE === 'xxmi') {
  // A clean CI checkout has no downloaded upstream Vulkan bundle. Keep this
  // release fixture in the isolated test directory, never in the shipped app.
  const packagePath = runtimeRequire.resolve('./out/main/games/endfield/vulkan-packages.cjs');
  const packages = runtimeRequire(packagePath);
  const bundledDir = path.join(root, 'vulkan-release-fixture'), version = '1.2.2-nhd.27', files = {};
  fs.mkdirSync(path.join(bundledDir, version), { recursive: true });
  for (const name of ['d3d11.dll', 'dxcompiler.dll', 'dxil.dll', 'SPIRV-Tools-shared.dll']) {
    const bytes = Buffer.concat([Buffer.from('Synthetic ' + name + ', never executed'), name === 'd3d11.dll' ? Buffer.from('extended_rendering', 'utf16le') : Buffer.alloc(0)]);
    fs.writeFileSync(path.join(bundledDir, version, name), bytes);
    files[name] = crypto.createHash('sha256').update(bytes).digest('hex');
  }
  runtimeRequire.cache[packagePath].exports = { ...packages, createEfmiVulkanPackages: options => {
    fs.mkdirSync(options.cacheDir, { recursive: true });
    fs.writeFileSync(path.join(options.cacheDir, 'versions.json'), JSON.stringify({ selected: { version, files } }));
    return packages.createEfmiVulkanPackages({ ...options, bundledDir });
  } };
}
const steamBridgeFixture = require('./steam-bridge-smoke.cjs').fixture(root);
const steamBridgeModulePath = runtimeRequire.resolve('./out/main/games/steam/bridge.cjs');
const steamBridgeModule = runtimeRequire(steamBridgeModulePath);
runtimeRequire.cache[steamBridgeModulePath].exports = { ...steamBridgeModule,
  registerSteamBridgeIpc: options => steamBridgeModule.registerSteamBridgeIpc({ ...options, schedule: false, runNative: steamBridgeFixture.runNative })
};
const wuwaDx12ModulePath = runtimeRequire.resolve('./out/main/games/wuwa/dx12.cjs');
const wuwaDx12Module = runtimeRequire(wuwaDx12ModulePath);
runtimeRequire.cache[wuwaDx12ModulePath].exports = { ...wuwaDx12Module,
  createWuwaDx12Service: options => wuwaDx12Module.createWuwaDx12Service({ ...options,
    stopped: async () => {}, waitForStart: async () => ({ success: true }) })
};
const antiCrashModulePath = runtimeRequire.resolve('./out/main/games/genshin/anticrash.cjs');
const antiCrashModule = runtimeRequire(antiCrashModulePath);
runtimeRequire.cache[antiCrashModulePath].exports = {
  ...antiCrashModule,
  createGenshinAntiCrashService: options => antiCrashModule.createGenshinAntiCrashService({ ...options,
    runNetsh: async args => { antiCrashRequests.push(args); return { ok: true }; },
    isProcessNameRunning: async () => false,
    isElevated: () => true })
};
function passed(name) {
  checks.push(name);
  fs.writeFileSync(path.join(root, 'progress.json'), JSON.stringify({ checks }, null, 2));
}
function snapshot(directory) {
  const result = [];
  function visit(dir) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a,b) => a.name.localeCompare(b.name))) {
      const full = path.join(dir, entry.name), rel = path.relative(directory, full);
      result.push(entry.isDirectory() ? [rel, 'dir'] : [rel, crypto.createHash('sha256').update(fs.readFileSync(full)).digest('hex')]);
      if (entry.isDirectory()) visit(full);
    }
  }
  visit(directory);
  return JSON.stringify(result);
}
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
let window;
const evaluate = async code => {
  try { return await window.webContents.executeJavaScript(code, true); }
  catch (error) { throw new Error(error.message + '\nEvaluated: ' + code); }
};
async function captureUI(name) {
  await evaluate(`(() => { let style = document.getElementById('smoke-still-frame'); if (!style) { style = document.createElement('style'); style.id = 'smoke-still-frame'; style.textContent = '*, *::before, *::after { animation: none !important; transition: none !important; }'; document.head.append(style); } return true; })()`);
  // Offscreen/minimized windows may stop animation frames; do not hang the suite.
  await evaluate('Promise.race([new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)))), new Promise(resolve => setTimeout(() => resolve(false), 300))])');
  const pixels = await new Promise((resolve, reject) => {
    const listener = (_event, _rect, pixels) => { clearTimeout(timer); resolve(pixels); };
    const timer = setTimeout(async () => {
      window.webContents.removeListener('paint', listener);
      try { resolve(await window.webContents.capturePage()); } catch (error) { reject(error); }
    }, 2000);
    window.webContents.once('paint', listener); window.webContents.startPainting(); window.webContents.invalidate();
  });
  fs.writeFileSync(path.join(root, name), pixels.toPNG());
  const layout = await evaluate(`JSON.stringify({ topbarHeight: document.querySelector('.app-topbar').getBoundingClientRect().height, active: document.querySelector('.nav-item.active')?.textContent, authors: document.querySelectorAll('.paw-creator-card').length, posts: document.querySelectorAll('.paw-post-card').length, panel: !!document.querySelector('.qaqm-download-panel') })`);
  fs.appendFileSync(path.join(root, 'ui-layouts.jsonl'), JSON.stringify({ name, layout: JSON.parse(layout) }) + '\n');
}
async function waitFor(code, message, timeout = 15000) {
  const started = Date.now();
  while (Date.now() - started < timeout) {
    if (await evaluate(code)) return;
    await delay(100);
  }
  throw Error('Timeout: ' + message + '\n' + await evaluate('document.body.innerText.slice(0, 3000)'));
}
async function clickText(text) {
  await waitFor(`Array.from(document.querySelectorAll('button')).some(x => x.textContent.trim() === ${JSON.stringify(text)} && !x.disabled)`, 'button ' + text);
  const found = await evaluate(`(() => { const b = [...document.querySelectorAll('button')].find(x => x.textContent.trim() === ${JSON.stringify(text)}); if (!b || b.disabled) return false; b.click(); return true; })()`);
  assert.ok(found, 'Button enabled: ' + text);
}
// Real input: between capture and bubble React can flush an update, which element.click() from a script never does.
async function press(selector, text = '') {
  const point = await evaluate(`(() => { const r = [...document.querySelectorAll(${JSON.stringify(selector)})].find(x => x.textContent.includes(${JSON.stringify(text)})).getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);
  for (const type of ['mouseMove', 'mouseDown', 'mouseUp']) window.webContents.sendInputEvent({ type, button: 'left', clickCount: 1, ...point });
}
async function main() {
  await app.whenReady();
  electron.session.defaultSession.webRequest.onBeforeRequest({ urls: ['http://*/*', 'https://*/*'] }, (request, callback) => callback({ cancel: !new URL(request.url).pathname.includes('/smoke/') }));
  electron.session.defaultSession.protocol.handle('https', request => {
    const second = request.url.includes('detail'), third = request.url.includes('inline');
    const color = second ? '#ada1d3' : third ? '#a3ccd0' : '#e8abc0';
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="900" height="1200"><defs><linearGradient id="g" x2=".8" y2="1"><stop stop-color="${color}"/><stop offset="1" stop-color="#4c536c"/></linearGradient></defs><rect width="900" height="1200" fill="url(#g)"/><circle cx="600" cy="370" r="210" fill="#fff" opacity=".25"/><path d="M0 910L380 510L900 1000V1200H0Z" fill="#fff" opacity=".18"/><text x="65" y="1050" fill="white" font-family="sans-serif" font-size="66">MOD PREVIEW ${second ? 2 : third ? 3 : 1}</text></svg>`;
    return new Response(svg, { headers: { 'content-type': 'image/svg+xml' } });
  });
  const initial = snapshot(mods);
  // Exercise production's default AppData/QAQ-Revival resolution without using real data.
  app.setPath('appData', path.dirname(profile));
  delete process.env.QAQR_USER_DATA;
  delete process.env.QAQM_USER_DATA;
  if (process.env.QAQR_SMOKE_SCOPE === 'persist') require('./persist-smoke.cjs').watchStartup(mods);
  runtimeRequire('./out/main/index.js');
  assert.equal(app.getPath('userData'), profile);
  assert.equal(app.getPath('sessionData'), profile);
  await delay(800);
  window = BrowserWindow.getAllWindows().find(w => w.webContents.getURL().includes('renderer/index.html')) || BrowserWindow.getAllWindows()[0];
  assert.ok(window, 'Real app window created');
  window.setSize(1440, 960);
  await waitFor(`!!document.querySelector('.game-selector-trigger') && [...document.querySelectorAll('button')].some(b => b.textContent.trim() === '刷新')`, 'main UI');
  const checkSoftwareUpdates = () => require('./software-updates-smoke.cjs')({
    evaluate, waitFor, window, passed, requests: softwareUpdateRequests, externalLinks,
    setRelease: version => { softwareReleaseVersion = version; }
  });
  if (process.env.QAQR_SMOKE_SCOPE === 'software-updates') {
    await checkSoftwareUpdates();
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  // Layout checks assume this size. On a smaller display Windows keeps the
  // page at the old size while Electron reports the requested one.
  await waitFor(`(() => { const shell = document.querySelector('.app-container').getBoundingClientRect(); return innerWidth === 1440 && innerHeight === 960 && Math.round(shell.width) === 1440 && Math.round(shell.height) === 960; })()`,
    'a real 1440x960 window; the display is probably smaller than the smoke window', 5000);
  assert.equal(await evaluate(`!!document.querySelector('.disclaimer-overlay, .startup-notice-overlay')`), false);
  assert.equal(await evaluate(`localStorage.getItem('hideDisclaimer_v3')`), null);
  if (process.env.QAQR_SMOKE_SCOPE === 'overlay-activity') {
    await require('./overlay-activity-smoke.cjs')({ electron, root, mods, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'card-images') {
    await require('./card-images-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'mod-sites') {
    await require('./mod-sites-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, handlers, passed, attachmentBytes });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'persist') {
    await require('./persist-smoke.cjs')({ evaluate, waitFor, captureUI, window, profile, mods, endfield, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'genshin-check') {
    await require('./genshin-check-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, handlers, passed, launchRequests });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'genshin-anticrash') {
    await require('./genshin-anticrash-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, handlers, passed, launchRequests, antiCrashRequests,
      setLaunchFailure: value => { launchFailure = value; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'endfield-hdr') {
    await require('./endfield-hdr-smoke.cjs')({ evaluate, waitFor, captureUI, window, root, handlers, passed, hdrPreferences, launchRequests });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'game-settings') {
    await require('./game-settings-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, handlers, passed, launchRequests,
      setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'game-updates') {
    await require('./game-updates-smoke.cjs')({ electron, evaluate, waitFor, captureUI, root, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'xxmi') {
    await require('./xxmi-smoke.cjs')({ electron, runtimeRequire, evaluate, waitFor, captureUI, window, press, root, profile, handlers, passed, launchRequests, importerReleases, launcherRoots });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'steam-bridge') {
    await require('./steam-bridge-smoke.cjs').run({ electron, evaluate, waitFor, captureUI, passed, fixture: steamBridgeFixture });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'genshin') {
    await require('./genshin-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, profile, mods, handlers, passed, launchRequests, importerReleases, launcherRoots, registry,
      setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  assert.ok(await evaluate(`!('getDisclaimerDismissed' in window.api) && !('setDisclaimerDismissed' in window.api)`));
  if (process.env.QAQR_SMOKE_SCOPE === 'mod-preview') {
    await require('./mod-preview-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, mods, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'mod-layout') {
    await require('./mod-layout-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, mods, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'translation') {
    await require('./hotkey-translation-smoke.cjs')({ electron, root, profile, mods, handlers, passed, manager: { evaluate, waitFor, captureUI, window } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'hidden-characters') {
    await require('./hidden-characters-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, profile, mods, handlers, passed, nativeMenus, selectNativeAction: action => { nextNativeMenuAction = action; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'character-images') {
    await require('./character-image-cache-smoke.cjs')({ electron, evaluate, waitFor, profile, handlers, passed,
      requests: characterImageRequests, imageBytes: characterImageBytes, setOffline: value => { characterImagesOffline = value; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'character-skins') {
    await require('./character-skins-smoke.cjs')({ electron, evaluate, waitFor, profile, mods, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'skin-cover-live') {
    await require('./skin-cover-live-smoke.cjs')({ electron, liveImageFetch, evaluate, waitFor, captureUI, mods, profile, handlers, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'file-drop') {
    await require('./file-drop-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  assert.equal(handlers.has('get-disclaimer-dismissed') || handlers.has('set-disclaimer-dismissed'), false);
  passed('Fresh profile opens directly without a disclaimer, author popup, or dismissal APIs');
  assert.deepEqual(retiredMainRequests, []);
  for (const channel of ['get-tutorial-url', 'get-announcements']) assert.equal(handlers.has(channel), false);
  assert.equal(await evaluate(`'getTutorialUrl' in window.api || 'getAnnouncements' in window.api`), false);
  await require('./window-controls-smoke.cjs')({ evaluate, waitFor, window, handlers, passed });
  if (process.env.QAQR_SMOKE_SCOPE === 'window-layout') {
    await evaluate(`document.documentElement.classList.remove('qaqm-compat-level-3', 'qaqm-compat-level-2')`);
    await captureUI('window-layout.png');
    window.setSize(900, 640);
    await waitFor(`innerWidth <= 900`, 'compact window');
    assert.equal(await evaluate(`(() => {
      const bar = document.querySelector('.app-topbar');
      const launch = document.querySelector('.launch-actions').getBoundingClientRect();
      const nav = document.querySelector('.nav-menu').getBoundingClientRect();
      const controls = document.querySelector('.window-controls').getBoundingClientRect();
      return bar.scrollWidth <= bar.clientWidth && nav.right <= launch.left && launch.right <= controls.left && controls.right <= innerWidth;
    })()`), true, 'compact top bar keeps navigation, launch and window controls in one row');
    await captureUI('window-layout-compact.png');
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'post-links') {
    await require('./post-links-smoke.cjs')({ evaluate, waitFor, captureUI, window, root, passed, handlers, attachmentRequests, attachmentBytes, externalLinks, protectedLink, protectedNormal, revivalChildren, setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'market-scope') {
    await require('./market-request-scope-smoke.cjs')({ evaluate, waitFor, window, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0);
    return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'imports') {
    await require('./import-group-smoke.cjs')({ evaluate, waitFor, captureUI, window, root, passed, setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0);
    return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'sources') {
    await require('./source-preferences-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0);
    return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'sorting') {
    await require('./sortable-order-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0);
    return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'settings') {
    await require('./settings-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed, handlers, root, setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0);
    return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'library-sections') {
    await require('./library-sections-smoke.cjs')({ electron, root, evaluate, waitFor, captureUI, passed, handlers, selectNativeAction: action => { nextNativeMenuAction = action; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'arknights') {
    await require('./arknights-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, profile, handlers, passed, launchRequests, selectNativeAction: action => { nextNativeMenuAction = action; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  if (process.env.QAQR_SMOKE_SCOPE === 'wuwa-gacha') {
    await require('./wuwa-gacha-smoke.cjs')({ electron, evaluate, waitFor, captureUI, window, root, profile, handlers, passed, setSelection: result => { nextFixerSelection = result; } });
    fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
    app.exit(0); return;
  }
  const navigation = await evaluate(`Array.from(document.querySelectorAll('.nav-item')).map(item => item.textContent)`);
  assert.equal(navigation.length, 4, JSON.stringify(navigation));
  assert.match(navigation[1], /Mod 下载/);
  assert.ok(navigation.every(label => !/支持主包|个性化/.test(label)));
  for (const tab of ['support', 'personalization']) {
    await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: ${JSON.stringify(tab)} } }))`);
    await delay(150);
    assert.ok(await evaluate(`Array.from(document.querySelectorAll('button')).some(button => button.textContent.trim() === '刷新')`), 'Removed routes must preserve the current page');
  }
  const removedApis = ['getAuthorAvatar', 'getMemes', 'getDeviceFingerprint', 'activateSkinCode', 'getCloudBackgrounds', 'downloadCloudBackground', 'getCloudBackgroundData', 'deleteCloudBackground'];
  assert.ok(await evaluate(`${JSON.stringify(removedApis)}.every(name => !(name in window.api))`));
  for (const name of ['get-author-avatar', 'get-memes', 'get-device-fingerprint', 'activate-skin-code', 'get-cloud-backgrounds', 'download-cloud-background', 'get-cloud-background-data', 'delete-cloud-background']) {
    assert.ok(!handlers.has(name), 'Removed IPC handler: ' + name);
  }
  const assetsPath = path.join(process.resourcesPath, 'app/out/renderer/assets');
  for (const file of ['SupportView-CinAzyNM.js', 'PersonalizationView-C63jzEOP.js']) {
    assert.ok(!fs.existsSync(path.join(assetsPath, file)), 'Removed module must not survive packaging: ' + file);
  }
  for (const file of fs.readdirSync(assetsPath).filter(name => name.endsWith('.js'))) {
    const source = fs.readFileSync(path.join(assetsPath, file), 'utf8');
    for (const match of source.matchAll(/["'](\.\/[\w.-]+\.(?:js|css))["']/g)) {
      assert.ok(fs.existsSync(path.join(assetsPath, match[1])), `${file} refers to missing asset ${match[1]}`);
    }
  }
  const bundles = JSON.parse(fs.readFileSync(path.join(assetsPath, '../.vite/manifest.json'), 'utf8'));
  for (const { file } of Object.values(bundles).filter(bundle => bundle.isDynamicEntry)) {
    await evaluate(`import(new URL(${JSON.stringify(file)}, location.href).href).then(() => true)`);
  }
  passed('Removed pages, IPC and bundles are absent; stale navigation preserves the current page and remaining modules load');
  // Suppress the import tutorial in this isolated test profile.
  await evaluate(`localStorage.setItem('batch-import-guide-dismissed', 'true');`);
  assert.equal(snapshot(mods), initial, 'startup should not alter synthetic Mods');
  const read = await handlers.get('character:refresh')({}, { organize: true, bootstrap: true });
  assert.equal(read.success, true);
  assert.equal(snapshot(mods), initial);
  assert.equal(read.characters.find(c => c.name === '安可')?.modCount, 1);
  assert.equal(read.characters.find(c => c.name === '安可')?.enabledCount, 0);
  assert.ok(read.characters.find(c => c.name === '女主')?.skinCount > 0, 'Fixture exercises official skins');
  passed('Real refresh IPC ignores legacy organize/bootstrap flags and leaves files unchanged');
  assert.equal(catalogRequests, 0, 'Refresh must not fetch character metadata');
  const beforeCatalogUpdate = snapshot(mods);
  await clickText('更新角色');
  await waitFor(`document.body.innerText.includes('角色资料已更新')`, 'online character metadata update');
  assert.ok((await evaluate('window.api.getCharacters()')).characters.some(character => character.name === '在线新增角色'));
  const afterCatalogUpdate = snapshot(mods);
  const updatedEntries = new Map(JSON.parse(afterCatalogUpdate));
  for (const [file, digest] of JSON.parse(beforeCatalogUpdate)) assert.equal(updatedEntries.get(file), digest, 'Preserve existing directories and Mod bytes: ' + file);
  for (const [file, digest] of JSON.parse(afterCatalogUpdate)) {
    if (!new Map(JSON.parse(beforeCatalogUpdate)).has(file)) assert.equal(digest, 'dir', 'Only empty character folders may be added');
  }
  assert.equal(await evaluate(`!!document.querySelector('.modal-backdrop')`), false);
  assert.equal(catalogRequests, 2);
  catalogOffline = true;
  await clickText('更新角色');
  await waitFor(`document.body.innerText.includes('已保留原有资料')`, 'offline catalog fallback');
  assert.ok((await evaluate('window.api.getCharacters()')).characters.some(character => character.name === '在线新增角色'));
  assert.equal(snapshot(mods), afterCatalogUpdate);
  catalogOffline = false;
  await captureUI('character-actions.png');
  passed('Refresh, Update Characters and Organize are separate; online metadata updates and failures never move or edit Mods');
  await waitFor(`document.body.innerText.includes('安可')`, 'character data loaded');
  const beforeFixer = snapshot(mods);
  await clickText('修复器');
  await waitFor(`document.body.innerText.includes('独立修复器已打开')`, 'fixer opened');
  assert.equal(fixerSelections.length, 1);
  assert.ok(fixerSelections[0].title.includes('鸣潮'));
  assert.deepEqual(fixerSelections[0].filters[0].extensions, ['exe']);
  assert.equal(launchRequests.at(-1).file, fixerExe);
  assert.equal(launchRequests.at(-1).cwd, root);
  assert.deepEqual(launchRequests.at(-1).options, { requireElevation: false });
  assert.equal(JSON.parse(fs.readFileSync(path.join(profile, 'config.json'))).independentFixerPaths['wuthering-waves'], fixerExe);
  assert.equal(await evaluate(`!!document.querySelector('.wuwa-fix-confirm-backdrop, .wuwa-fix-result-backdrop')`), false);
  assert.equal(await evaluate(`document.body.innerText.includes('内置修复')`), false);
  assert.equal(snapshot(mods), beforeFixer);
  // Hidden/offscreen windows may leave the page entrance animation at its first frame.
  const captureStyle = await window.webContents.insertCSS('.page-transition-enter { animation: none !important; opacity: 1 !important; transform: none !important; }');
  await delay(700);
  await window.webContents.capturePage().then(img => fs.writeFileSync(path.join(root, 'independent-fixer.png'), img.toPNG()));
  await window.webContents.removeInsertedCSS(captureStyle);
  passed('Fixer button selects a missing standalone tool, saves its path and opens directly without a repair modal or Mod writes');
  for (const channel of ['fix:run-all', 'fix:run-character', 'fix:run-mod']) {
    const result = await handlers.get(channel)({}, { gameId: 'wuthering-waves', mode: 'builtin', characterName: '安可', modName: 'DISABLED_测试模组' });
    assert.equal(result.success, true);
    assert.equal(result.exePath, fixerExe);
  }
  assert.equal(fixerSelections.length, 1);
  assert.equal(snapshot(mods), beforeFixer);
  assert.ok(!handlers.has('fix:update-wuwa-rules'));
  assert.equal(await evaluate(`typeof window.api.fixUpdateWuwaRules`), 'undefined');
  assert.equal((await handlers.get('fix:get-exe-path')({}, { gameId: 'wuthering-waves' })).engine, 'external');
  passed('All IPC repair scopes reuse the saved standalone path, including legacy builtin requests; built-in updates are unavailable');
  fs.unlinkSync(fixerExe);
  nextFixerSelection = { canceled: true, filePaths: [] };
  const beforeCancel = launchRequests.length;
  await clickText('修复器');
  await waitFor(`Array.from(document.querySelectorAll('button')).some(b => b.textContent.trim() === '修复器' && !b.disabled)`, 'selection cancelled');
  assert.equal(fixerSelections.length, 2);
  assert.equal(launchRequests.length, beforeCancel);
  assert.equal(JSON.parse(fs.readFileSync(path.join(profile, 'config.json'))).independentFixerPaths['wuthering-waves'], fixerExe);
  nextFixerSelection = { canceled: false, filePaths: [replacementFixerExe] };
  await clickText('修复器');
  await waitFor(`Array.from(document.querySelectorAll('button')).some(b => b.textContent.trim() === '修复器' && !b.disabled)`, 'replacement opened');
  assert.equal(fixerSelections.length, 3);
  assert.equal(launchRequests.at(-1).file, replacementFixerExe);
  assert.equal(JSON.parse(fs.readFileSync(path.join(profile, 'config.json'))).independentFixerPaths['wuthering-waves'], replacementFixerExe);
  passed('Deleted saved fixer prompts again; cancelling is harmless and a replacement path is persisted');
  fixerLaunchFailure = true;
  await clickText('修复器');
  await waitFor(`document.body.innerText.includes('修复器启动失败')`, 'fixer error shown');
  assert.equal(fixerSelections.length, 3);
  fixerLaunchFailure = false;
  nextNativeMenuAction = 'fix';
  const nativeMenuCount = nativeMenus.length;
  await evaluate(`Array.from(document.querySelectorAll('.character-card')).find(x => (x.getAttribute('aria-label') || x.innerText).includes('安可')).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 450, clientY: 320 }))`);
  await delay(200);
  assert.equal(nativeMenus.length, nativeMenuCount + 1);
  assert.equal(nativeMenus.at(-1).menu.items.filter(item => item.label === '修复器').length, 1);
  assert.ok(nativeMenus.at(-1).menu.getMenuItemById('change-fixer'));
  assert.equal(snapshot(mods), beforeFixer);
  passed('Launch failures are visible; character context menu has one fixer action and allows changing the saved tool');
  await clickText('有 Mod');
  await delay(200);
  const names = await evaluate(`Array.from(document.querySelectorAll('.character-card')).map(x => x.getAttribute('aria-label') || x.innerText)`);
  assert.ok(names.some(n => n.includes('安可')), JSON.stringify(names));
  assert.ok(!names.some(n => n.includes('女主')), JSON.stringify(names));
  passed('Has-content filter excludes skin-only characters and includes disabled Mods');
  await clickText('全部');
  await delay(150);
  assert.ok(await evaluate(`Array.from(document.querySelectorAll('.character-card')).some(x => (x.getAttribute('aria-label') || x.innerText).includes('女主'))`));
  passed('All-characters filter still shows skin-only characters');
  fixture('安可/新增模组/mod.ini');
  const beforeRefresh = snapshot(mods);
  await clickText('刷新');
  await waitFor(`document.body.innerText.includes('已刷新角色、Mod 和快捷键')`, 'refresh completion');
  assert.equal(snapshot(mods), beforeRefresh);
  assert.equal((await handlers.get('get-characters')({})).characters.find(c => c.name === '安可').modCount, 2);
  passed('Refresh button sees an externally added Mod without moving files or opening a dialog');
  fixture('Character/Jinhsi/旧结构模组/mod.ini');
  const beforeScan = snapshot(mods);
  await clickText('整理');
  await waitFor(`!!document.querySelector('.legacy-import-overlay')`, 'organization preview');
  assert.equal(snapshot(mods), beforeScan);
  await clickText('先不处理');
  assert.equal(snapshot(mods), beforeScan);
  passed('Organization scan and cancellation preserve every directory and file hash');
  const preview = await handlers.get('character:organize-preview')({});
  assert.equal(preview.legacyImport.hasCandidates, true);
  const denied = await handlers.get('legacy-import:migrate')({}, {});
  assert.equal(denied.success, false);
  fixture('Character/Jinhsi/后来加入的模组/mod.ini');
  const stale = await handlers.get('legacy-import:migrate')({}, { token: preview.legacyImport.token });
  assert.equal(stale.success, false);
  passed('Unconfirmed or stale organization plans cannot move files');
  await clickText('整理');
  await waitFor(`!!document.querySelector('.legacy-import-overlay')`, 'new organization preview');
  await clickText('确认整理');
  await waitFor(`!document.querySelector('.legacy-import-overlay')`, 'organization completion');
  assert.ok(fs.existsSync(path.join(mods, '今汐/旧结构模组/mod.ini')));
  assert.ok(fs.existsSync(path.join(mods, '今汐/后来加入的模组/mod.ini')));
  assert.equal(fs.readFileSync(path.join(mods, '今汐/旧结构模组/mod.ini'), 'utf8'), '[TextureOverrideTest]\nhash = 12345678\n');
  assert.ok(!fs.existsSync(path.join(mods, 'Character/Jinhsi/旧结构模组')));
  passed('Confirmed organization uses built-in Jinhsi → 今汐 rules and preserves Mod bytes');
  // Refresh closes any remaining scan state before testing the selector.
  await evaluate(`window.api.refreshCharacters()`);
  await evaluate(`document.querySelector('.game-selector-trigger').click()`);
  await waitFor(`!!document.querySelector('#game-menu')`, 'game menu');
  await delay(700);
  await window.webContents.capturePage().then(img => fs.writeFileSync(path.join(root, 'game-selector.png'), img.toPNG()));
  assert.ok(!await evaluate(`Array.from(document.querySelectorAll('.nav-item')).some(x => x.textContent.includes('切换游戏'))`));
  const activeCount = await evaluate(`document.querySelectorAll('[role="menuitemradio"][aria-checked="true"]').length`);
  assert.equal(activeCount, 1);
  await evaluate(`Array.from(document.querySelectorAll('[role="menuitemradio"]')).find(x => x.textContent.includes('明日方舟终末地')).click()`);
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('明日方舟终末地') && document.body.innerText.includes('佩丽卡')`, 'game switched');
  assert.ok(!await evaluate(`Array.from(document.querySelectorAll('.character-card')).some(x => (x.getAttribute('aria-label') || x.innerText).includes('安可'))`));
  passed('Game switcher updates active game, character data and launch modes without a switch page');
  fs.writeFileSync(fixerExe, 'Synthetic Endfield fixer, never executed');
  nextFixerSelection = { canceled: false, filePaths: [fixerExe] };
  await clickText('修复器');
  await waitFor(`document.body.innerText.includes('独立修复器已打开')`, 'Endfield fixer opened');
  assert.equal(fixerSelections.length, 4);
  assert.ok(fixerSelections.at(-1).title.includes('终末地'));
  const persistedFixers = JSON.parse(fs.readFileSync(path.join(profile, 'config.json'))).independentFixerPaths;
  assert.equal(persistedFixers.endfield, fixerExe);
  assert.equal(persistedFixers['wuthering-waves'], replacementFixerExe);
  passed('Game switching keeps standalone fixer selections separate');
  // Keyboard close.
  await evaluate(`document.querySelector('.game-selector-trigger').click()`);
  await waitFor(`!!document.querySelector('#game-menu')`, 'reopened menu');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await waitFor(`!document.querySelector('#game-menu')`, 'escape closes menu');
  passed('Game dropdown closes on Escape');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.launch-actions .launch-button')].map(button => button.getAttribute('aria-label'))`), ['DX11 启动', '官方启动']);
  assert.equal(await evaluate(`document.querySelectorAll('.launch-actions [aria-label="游戏设置"]').length`), 0);
  assert.equal(await evaluate(`(() => { const children = [...document.querySelector('.topbar-actions').children]; const dl = children.findIndex(el => el.classList.contains('topbar-download-button')); const upd = children.findIndex(el => el.classList.contains('topbar-update-button')); const set = children.findIndex(el => el.classList.contains('topbar-settings')); return dl >= 0 && upd === dl + 1 && set === upd + 1; })()`), true);
  assert.equal(await evaluate(`document.querySelector('.app-topbar').innerText.includes('观看使用教程')`), false);
  assert.equal(await evaluate(`document.querySelectorAll('.app-topbar .mode-btn').length`), 0);
  const game = (...parts) => {
    const file = path.join(root, ...parts);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, 'Synthetic game, never executed');
    return file;
  };
  const endfieldGame = game('endfield-game/Endfield.exe'), wuwaGame = installWuwa(path.join(root, 'wuwa-game')), launchParent = game('official/1.2.3/Games.exe');
  for (const [gameId, gamePath] of [['endfield', endfieldGame], ['wuthering-waves', wuwaGame]]) assert.equal((await handlers.get('game:update')({}, { gameId, updates: { gamePath } })).success, true);
  // Neither importer is installed: the first start downloads it. GitHub limits its API for one of them, and the feed answers.
  importerReleases.publish('XXMI', '1.4.0', { 'd3d11.dll': RUNTIME });
  importerReleases.publish('EFMI', '1.0.0', coreFiles('EFMI', '1.0.0'));
  importerReleases.publish('WWMI', '1.0.0', coreFiles('WWMI', '1.0.0'), { feed: true });
  await clickText('DX11 启动');
  await waitFor(`!document.querySelector('[aria-label="DX11 启动"]').disabled`, 'direct launch completed', 30000);
  assert.equal(await evaluate(`document.querySelector('.launch-error')?.textContent`), undefined);
  assert.deepEqual(loaderRequest(launchRequests.at(-1)), { loader: 'EFMRLoader.exe', game: endfieldGame, dll: path.join(root, 'EFMI/d3d11.dll'), launch: launchParent, arg: ['-force-d3d11'], before: [], with: [] });
  assert.equal(launchRequests.at(-1).cwd, path.join(root, 'EFMI'));
  assert.match(fs.readFileSync(path.join(root, 'EFMI/d3dx.ini'), 'utf8'), /^target = Endfield\.exe$/m);
  assert.ok(fs.existsSync(path.join(root, 'EFMI/Core/EFMI/main.ini')));
  assert.ok(!fs.existsSync(path.join(root, 'endfield-game/d3d11.dll')), 'nothing is put beside the game');
  await evaluate(`document.querySelector('[aria-label="官方启动"]').click()`);
  await waitFor(`!document.querySelector('[aria-label="官方启动"]').disabled && document.querySelector('.launch-button-direct')?.getAttribute('aria-label') === '官方启动'`, 'official launch completed and remembered');
  assert.equal(launchRequests.at(-1).file, officialLauncher);
  assert.equal(launchRequests.at(-1).cwd, path.dirname(officialLauncher));
  assert.deepEqual(launchRequests.at(-1).args, []);
  assert.deepEqual(launchRequests.at(-1).options, { requireElevation: false });
  await captureUI('launch-controls.png');
  passed('Two launch buttons: unified naming, remembered last-used launch mode per game, topbar update placement; direct installs EFMI on its first start and loads it through EFMRLoader, official opens only the official launcher');
  await handlers.get('game:switch')({}, 'wuthering-waves');
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('鸣潮')`, 'switched back to Wuwa');
  assert.equal(await evaluate(`document.querySelector('.launch-button-direct')?.getAttribute('aria-label')`), 'DX11 启动');
  await clickText('DX11 启动');
  await waitFor(`!document.querySelector('[aria-label="DX11 启动"]').disabled`, 'Wuwa launch completed', 30000);
  assert.deepEqual(loaderRequest(launchRequests.at(-1)), { loader: 'EFMRLoader.exe', game: wuwaGame, dll: path.join(root, 'WWMI/d3d11.dll'), process: 'Client-Win64-Shipping.exe', arg: ['-dx11'], before: [], with: [] });
  assert.ok(importerReleases.requests.some(url => url === 'https://github.com/SpectrumQT/WWMI-Package/releases.atom'));
  const requestCount = launchRequests.length;
  assert.equal((await handlers.get('launch-game')({}, { launchMode: 'DIRECT', gameId: 'endfield' })).success, false);
  assert.equal(launchRequests.length, requestCount);
  passed('Direct launch follows the active game; stale game launch requests are rejected');
  await evaluate(`document.querySelector('[aria-label="官方启动"]').click()`);
  await waitFor(`document.querySelector('.launch-error')?.innerText.includes('未找到官方启动器')`, 'missing official launcher shown');
  assert.equal(launchRequests.length, requestCount);
  launchFailure = true;
  await clickText('DX11 启动');
  await waitFor(`document.querySelector('.launch-error')?.innerText.includes('用户取消管理员授权')`, 'launch failure shown');
  assert.equal(await evaluate(`document.querySelector('[aria-label="DX11 启动"]').disabled`), false);
  assert.equal(await evaluate(`document.querySelector('[aria-label="官方启动"]').disabled`), false);
  passed('Missing official paths never start a loader; launch errors release both buttons');
  await evaluate(`Array.from(document.querySelectorAll('.nav-item')).find(item => item.textContent.includes('Mod 下载')).click()`);
  await waitFor(`document.querySelector('.mod-download-provider:not([hidden])')?.dataset.source === 'kemono'`, 'default download source is Kemono');
  await waitFor(`document.querySelectorAll('.mod-download-source-option').length === 3`, 'download source menu');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('.mod-download-source-option')].map(el => el.dataset.source)`), ['kemono', 'pawchive', 'gamebanana']);
  const paw = '.mod-download-provider[data-source="pawchive"]:not([hidden])';
  const clickPaw = text => evaluate(`(() => { const button = Array.from(document.querySelectorAll('${paw} button')).find(item => item.textContent.trim() === ${JSON.stringify(text)}); if (!button) throw Error('Missing Pawchive button: ' + ${JSON.stringify(text)}); button.click(); })()`);
  await evaluate(`document.querySelector('.mod-download-source-option[data-source="pawchive"]').click()`);
  await waitFor(`!!document.querySelector('${paw} .paw-fixed-tabs')`, 'Pawchive tabs');
  assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll('${paw} .paw-fixed-tabs button')).map(button => button.textContent)`), ['有更新 0', '我的收藏 0', '作者', '最新内容']);
  assert.equal(await evaluate(`document.querySelector('${paw} .paw-fixed-tabs [aria-selected="true"]').textContent`), '有更新 0');
  await clickPaw('最新内容');
  await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 50`, 'Pawchive recent posts');
  await evaluate(`document.querySelector('${paw} .paw-post-card .paw-post-stats').click()`);
  await waitFor(`!!document.querySelector('.paw-modal')`, 'whole post card opens detail');
  await evaluate(`document.querySelector('[aria-label="关闭内容详情"]').click()`);
  assert.equal(await evaluate(`document.querySelector('${paw} .pawchive-view').scrollWidth > document.querySelector('${paw} .pawchive-view').clientWidth + 1`), false);
  await clickPaw('下一页');
  await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 1 && document.querySelector('${paw} .paw-post-title').textContent === '历史模组 50'`, 'Pawchive post pagination');
  await clickPaw('作者');
  await waitFor(`document.querySelectorAll('${paw} .paw-creator-card').length === 24`, 'Pawchive authors');
  await captureUI('pawchive-authors.png');
  await evaluate(`document.querySelector('${paw} .paw-creator-card[data-author-id="123"] .paw-favorite').click()`);
  await waitFor(`document.querySelector('${paw} .paw-creator-card[data-author-id="123"] .paw-favorite')?.textContent.includes('已收藏')`, 'author favorite saved');
  const savedFavorite = JSON.parse(fs.readFileSync(path.join(profile, 'pawchive-favorites.json')));
  assert.equal(await evaluate(`document.querySelectorAll('${paw} .paw-author-tab').length`), 0, 'favorite must not trigger the card action');
  await evaluate(`document.querySelector('${paw} .paw-creator-card[data-author-id="123"][data-author-service="patreon"] .paw-creator-stats').click()`);
  await waitFor(`document.querySelectorAll('${paw} .paw-author-tab').length === 1 && document.querySelectorAll('${paw} .paw-post-card').length === 50`, 'whole author card opens its own tab');
  await clickPaw('下一页');
  await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 1`, 'author page two');
  await evaluate(`(() => { const input = document.querySelector('${paw} .paw-search input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, 'saved draft'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  for (const [service, id] of [['fanbox', '123'], ['patreon', '200'], ['fanbox', '201'], ['patreon', '202'], ['fanbox', '203']]) {
    await clickPaw('作者');
    await waitFor(`document.querySelectorAll('${paw} .paw-creator-card').length === 24`, 'author list restored');
    await evaluate(`document.querySelector('${paw} .paw-creator-card[data-author-id="${id}"][data-author-service="${service}"]').click()`);
    await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 50`, 'another author content');
  }
  assert.equal(await evaluate(`document.querySelectorAll('${paw} .paw-author-tab').length`), 6);
  assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll('${paw} .paw-author-tab .paw-service')).slice(0, 2).map(node => node.textContent)`), ['patreon', 'fanbox']);
  await clickPaw('作者'); await waitFor(`document.querySelectorAll('${paw} .paw-creator-card').length === 24`, 'author list');
  await evaluate(`document.querySelector('${paw} .paw-creator-card[data-author-id="123"][data-author-service="patreon"]').click()`);
  await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 1`, 'existing author tab retains page');
  assert.equal(await evaluate(`document.querySelectorAll('${paw} .paw-author-tab').length`), 6, 'opening existing author activates instead of duplicating');
  assert.equal(await evaluate(`document.querySelector('${paw} .paw-search input').value`), 'saved draft');
  await captureUI('pawchive-author-tabs.png');
  await evaluate(`document.querySelectorAll('${paw} .paw-author-tab .paw-tab-close')[3].click()`);
  assert.equal(await evaluate(`document.querySelector('${paw} .paw-author-tab.active [role="tab"]').getAttribute('aria-label')`), '[patreon] Moonholder · 测试作者');
  await evaluate(`document.querySelector('${paw} .paw-author-tab.active .paw-tab-close').click()`);
  await waitFor(`document.querySelectorAll('${paw} .paw-author-tab').length === 4 && document.querySelectorAll('${paw} .paw-post-card').length === 50`, 'closing active author selects a remaining tab');
  await clickPaw('作者'); await waitFor(`document.querySelectorAll('${paw} .paw-creator-card').length === 24`, 'fixed author tab after multiple authors');
  assert.equal(savedFavorite.favorites[0].snapshot.length, 51);
  assert.equal(savedFavorite.favorites[0].changes.length, 0);
  pawPosts[50].edited = '2026-09-11T15:15:06';
  pawPosts[50].content = `<p>历史帖子更新了下载链接。</p><a href="${pawMegaFolder}">MEGA 文件夹</a><script>window.pawXss=true</script>`;
  pawPosts.unshift({ ...pawPosts[0], id: 'new-post', title: '新发布的模组', published: '2026-09-12T00:00:00' });
  await clickPaw('检查更新');
  await waitFor(`document.querySelector('${paw} .paw-summary')?.textContent.includes('2 条未读更新')`, 'new and edited post detection');
  await clickPaw('有更新 2');
  await waitFor(`document.querySelectorAll('${paw} .paw-post-card').length === 2`, 'updates feed');
  assert.equal(await evaluate(`document.querySelectorAll('${paw} .paw-change-kind.new').length`), 1);
  assert.equal(await evaluate(`document.querySelectorAll('${paw} .paw-change-kind.edited').length`), 1);
  await captureUI('pawchive-updates.png');
  await evaluate(`Array.from(document.querySelectorAll('${paw} .paw-post-card')).find(card => card.querySelector('.paw-post-title').textContent === '历史模组 50').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
  await waitFor(`!!document.querySelector('.paw-download-button')`, 'MEGA folder link recognized in detail');
  assert.equal(await evaluate(`window.pawXss === true`), false);
  assert.ok(await evaluate(`document.querySelector('.paw-post-meta').textContent.includes('发布') && document.querySelector('.paw-post-meta').textContent.includes('编辑')`));
  await captureUI('pawchive-post.png');
  await clickText('下载');
  await waitFor(`document.querySelector('.paw-mega-download')?.textContent.includes('已添加 1 个下载任务')`, 'source worker queue feedback');
  assert.deepEqual(revivalRequests[0].args, []);
  assert.equal(revivalRequests[0].url, pawMegaFolder);
  assert.equal(revivalRequests[0].options.shell, false);
  assert.ok(revivalRequests[0].file.endsWith('resources\\mega-worker\\QAQRMegaWorker.exe'));
  // Background tasks, such as the installations above, are listed before the downloads.
  const megaTask = `[...document.querySelectorAll('.qaqm-download-item')].find(item => item.textContent.includes('历史模组 50'))`;
  await waitFor(`${megaTask}?.textContent.includes('20%')`, 'MEGA progress in built-in manager');
  assert.equal(await evaluate(`Array.from(document.querySelectorAll('.qaqm-download-task-actions button')).some(button => button.textContent === '导入 Mod')`), false);
  assert.equal(await evaluate(`document.querySelectorAll('.qaqm-download-orb').length`), 0);
  assert.ok(await evaluate(`!!document.querySelector('.app-topbar .topbar-download-button')`));
  await clickText('暂停'); await waitFor(`${megaTask}?.textContent.includes('已暂停')`, 'MEGA pause');
  await clickText('继续'); await waitFor(`${megaTask}?.textContent.includes('40%')`, 'MEGA resume');
  await evaluate(`document.querySelector('[aria-label="关闭内容详情"]').click()`);
  await captureUI('download-manager-expanded.png');
  await evaluate(`document.querySelector('.qaqm-download-panel-head [aria-label="关闭"]').click()`);
  await evaluate(`document.querySelector('.topbar-download-button').click()`);
  await waitFor(`!!document.querySelector('.qaqm-download-panel')`, 'download manager reopens');
  const downloadedArchive = path.join(revivalRequests[0].directory, 'SubA', '测试模组.zip');
  fs.mkdirSync(path.dirname(downloadedArchive), { recursive: true });
  const zip = new (runtimeRequire('adm-zip'))(); zip.addFile('mod.ini', Buffer.from('[TextureOverrideTest]\nhash = 12345678\n')); zip.writeZip(downloadedArchive);
  const downloadedHash = crypto.createHash('sha256').update(fs.readFileSync(downloadedArchive)).digest('hex');
  const modsBeforeImport = snapshot(mods);
  revivalChildren[0].progress({ status: 'completed', percent: 100, downloaded: 5242880, filesCompleted: 2 }); revivalChildren[0].kill();
  await waitFor(`${megaTask}?.textContent.includes('已完成')`, 'completion in common manager');
  await clickText('导入 Mod');
  await waitFor(`!!document.querySelector('.batch-import-overlay')`, 'download task opens existing import review');
  const importPreview = await evaluate(`({ text: document.querySelector('.batch-import-overlay').textContent, type: document.querySelector('.batch-import-item-type')?.textContent.trim().toUpperCase() })`);
  assert.match(importPreview.text, /测试模组/);
  assert.equal(importPreview.type, 'ZIP');
  await captureUI('download-import-review.png');
  assert.equal(snapshot(mods), modsBeforeImport, 'preparing import does not alter Mods');
  assert.equal(crypto.createHash('sha256').update(fs.readFileSync(downloadedArchive)).digest('hex'), downloadedHash);
  await evaluate(`Array.from(document.querySelectorAll('.batch-import-overlay button')).find(button => button.textContent.trim() === '取消').click()`);
  await waitFor(`!document.querySelector('.batch-import-overlay')`, 'cancel import review');
  assert.equal(snapshot(mods), modsBeforeImport);
  await evaluate(`document.querySelector('.topbar-download-button').click()`);
  await waitFor(`!!document.querySelector('.qaqm-download-panel')`, 'reopen download panel for delete/clear checks');
  await evaluate(`${megaTask}.querySelector('.qaqm-download-task-delete').click()`);
  await waitFor(`document.querySelector('.qaqm-download-menu')?.textContent.includes('删除任务和文件')`, 'per-task delete menu opens');
  assert.ok(await evaluate(`document.querySelector('.qaqm-download-menu').textContent.includes('只删除任务')`));
  await captureUI('download-task-delete-menu.png');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await waitFor(`!document.querySelector('.qaqm-download-menu') && !!document.querySelector('.qaqm-download-panel')`, 'Escape closes task menu while keeping panel open');
  await evaluate(`document.querySelector('.qaqm-download-clear-trigger').click()`);
  await waitFor(`document.querySelector('.qaqm-download-menu')?.textContent.includes('清空记录和文件')`, 'header clear menu opens');
  assert.ok(await evaluate(`document.querySelector('.qaqm-download-menu').textContent.includes('清空记录')`));
  await captureUI('download-clear-menu.png');
  await press('.qaqm-download-menu button', '清空记录和文件');
  await waitFor(`!!document.querySelector('.qaqm-download-confirm')`, 'inline clear-files confirmation opens');
  await captureUI('download-clear-confirm.png');
  await evaluate(`document.querySelector('.qaqm-download-confirm .btn-danger').click()`);
  await waitFor(`document.querySelector('.qaqm-download-empty')?.textContent.includes('暂无下载任务')`, 'clear records and files empties list');
  assert.equal(fs.existsSync(revivalRequests[0].directory), false);
  assert.ok(trashedPaths.includes(path.resolve(revivalRequests[0].directory)));
  await evaluate(`document.querySelector('.qaqm-download-panel-head [aria-label="关闭"]').click()`);
  await waitFor(`!document.querySelector('.qaqm-download-panel')`, 'close download panel after clear');
  await evaluate(`Array.from(document.querySelectorAll('.nav-item')).find(item => item.dataset.sortId === 'modmarket').click()`);
  await waitFor(`!!document.querySelector('${paw} .paw-post-card:has(.paw-change-kind.edited)')`, 'return to updates after import');
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await evaluate(`document.querySelector('${paw} .paw-post-card:has(.paw-change-kind.edited) .paw-read-button').click()`);
  await waitFor(`document.querySelector('${paw} .paw-summary')?.textContent.includes('1 条未读更新')`, 'mark a single revision read');
  await clickPaw('检查更新');
  await waitFor(`!Array.from(document.querySelectorAll('${paw} button')).some(button => button.textContent === '正在检查…')`, 'repeat check finished');
  assert.ok(await evaluate(`document.querySelector('${paw} .paw-summary').textContent.includes('1 条未读更新')`));
  pawOffline = true;
  await clickPaw('检查更新');
  await waitFor(`document.querySelector('${paw} .paw-alert')?.textContent.includes('已保留上次记录')`, 'partial failure remains visible');
  assert.equal((await handlers.get('pawchive:get-state')({})).postUpdateCount, 1);
  pawOffline = false;
  await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').click()`);
  await evaluate(`Array.from(document.querySelectorAll('.nav-item')).find(item => item.textContent.includes('Mod 下载')).click()`);
  assert.ok(await evaluate(`document.querySelector('${paw} .paw-summary').textContent.includes('1 条未读更新')`));
  passed('Pawchive real IPC/React: pagination, persistent favorites, old-page Edited changes, new IDs, unread state, failure reporting and sanitized detail');
  passed('MEGA folder becomes a source-worker task in the built-in manager; progress, pause, resume, completion and the top bar entry work');
  passed('Pawchive fixed tab order, multiple author tabs, same-author deduplication, per-tab page/draft state, card click/keyboard and import-from-download review');
  await require('./mod-download-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed, setDelayedPost: value => { delayedPost = value; } });
  await evaluate(`document.querySelector('.nav-item[data-sort-id="characters"]').click()`);
  await waitFor(`document.querySelectorAll('.character-card').length > 0`, 'return to characters');
  launchFailure = false;
  const beforeModFixer = snapshot(mods);
  await evaluate(`Array.from(document.querySelectorAll('.character-card')).find(x => (x.getAttribute('aria-label') || x.innerText).includes('安可')).click()`);
  await waitFor(`!!document.querySelector('[data-mod-name]')`, 'Mod view loaded');
  await evaluate(`document.querySelector('[data-mod-name]').click()`);
  await clickText('修复器');
  await waitFor(`document.body.innerText.includes('独立修复器已打开')`, 'Mod detail fixer opened');
  assert.equal(launchRequests.at(-1).file, replacementFixerExe);
  await evaluate(`document.querySelector('[data-mod-name]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 450, clientY: 320 }))`);
  await waitFor(`!!document.querySelector('.mod-context-menu')`, 'Mod context menu');
  assert.equal(await evaluate(`Array.from(document.querySelectorAll('.mod-context-menu button')).filter(b => b.textContent.trim() === '修复器').length`), 1);
  assert.equal(await evaluate(`document.body.innerText.includes('内置修复')`), false);
  await evaluate(`Array.from(document.querySelectorAll('.mod-context-menu button')).find(b => b.textContent.trim() === '修复器').click()`);
  await waitFor(`!document.querySelector('.mod-context-menu')`, 'Mod context fixer opened');
  assert.equal(launchRequests.at(-1).file, replacementFixerExe);
  assert.equal(fixerSelections.length, 4);
  assert.equal(snapshot(mods), beforeModFixer);
  passed('Mod detail and context actions open the saved standalone fixer without a second picker or Mod writes');
  await require('./sortable-order-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed });
  assert.equal(app.getVersion(), require('../app/package.json').version);
  assert.equal(app.getName(), 'QAQ-Revival');
  assert.equal(window.getTitle(), 'QAQ-Revival');
  assert.equal(await evaluate('document.title'), 'QAQ-Revival');
  assert.equal(await evaluate(`document.querySelector('.app-topbar .logo')?.textContent.trim()`), 'QAQR');
  assert.equal([...handlers.keys()].some(name => name.startsWith('updater:') || ['check-for-updates', 'download-update'].includes(name)), false);
  assert.equal(await evaluate(`Object.keys(window.api).some(key => /^updater/.test(key) || ['checkForUpdates', 'downloadUpdate', 'onUpdateAvailable', 'onUpdateDownloaded'].includes(key))`), false);
  await require('./settings-smoke.cjs')({ evaluate, waitFor, captureUI, window, passed, handlers, root, setSelection: result => { nextFixerSelection = result; } });
  await waitFor(`document.querySelector('.settings-view')?.textContent.includes('QAQ-Revival')`, 'release about section');
  assert.equal(await evaluate(`document.querySelector('.settings-view').textContent.includes('软件更新')`), false);
  await captureUI('revival-settings.png');
  passed('Release identity, manifest version, window title, removed software updater IPC/API and settings verified');
  await window.loadFile(path.join(process.resourcesPath, 'app/out/renderer/index.html'));
  await waitFor(`!!document.querySelector('.batch-import-trigger-btn')`, 'import regression starts on character list');
  const [surfaceWidth, surfaceHeight] = window.getSize();
  window.setSize(surfaceWidth + 1, surfaceHeight);
  window.setSize(surfaceWidth, surfaceHeight);
  await require('./import-group-smoke.cjs')({ evaluate, waitFor, captureUI, window, root, passed, setSelection: result => { nextFixerSelection = result; } });
  await require('./post-links-smoke.cjs')({ evaluate, waitFor, captureUI, window, root, passed, handlers, attachmentRequests, attachmentBytes, externalLinks, protectedLink, protectedNormal, revivalChildren, setSelection: result => { nextFixerSelection = result; } });
  await checkSoftwareUpdates();
  fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: true, electron: process.versions.electron, checks }, null, 2));
  app.exit(0);
}
main().catch(async error => {
  fs.writeFileSync(path.join(root, 'report.json'), JSON.stringify({ success: false, checks, error: error.stack }, null, 2));
  try {
    if (window) await Promise.race([
      window.webContents.capturePage().then(image => fs.writeFileSync(path.join(root, 'failure.png'), image.toPNG())),
      delay(2000)
    ]);
  } catch {}
  app.exit(1);
});
