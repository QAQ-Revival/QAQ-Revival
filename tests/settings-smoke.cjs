const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

// One screenshot per preset (dark mode), plus accent, wallpaper and import checks; ends on the default look.
async function testAppearanceStudio({ evaluate, waitFor, captureUI, click, setSelection, root, window }) {
  const electron = require('electron');
  const { THEME_PRESETS } = await import('../app/src/renderer/app/themePresets.js');
  const rootVar = name => `getComputedStyle(document.documentElement).getPropertyValue(${JSON.stringify(name)}).trim()`;
  const typeInto = (selector, value) => evaluate(`(async () => {
    const input = document.querySelector(${JSON.stringify(selector)});
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, ${JSON.stringify(value)});
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await new Promise(resolve => setTimeout(resolve, 0));
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    return true;
  })()`);
  await waitFor(`document.querySelectorAll('#settings-palette [data-preset]').length === ${THEME_PRESETS.length}`, 'theme presets listed');
  // Cards keep their natural height: the tallest one is only a little more than its own content.
  const presetCardsCompact = `[...document.querySelectorAll('.theme-preset')].every(card => card.getBoundingClientRect().height <= [...card.children].reduce((sum, child) => sum + child.getBoundingClientRect().height, 0) + 40)`;
  assert.ok(await evaluate(presetCardsCompact), 'preset cards are compact');
  assert.equal(await evaluate(`document.querySelector('#settings-palette [data-preset="default"]').getAttribute('aria-pressed')`), 'true', 'default preset is selected by default');
  assert.equal(await evaluate(`document.documentElement.style.getPropertyValue('--bg')`), '', 'the default preset leaves tokens.css alone');
  for (const preset of THEME_PRESETS.filter(item => item.id !== 'default')) {
    await click(`#settings-palette [data-preset="${preset.id}"]`);
    await waitFor(`${rootVar('--bg')} === ${JSON.stringify(preset.palettes.dark.bg)} && document.querySelector('#settings-palette [data-preset="${preset.id}"]').getAttribute('aria-pressed') === 'true'`, 'preset ' + preset.id);
    await evaluate(`document.querySelector('#settings-palette').scrollIntoView({ block: 'start' })`);
    await captureUI(`settings-theme-${preset.id}.png`);
  }
  // A light accent takes dark text; a mid grey is nudged and says so.
  await typeInto('[aria-label="强调色色值"]', '#ffe14d');
  await waitFor(`${rootVar('--accent')} === '#ffe14d' && ${rootVar('--accent-fg')} !== '#ffffff'`, 'light accent gets dark text');
  await captureUI('settings-theme-accent.png');
  await typeInto('[aria-label="强调色色值"]', '#7a7a7a');
  await waitFor(`document.querySelector('.accent-contrast')?.dataset.adjusted === 'true' && ${rootVar('--accent')} !== '#7a7a7a'`, 'weak accent nudged');
  await evaluate(`[...document.querySelectorAll('#settings-palette .system-button')].find(b => b.textContent.trim() === '跟随主题').click()`);
  await waitFor(`!document.querySelector('[aria-label="选择强调色"]')?.closest('.accent-control')?.textContent.includes('跟随主题')`, 'accent follows the theme again');
  // Theme files: export carries no image, hostile input changes nothing, a valid file applies.
  const exported = path.join(root, 'appearance-export.json');
  const originalSave = electron.dialog.showSaveDialog;
  electron.dialog.showSaveDialog = async () => ({ canceled: false, filePath: exported });
  try {
    await click('[data-action="export-appearance"]');
    await waitFor(`document.querySelector('.toast')?.textContent.includes('外观已导出')`, 'appearance exported');
  } finally { electron.dialog.showSaveDialog = originalSave; }
  const shared = JSON.parse(fs.readFileSync(exported, 'utf8'));
  assert.equal(shared.format, 'qaqr-appearance');
  assert.equal(shared.preset, 'contrast');
  assert.equal(JSON.stringify(shared).includes('file:'), false);
  const hostile = path.join(root, 'appearance-hostile.json');
  fs.writeFileSync(hostile, JSON.stringify({ format: 'qaqr-appearance', version: 1, preset: 'forest', accent: '#fff;background:url(https://example.invalid/x)' }));
  setSelection({ canceled: false, filePaths: [hostile] });
  await click('[data-action="import-appearance"]');
  await waitFor(`document.querySelector('.toast.toast-error')?.textContent.includes('accent')`, 'hostile appearance rejected');
  assert.equal(await evaluate(`document.querySelector('#settings-palette [data-preset="contrast"]').getAttribute('aria-pressed')`), 'true', 'nothing applied');
  const valid = path.join(root, 'appearance-valid.json');
  fs.writeFileSync(valid, JSON.stringify({ format: 'qaqr-appearance', version: 1, preset: 'forest', accent: null, extra: 'ignored' }));
  setSelection({ canceled: false, filePaths: [valid] });
  await click('[data-action="import-appearance"]');
  await waitFor(`document.querySelector('#settings-palette [data-preset="forest"]').getAttribute('aria-pressed') === 'true' && document.querySelector('.toast')?.textContent.includes('extra')`, 'valid appearance imported');
  // Wallpaper: a local image, keyboard focal point, then cleared.
  const image = path.join(root, 'wallpaper #1.png');
  fs.writeFileSync(image, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGPQiFrwrMcGAAk/AtGRtD6hAAAAAElFTkSuQmCC', 'base64'));
  setSelection({ canceled: false, filePaths: [image] });
  await click('[data-action="choose-wallpaper"]');
  await waitFor(`!!document.querySelector('.app-container.custom-bg-active') && !!document.querySelector('.wallpaper-focus-dot')`, 'wallpaper applied');
  await evaluate(`document.querySelector('.wallpaper-focus-dot').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', shiftKey: true, bubbles: true }))`);
  await waitFor(`document.querySelector('.app-container').style.getPropertyValue('--custom-bg-focus-x') === '40%'`, 'focal point moves the wallpaper');
  await evaluate(`document.querySelector('#settings-wallpaper').scrollIntoView({ block: 'start' })`);
  await captureUI('settings-wallpaper.png');
  // Narrow window: nothing on the page scrolls sideways and the preset cards stay compact.
  const size = window.getSize();
  window.setSize(1000, 700);
  try {
    await waitFor(`innerWidth <= 1000`, 'narrow appearance window');
    const overflow = `[...document.querySelectorAll('#settings-palette, #settings-wallpaper, #settings-theme-share')].every(section => section.scrollWidth <= section.clientWidth + 1) && document.querySelector('.system-settings-pane').scrollWidth <= document.querySelector('.system-settings-pane').clientWidth + 1`;
    assert.ok(await evaluate(overflow), 'appearance sections fit a narrow window');
    assert.ok(await evaluate(presetCardsCompact), 'preset cards are compact in a narrow window');
    for (const [id, name] of [['palette', 'palette'], ['wallpaper', 'wallpaper'], ['theme-share', 'share']]) {
      await evaluate(`document.querySelector('#settings-${id}').scrollIntoView({ block: 'start' })`);
      await captureUI(`settings-appearance-narrow-${name}.png`);
    }
  } finally { window.setSize(...size); }
  await click('[data-action="clear-wallpaper"]');
  await waitFor(`!document.querySelector('.app-container.custom-bg-active')`, 'wallpaper cleared');
  await evaluate(`[...document.querySelectorAll('#settings-palette .system-button')].find(b => b.textContent.trim() === '恢复默认').click()`);
  await waitFor(`getComputedStyle(document.body).backgroundColor === 'rgb(17, 16, 21)' && document.documentElement.style.getPropertyValue('--bg') === ''`, 'default appearance restored');
}

module.exports = async function testSettings({ evaluate, waitFor, captureUI, window, passed, handlers, setSelection, root }) {
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const category = async id => {
    await click(`[data-category="${id}"]`);
    await waitFor(`document.querySelector('[data-category="${id}"][aria-current="page"]') !== null`, 'settings category ' + id);
  };
  await click('.game-selector-trigger');
  await waitFor(`!!document.querySelector('#game-menu')`, 'choose current game before settings');
  await click('.game-selector-option[data-sort-id="endfield"]');
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('明日方舟终末地')`, 'current game is Endfield');
  await evaluate(`sessionStorage.removeItem('qaqm.settings.game')`);
  await click('.topbar-settings');
  await waitFor(`!!document.querySelector('[data-category="general"]')`, 'settings navigation loaded');
  await category('general');
  await waitFor(`!!document.querySelector('#settings-window .system-choice')`, 'global settings loaded');
  assert.equal((await evaluate('window.api.overlayGetSettings()')).settings.persistBridgeCacheSize, null);
  assert.equal(await evaluate(`!!document.querySelector('[aria-label="保留最近使用的 Mod 状态数值"]')`), false);
  await category('persist');
  await waitFor(`document.querySelectorAll('[data-persist-game]').length >= 2`, 'per-game persistence cards');
  await category('general');
  passed('Persistence settings use a dedicated per-game management page with unlimited storage');
  assert.equal(await evaluate(`document.querySelectorAll('.nav-menu [aria-label="系统设置"]').length`), 0);
  assert.equal(handlers.has('autoinstall:check-first-run'), false);
  assert.equal(await evaluate(`'autoinstallCheckFirstRun' in window.api`), false);
  assert.equal(await evaluate(`document.body.textContent.includes('安装向导')`), false);
  await captureUI('settings-general.png');
  await click('#settings-window .system-choice');
  await waitFor(`document.querySelector('#settings-window .system-choice').getAttribute('aria-pressed') === 'true'`, 'close behavior persisted');
  assert.equal((await evaluate('window.api.getCloseBehavior()')).closeBehavior, 'ask');
  assert.equal(await evaluate(`!!document.querySelector('[data-category="games"]')`), false);
  await click('.topbar-game-settings');
  await waitFor(`document.querySelector('.system-game-detail')?.dataset.gameId === 'endfield'`, 'current game settings');
  await captureUI('settings-current-game.png');
  const before = await evaluate('window.api.getConfig()');
  const editedExe = path.join(root, 'settings-other-game.exe');
  fs.writeFileSync(editedExe, 'Synthetic settings fixture, never executed');
  setSelection({ canceled: false, filePaths: [editedExe] });
  await click('[aria-label="选择 游戏程序"]');
  await waitFor(`document.querySelector('[aria-label="游戏程序"]')?.value === ${JSON.stringify(editedExe)}`, 'current game path saved');
  assert.equal((await evaluate(`window.api.gameGetSettings('endfield')`)).game.gamePath, editedExe);
  const officialLauncher = path.join(root, 'settings-official', 'launcher.exe');
  fs.mkdirSync(path.dirname(officialLauncher), { recursive: true });
  fs.writeFileSync(officialLauncher, 'Synthetic official launcher, never executed');
  setSelection({ canceled: false, filePaths: [officialLauncher] });
  await click('[aria-label="选择 官方启动器"]');
  await waitFor(`document.querySelector('[aria-label="官方启动器"]')?.value === ${JSON.stringify(officialLauncher)}`, 'official launcher path saved');
  assert.equal((await evaluate(`window.api.gameGetSettings('endfield')`)).game.officialLauncherPath, officialLauncher);
  setSelection({ canceled: true, filePaths: [] });
  await click('[aria-label="选择 游戏程序"]');
  await waitFor(`document.querySelector('.system-game-detail')?.getAttribute('aria-busy') === 'false'`, 'canceled picker');
  assert.equal((await evaluate(`window.api.gameGetSettings('endfield')`)).game.gamePath, editedExe);
  const newMods = path.join(root, 'settings-endfield', 'Mods');
  fs.mkdirSync(newMods, { recursive: true });
  // The Mods folder and the loader belong to the loader module of the game.
  await click('[data-section="loader-overview"]');
  await waitFor(`!!document.querySelector('.settings-page[data-page="loader-overview"]:not([hidden]) [aria-label="选择 Mods 文件夹"]')`, 'loader overview page');
  setSelection({ canceled: false, filePaths: [newMods] });
  await click('.settings-page[data-page="loader-overview"] [aria-label="选择 Mods 文件夹"]');
  await waitFor(`document.querySelector('[aria-label="Mods 文件夹"]')?.value === ${JSON.stringify(newMods)}`, 'scoped Mods path saved');
  setSelection({ canceled: false, filePaths: [editedExe] });
  await click('[aria-label="选择 XXMI 启动器"]');
  await waitFor(`document.querySelector('[aria-label="XXMI 启动器"]')?.value === ${JSON.stringify(editedExe)}`, 'scoped loader saved');
  const after = await evaluate('window.api.getConfig()');
  assert.equal(after.config.games.find(g => g.id === 'wuthering-waves').modFolderPath, before.config.games.find(g => g.id === 'wuthering-waves').modFolderPath);
  assert.equal(after.config.games.find(g => g.id === 'wuthering-waves').modLoaderPath, before.config.games.find(g => g.id === 'wuthering-waves').modLoaderPath);
  assert.equal(after.config.games.find(g => g.id === 'wuthering-waves').officialLauncherPath, before.config.games.find(g => g.id === 'wuthering-waves').officialLauncherPath);
  assert.ok((await evaluate(`window.api.selectGamePath('missing-game')`)).error);
  await captureUI('settings-game-paths.png');
  await click('.game-selector-trigger');
  await waitFor(`!!document.querySelector('#game-menu')`, 'game switch while settings open');
  await click('.game-selector-option[data-sort-id="wuthering-waves"]');
  await waitFor(`document.querySelector('.system-game-detail')?.dataset.gameId === 'wuthering-waves'`, 'game settings follow active game');
  // File dialogs keep the captured target even if the sidebar changes meanwhile.
  let finishPicker;
  setSelection(new Promise(resolve => { finishPicker = resolve; }));
  const pendingSelection = handlers.get('select-game-path')({}, 'endfield');
  await evaluate(`window.api.gameSwitch('wuthering-waves')`);
  finishPicker({ canceled: false, filePaths: [editedExe] });
  assert.equal((await pendingSelection).success, true);
  assert.equal((await evaluate('window.api.getConfig()')).config.activeGameId, 'wuthering-waves');
  assert.equal((await evaluate(`window.api.gameGetSettings('endfield')`)).game.gamePath, editedExe);
  passed('Game Settings follows the sidebar selection; edits and canceled or delayed pickers preserve other games');
  await click('.topbar-settings');
  await category('general');
  assert.equal((await evaluate('window.api.getCloseBehavior()')).closeBehavior, 'ask');
  await waitFor(`!!document.querySelector('[aria-label="下载目录"]')?.value`, 'shared download path loaded');
  assert.equal(await evaluate(`!!document.querySelector('#settings-server')`), false);
  assert.equal(await evaluate(`!!document.querySelector('[aria-label="服务地址"]')`), false);
  const cache = path.join(root, 'settings-downloads');
  fs.mkdirSync(cache, { recursive: true });
  setSelection({ canceled: false, filePaths: [cache] });
  await click('[aria-label="选择 下载目录"]');
  await waitFor(`document.querySelector('[aria-label="下载目录"]')?.value === ${JSON.stringify(cache)}`, 'shared download folder saved');
  assert.equal((await evaluate('window.api.marketGetDownloadSettings()')).cacheDir, cache);
  await category('about');
  await click('.topbar-download-button');
  await waitFor(`!!document.querySelector('[aria-label="下载设置"]')`, 'download settings shortcut');
  await click('[aria-label="下载设置"]');
  await waitFor(`!!document.querySelector('[data-category="general"][aria-current="page"]') && !!document.querySelector('[aria-label="下载目录"]')`, 'central download settings shortcut');
  await window.loadFile(path.join(process.resourcesPath, 'app/out/renderer/index.html'));
  await waitFor(`!!document.querySelector('.topbar-settings')`, 'settings persistence reload');
  await click('.topbar-settings');
  await waitFor(`document.querySelector('[aria-label="下载目录"]')?.value === ${JSON.stringify(cache)}`, 'download directory survives reload');
  await click('.topbar-game-settings');
  await waitFor(`document.querySelector('.system-game-detail')?.dataset.gameId === 'wuthering-waves'`, 'game settings follows sidebar after reload');
  assert.equal((await evaluate(`window.api.gameGetSettings('endfield')`)).game.gamePath, editedExe);
  assert.equal((await evaluate('window.api.getCloseBehavior()')).closeBehavior, 'ask');
  await click('.topbar-settings');
  await category('shortcuts');
  assert.ok(await evaluate(`!!document.querySelector('#settings-overlay kbd')?.textContent`));
  await evaluate(`Array.from(document.querySelectorAll('.system-button')).find(b => b.textContent === '修改快捷键').click()`);
  await waitFor(`document.activeElement?.getAttribute('aria-label') === '录制快捷键'`, 'hotkey recording autofocus');
  await evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  assert.equal(await evaluate(`!!document.querySelector('[aria-label="录制快捷键"]')`), false);
  // Updating a loader from a package belongs to the components it updates.
  await click('[data-section="loader-components"]');
  await waitFor(`document.querySelector('#settings-updates')?.textContent.includes('更新 XXMI 启动器')`, 'package updates on the components page');
  setSelection({ canceled: true, filePaths: [] });
  const packageUpdate = `[...document.querySelectorAll('#settings-updates .system-button')][0]`;
  await evaluate(`${packageUpdate}.click()`);
  await waitFor(`!${packageUpdate}.disabled && ${packageUpdate}.textContent === '选择更新包'`, 'cancel the package picker');
  assert.equal(await evaluate(`!!document.querySelector('.toast.toast-error')`), false);
  await category('maintenance');
  assert.equal(await evaluate(`document.querySelector('.settings-view').textContent.includes('安装向导')`), false);
  await waitFor(`document.querySelectorAll('[data-cache-bucket]').length >= 3`, 'storage buckets listed');
  await evaluate(`document.querySelector('[data-cache-bucket]').scrollIntoView({ block: 'center' })`);
  await captureUI('settings-maintenance.png');
  await category('appearance');
  await waitFor(`document.querySelectorAll('#settings-theme .segmented button').length === 3`, 'theme modes');
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('#settings-theme .segmented button')].map(e => e.textContent.trim())`), ['深色', '浅色', '跟随系统']);
  assert.equal(await evaluate(`document.documentElement.dataset.theme`), 'dark', 'dark is the default theme');
  await evaluate(`[...document.querySelectorAll('#settings-theme .segmented button')].find(e => e.textContent.trim() === '浅色').click()`);
  await waitFor(`document.documentElement.dataset.theme === 'light' && getComputedStyle(document.body).backgroundColor === 'rgb(243, 242, 245)'`, 'light theme styles apply');
  await window.loadFile(path.join(process.resourcesPath, 'app/out/renderer/index.html'));
  await waitFor(`!!document.querySelector('.topbar-settings') && document.documentElement.dataset.theme === 'light'`, 'theme survives reload');
  await click('.topbar-settings');
  await waitFor(`!!document.querySelector('#settings-theme .segmented button')`, 'return to appearance');
  await evaluate(`[...document.querySelectorAll('#settings-theme .segmented button')].find(e => e.textContent.trim() === '深色').click()`);
  await waitFor(`document.documentElement.dataset.theme === 'dark' && getComputedStyle(document.body).backgroundColor === 'rgb(17, 16, 21)'`, 'dark theme styles restore');
  passed('Theme mode is offline, survives a reload and has no entitlement records');
  // Electron 28's hidden offscreen compositor needs a resize after a same-size reload.
  const [surfaceWidth, surfaceHeight] = window.getSize();
  window.setSize(surfaceWidth + 1, surfaceHeight);
  window.setSize(surfaceWidth, surfaceHeight);
  await captureUI('settings-appearance.png');
  await testAppearanceStudio({ evaluate, waitFor, captureUI, click, setSelection, root, window });
  passed('Appearance: colour presets, accent foreground by contrast, wallpaper focal point and validated theme files');
  const size = window.getSize();
  window.setSize(1000, 700);
  await click('.topbar-game-settings');
  await waitFor(`!!document.querySelector('.system-game-detail')`, 'game at small viewport');
  await captureUI('settings-compact.png');
  assert.ok(await evaluate(`document.querySelector('.topbar-settings').getBoundingClientRect().bottom <= innerHeight`));
  assert.ok(await evaluate(`document.querySelector('.system-settings-pane').scrollWidth <= document.querySelector('.system-settings-pane').clientWidth + 1`));
  window.setSize(...size);
  await click('.topbar-settings');
  await category('about');
  await waitFor(`document.querySelector('.system-version')?.textContent === ${JSON.stringify(require('../app/package.json').version)}`, 'about version');
  passed('Settings: fixed footer entry, no wizard, categorized global preferences, independent per-game paths, cancellation, shared download storage, keyboard access and compact layout');
};
