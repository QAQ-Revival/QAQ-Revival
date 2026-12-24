const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, window, evaluate, waitFor, captureUI, handlers, root, profile, passed, launchRequests, selectNativeAction }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const preview = require('./arknights-preview-smoke.cjs')({ window, evaluate, waitFor, click, captureUI, call, root, passed, electron, handlers });
  const png = electron.nativeImage.createFromBitmap(Buffer.from([0x70, 0x90, 0xe0, 0xff]), { width: 1, height: 1 }).toPNG();
  const game = (await call('game:list')).games.find(item => item.id === 'arknights');
  assert.equal(game.launchMode, 'ARKNIGHTS');
  assert.equal(game.modFolderPath, path.join(root, 'data/Arknights/Mods'));
  const source = path.join(root, 'arknights-pc');
  fs.mkdirSync(source);
  fs.writeFileSync(path.join(source, 'illust_char_4215_buddy_mh_2.png'), png);
  const { createRequire } = require('node:module');
  const runtimeRequire = createRequire(path.join(process.resourcesPath, 'app/package.json'));
  const floating = runtimeRequire('./out/main/overlay/window.cjs');
  const prewarmed = await floating.createOverlayWindow();
  assert.equal(floating.overlayShowsLibrary(), false);
  await call('game:switch', 'arknights');
  await waitFor(`document.querySelector('.game-selector-trigger')?.textContent.includes('明日方舟')`, 'Arknights selected');
  assert.equal(await evaluate(`document.querySelector('.launch-button-direct')?.getAttribute('aria-label')`), 'Mod 启动');
  assert.equal(await evaluate(`document.querySelector('.launch-button-direct')?.textContent.trim()`), 'Mod 启动');
  const characters = await call('get-characters');
  assert(characters.characters.some(item => item.name === '罗德岛隐秘队'), JSON.stringify(characters).slice(0, 2000));
  assert(characters.characters.length > 400);
  const combined = path.join(root, "mlyss-collection");
  fs.mkdirSync(combined);
  const bundles = ["chararts/char_249_mlyss.ab", "arts/dynchars/char_249_mlyss_2.ab"];
  const mapped = ["illust_char_249_mlyss_1.png", "build_char_249_mlyss.png", "dyn_illust_char_249_mlyss.png"].map((file, i) => {
    fs.writeFileSync(path.join(combined, file), png);
    return { file, target: file, bundle: bundles[Number(i === 2)] };
  });
  fs.writeFileSync(path.join(combined, ".qaqr-resources.json"), JSON.stringify({ schemaVersion: 1, resources: mapped }));
  const split = await call("add-mod", { characterName: "缪尔赛思", filePath: combined, modInfo: { name: "原皮 · 动态立绘＋小人" } });
  // A package is only a container: each part it holds becomes a version in the folder of that part.
  const mlyss = ["原皮 · 动态立绘", "原皮 · 基建小人", "原皮 · 立绘 · 默认"].map(part => part + "›版本 1");
  assert.equal(split.modCount, 3, JSON.stringify(split));
  assert.deepEqual(split.versions.map(item => item.characterName + "/" + item.modName).sort(), mlyss.map(name => "缪尔赛思/" + name).sort());
  const pieces = (await call("get-mods", "缪尔赛思")).mods;
  assert.deepEqual(pieces.map(item => item.name).sort(), mlyss.slice().sort());
  for (const item of pieces) {
    assert.equal(item.enabled, false);
    assert.equal(item.arknightsScope.bundles.length, 1);
    assert.ok(item.path.startsWith(path.join(root, "data/Arknights/Mods/干员/缪尔赛思") + path.sep), item.path);
  }
  const everything = await call("arknights:use-versions", { use: split.versions });
  assert.equal(everything.success, true, JSON.stringify(everything));
  assert.equal((await call("arknights:status")).sync.fileCount, 3);
  assert.equal((await call("toggle-mod", { characterName: "缪尔赛思", modName: mlyss[0], enable: false })).success, true);
  assert.deepEqual((await call("get-mods", "缪尔赛思")).mods.filter(m => m.enabled).map(m => m.name).sort(), mlyss.slice(1).sort());
  assert.equal((await call("arknights:use-versions", { release: split.versions })).success, true);
  assert.equal((await call("arknights:status")).sync.fileCount, 0);
  passed("An import is cut by part into versions that are used together once and switched one by one");
  const skinPart = '露营时间喵！ · 立绘', named = version => skinPart + '›' + version;
  const imported = await call('add-mod', { characterName: '艾露猫', filePath: source, modInfo: { name: 'PC sample' } });
  assert.equal(imported.success, true, JSON.stringify(imported));
  assert.equal(imported.modName, named('PC sample'));
  const duplicate = await call('add-mod', { characterName: '艾露猫', filePath: source, modInfo: { name: 'exact duplicate' } });
  assert.equal(duplicate.skippedVersions?.[0]?.status, 'identical', JSON.stringify(duplicate));
  assert.deepEqual(duplicate.versions, []);
  const similar = path.join(root, 'near-look');
  fs.mkdirSync(similar);
  fs.writeFileSync(path.join(similar, 'illust_char_4215_buddy_mh_2.png'), electron.nativeImage.createFromBitmap(
    Buffer.from([0x70,0x90,0xe1,0xff]), {width:1,height:1}).toPNG());
  const pendingReview = call('add-mod', {characterName:'艾露猫', filePath:similar, modInfo:{name:'near duplicate'}});
  const deadline = Date.now()+12000;
  let answered = false;
  while (Date.now()<deadline && !answered) {
    const modal = electron.BrowserWindow.getAllWindows().find(w=>w.webContents.getURL().endsWith('/arknights-compare.html'));
    if (modal) answered = await modal.webContents.executeJavaScript(`(() => {
      const btn=document.querySelector('[data-import-skip]');
      if(!btn || !document.querySelector('[data-ready="true"]')) return false;
      setTimeout(()=>btn.click(),40);return true;
    })()`).catch(()=>false);
    if (!answered) await new Promise(resolve=>setTimeout(resolve,80));
  }
  assert.ok(answered, 'Similar import must open a visual comparison');
  assert.equal((await pendingReview).skippedVersions?.[0]?.status,'similar');
  assert.ok(fs.existsSync(path.join(similar,'illust_char_4215_buddy_mh_2.png')));
  passed('Exact copies skip silently and a visually similar import waits for its own decision');
  let mods = await call('get-mods', '艾露猫');
  assert.equal(mods.mods[0].enabled, false);
  assert(mods.mods[0].previewUrl);
  const toggle = await call('toggle-mod', { characterName: '艾露猫', modName: named('PC sample'), enable: true });
  assert.equal(toggle.success, true, JSON.stringify(toggle));
  let state = await call('arknights:status');
  assert.equal(state.singleModReloadSupported, true);
  assert.equal(state.sync.modCount, 1);
  assert.equal(state.sync.fileCount, 1);
  const otherSource = path.join(root, 'arknights-other');
  fs.mkdirSync(otherSource);
  fs.writeFileSync(path.join(otherSource, 'illust_char_4215_buddy_mh_2.png'), electron.nativeImage.createFromBitmap(Buffer.from([0xff, 0x10, 0x20, 0xff]), { width: 1, height: 1 }).toPNG());
  const second = await call('add-mod', { characterName: '艾露猫', filePath: otherSource, modInfo: { name: 'other look' } });
  assert.equal(second.success, true);
  const swapped = await call('toggle-mod', { characterName: '艾露猫', modName: named('other look'), enable: true });
  assert.equal(swapped.success, true, JSON.stringify(swapped));
  assert.deepEqual(swapped.displaced, [named('PC sample')]);
  assert.deepEqual((await call('get-mods', '艾露猫')).mods.filter(mod => mod.enabled).map(mod => mod.name), [named('other look')]);
  assert.deepEqual(fs.readdirSync(path.join(root, 'data/Arknights/Mods/干员/罗德岛隐秘队', skinPart)).sort(), ['DISABLED_PC sample', 'other look']);
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: named('other look'), enable: false })).success, true);
  passed('One version of a part is in use at a time, and only a version folder that is off carries the DISABLED_ prefix');

  const bundleSource = path.join(root, 'arknights-bundle');
  fs.mkdirSync(bundleSource);
  fs.writeFileSync(path.join(bundleSource, 'char_4215_buddy.ab'), 'UnityFS');
  const { modName: pending } = await call('add-mod', { characterName: '艾露猫', filePath: bundleSource, modInfo: { name: 'mobile pending' } });
  assert.equal(pending, '未识别›mobile pending');
  assert((await call('toggle-mod', { characterName: '艾露猫', modName: pending, enable: true })).error);
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  assert.equal((await call('overlay-toggle-mod', { characterName: '艾露猫', modName: named('PC sample'), enabled: true })).success, true);
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  assert.equal((await call('overlay-toggle-mod', { characterName: '艾露猫', modName: named('PC sample'), enabled: false })).success, true);
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  const presets = runtimeRequire('./out/main/presets/service.cjs');
  const applied = await presets.applyPresetModsForGame({ mods: [{ characterName: '艾露猫', modName: named('PC sample') }] }, 'arknights');
  assert.equal(applied.success, true); presets.notifyPresetApplicationChanged('arknights');
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  const hidden = await call('character:set-hidden', { characterName: '艾露猫', hidden: true, gameId: 'arknights' });
  assert.equal(hidden.success, true, JSON.stringify(hidden));
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  assert.equal((await call('character:set-hidden', { characterName: '艾露猫', hidden: false, gameId: 'arknights' })).success, true);
  passed('Raw bundles are blocked until conversion; disabling, applying a preset and hiding an operator update the external M4A directory');

  // Animated artwork and a voice pack: one more part, and one the PC client cannot replace.
  const model = 'dyn_illust_char_4215_buddy_mh_2';
  const modelSource = path.join(root, 'arknights-model');
  fs.mkdirSync(modelSource);
  const turn = (time, angle) => ({ bones: { root: { rotate: [{ time: 0, angle: 0 }, { time, angle }] } } });
  fs.writeFileSync(path.join(modelSource, model + '.json'), JSON.stringify({
    skeleton: { spine: '3.8.99' }, bones: [{ name: 'root' }], slots: [{ name: 'body', bone: 'root', attachment: 'body' }],
    skins: [{ name: 'default', attachments: { body: { body: { width: 40, height: 40 } } } }],
    animations: { Attack: {}, Default: {}, Die: {}, Idle: turn(1, 90), Skill_1_Attack: {}, Skill_1_Begin: {}, Skill_1_End: {}, Skill_1_Loop: {}, Interact: turn(2, -90) }
  }));
  fs.writeFileSync(path.join(modelSource, model + '.atlas'), `\n${model}.png\nsize: 4,4\nformat: RGBA8888\nfilter: Linear,Linear\nrepeat: none\nbody\n  rotate: false\n  xy: 0, 0\n  size: 4, 4\n  orig: 4, 4\n  offset: 0, 0\n  index: -1\n`);
  fs.writeFileSync(path.join(modelSource, model + '.png'), electron.nativeImage.createFromBitmap(Buffer.alloc(64, 0xff), { width: 4, height: 4 }).toPNG());
  const moving = await call('add-mod', { characterName: '艾露猫', filePath: modelSource, modInfo: { name: 'PC model' } });
  assert.equal(moving.modName, '露营时间喵！ · 动态立绘›PC model', JSON.stringify(moving));
  const voiceSource = path.join(root, 'arknights-voice', 'voice_cn');
  fs.mkdirSync(voiceSource, { recursive: true });
  fs.writeFileSync(path.join(voiceSource, 'char_4215_buddy.ab'), 'UnityFS');
  preview.writeSounds(voiceSource);
  const voice = await call('add-mod', { characterName: '艾露猫', filePath: path.dirname(voiceSource), modInfo: { name: '语音包' } });
  assert.match(voice.modName, /^语音 · 中文›/, JSON.stringify(voice));
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters', characterName: '艾露猫' } }))`);
  // Open through the actual character card to exercise the normal manager route.
  await waitFor(`[...document.querySelectorAll('.character-card')].some(card => card.textContent.includes('罗德岛隐秘队'))`, 'operator card');
  await evaluate(`[...document.querySelectorAll('.character-card')].find(card => card.textContent.includes('罗德岛隐秘队')).click()`);
  await waitFor(`!!document.querySelector('.mod-view-container')`, 'M4A Mod library');
  assert.equal(await evaluate(`!!document.querySelector('.arknights-library-notice:not(.is-error)')`), false);
  // An operator's page has its parts and what the game has now. Nothing lists or switches whole packages.
  const partOf = role => `[data-ak-part="${role === 'dynamic' ? 'arts/dynchars/char_4215_buddy_mh#2.ab::dynamic' : 'skinpack/char_4215_buddy.ab::illustration'}::char_4215_buddy_mh#2"]`;
  await waitFor(`!!document.querySelector('.ak-parts ${partOf('illustration')}') && !!document.querySelector('${partOf('dynamic')}') && [...document.querySelectorAll('[data-ak-part^="raw:"]')].length === 2`, 'every part with a version is listed');
  assert.equal(await evaluate(`[...document.querySelectorAll('.ak-view-switch [data-ak-view]')].map(button => button.textContent).join()`), '按部位,游戏内资源');
  assert.equal(await evaluate(`!!document.querySelector('.mod-row [role="switch"], [data-mod-name], .appearance-section-tab')`), false);
  const sample = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === named('PC sample'));
  const canvasDrawn = `(() => { const canvas = document.querySelector('.ak-preview-canvas'); if (!canvas?.width) return false; const copy = document.createElement('canvas'); copy.width = canvas.width; copy.height = canvas.height; const context = copy.getContext('2d'); context.drawImage(canvas, 0, 0); return context.getImageData(canvas.width >> 1, canvas.height >> 1, 1, 1).data[3] > 0; })()`;
  try {
    // The resource entries sit in the title bar, not in a column of their own.
    assert.equal(await evaluate(`[...document.querySelectorAll('.ak-view-switch, .ak-resource-entry')].every(node => node.closest('.mod-view-titlebar-actions'))`), true);
    // Light theme, as the user runs it.
    await evaluate(`document.documentElement.setAttribute('data-theme', 'light')`);
    await evaluate(`localStorage.removeItem('qaqr.arknights.previewHeight')`);
    await click(partOf('dynamic'));
    await waitFor(`document.querySelector('.ak-part-card[data-ak-version$="›PC model"] .ak-inline-preview')?.dataset.ready === 'true' && !!document.querySelector('.ak-inline-view .ak-preview-canvas')?.spineView`, 'the version of the part plays directly');
    // The white square the skeleton draws covers the middle of the canvas.
    await waitFor(canvasDrawn, 'inline skeleton drawn');
    // The controls start where the panel's other sections do; the default framing lies inside the canvas.
    assert.equal(await evaluate(`(() => { const box = document.querySelector('.ak-inline-preview'); const inset = parseFloat(getComputedStyle(box).paddingLeft); return document.querySelector('.ak-inline-view .ak-preview-controls').getBoundingClientRect().left - box.getBoundingClientRect().left >= inset - 0.5; })()`), true);
    assert.equal(await evaluate(`(() => { const canvas = document.querySelector('.ak-inline-view .ak-preview-canvas'); const view = canvas.spineView; view.resetCamera(); return view.camera.zoom * view.bounds.width <= canvas.width + 1 && view.camera.zoom * view.bounds.height <= canvas.height + 1; })()`), true);
    // The progress bar moves the animation to the time it is set to, paused or not.
    await evaluate(`[...document.querySelectorAll('.ak-inline-view .ak-preview-controls button')][0].click()`);
    await evaluate(`(() => { const range = document.querySelector('.ak-inline-view .ak-seekbar input'); range.value = '0.5'; range.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    assert.equal(await evaluate(`Math.abs(document.querySelector('.ak-inline-view .ak-preview-canvas').spineView.time - 0.5) < 0.02`), true);
    // The animation's controls float over the picture in full screen; they are part of the player.
    assert.equal(await evaluate(`!!document.querySelector('.ak-inline-view .ak-preview-player .ak-preview-overlay .ak-seekbar') && !!document.querySelector('.ak-inline-view .ak-preview-player .ak-preview-overlay .ak-preview-controls')`), true);
    // A new height keeps the animation where it was and what is in view; the height is remembered.
    const before = await evaluate(`(() => { const canvas = document.querySelector('.ak-inline-view .ak-preview-canvas'); const view = canvas.spineView; return { time: view.time, camera: view.snapshot().camera, height: canvas.clientHeight }; })()`);
    await preview.resize();
    const after = await evaluate(`(() => { const view = document.querySelector('.ak-inline-view .ak-preview-canvas').spineView; return { time: view.time, camera: view.snapshot().camera }; })()`);
    assert.equal(after.time, before.time);
    assert.deepEqual(after.camera, before.camera);
    assert.equal(await evaluate(`localStorage.getItem('qaqr.arknights.previewHeight')`), String(before.height + 20));
    await evaluate(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))`);
    await captureUI('arknights-inline-preview.png');
    await preview.layout();
    await preview.recoverFiles({ named, animated: moving.modName, open: async role => click(partOf(role)) });
    await evaluate(`[...document.querySelectorAll('[data-ak-part^="raw:"]')].find(row => row.textContent.includes('语音')).click()`);
    await waitFor(`!!document.querySelector('.ak-part-card .ak-part-hint') && !document.querySelector('.ak-part-detail [data-ak-use]')`, 'a voice can be listened to and not used');
    await preview.audio();
    // Without a game path the game's own resources explain what is missing.
    await click('[data-ak-view="game"]');
    await waitFor(`document.querySelector('.ak-game-view .ak-preview .ak-preview-empty')?.textContent.includes('游戏路径')`, 'game resources need the game');
    // A loose PC skin with a flattened outfit number is selectable without a game.
    await click('[data-ak-view="parts"]');
    const samplePart = partOf('illustration');
    await waitFor(`!!document.querySelector('.ak-parts .ak-parts-note') && !!document.querySelector('${samplePart}')`, 'loose PC skin listed by part');
    await click(samplePart);
    await waitFor(`!!document.querySelector('[data-ak-version$="›other look"] [data-ak-compare]')`, 'part comparison is available');
    const modCount = await evaluate(`document.querySelectorAll('.ak-part-card[data-ak-version]:not([data-ak-version=""])').length`);
    assert.equal(await evaluate(`document.querySelector('${samplePart} .ak-part-count').textContent`), modCount + ' 个 MOD');
    assert.equal(await evaluate(`document.querySelector('.ak-part-detail .mod-view-count').textContent`), modCount + ' 个 MOD');
    assert.equal(await evaluate(`!!document.querySelector('.ak-part-card.is-used [data-ak-hd-compare]')`), true);
    assert.equal(await evaluate(`(() => {
      const panel = document.querySelector('.ak-part-detail');
      const enabled = panel.querySelector('.ak-hd-switch input').checked;
      const hd = [...panel.querySelectorAll('[data-ak-hd-compare]')];
      return hd.every(button => button.dataset.hdEnabled === String(enabled)) &&
        hd.every(button => Math.abs(button.getBoundingClientRect().right - hd[0].getBoundingClientRect().right) < 1) &&
        !panel.querySelector('[data-ak-use] svg, .ak-part-card-actions [data-ak-version-menu]') &&
        !!panel.querySelector('.ak-part-card-name [data-ak-version-menu]');
    })()`), true, 'HD states align across mod and original cards and only the active item is checked');
    assert.equal(await evaluate(`!!document.querySelector('.ak-part-card.is-used [data-ak-compare]')`), false);
    const originalActive = await evaluate(`document.querySelector('.ak-part-card.is-used')?.dataset.akVersion === ""`);
    await click('[data-ak-version$="›other look"] [data-ak-compare]');
    const other = () => electron.BrowserWindow.getAllWindows().find(w => !w.isDestroyed() &&
      w.webContents.getURL().endsWith('/arknights-compare.html'));
    const until = async condition => {
      const end = Date.now() + 15000;
      while (Date.now() < end) {
        if (await condition()) return;
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      throw Error('Comparison window did not settle: ' + await (other()?.webContents || window.webContents).executeJavaScript('document.body.innerText.slice(0,600)'));
    };
    await until(() => other());
    const compareWin = other();
    try {
      const evaluateComparison = code => compareWin.webContents.executeJavaScript(code);
      await until(() => evaluateComparison(`document.querySelectorAll('header select').length === 2`));
      const pair = await evaluateComparison(`[...document.querySelectorAll('header select')].map(el=>el.selectedOptions[0].textContent)`);
      assert.equal(pair[0], '使用中 · ' + (originalActive ? '游戏原版' : 'PC sample'));
      assert.equal(pair[1], 'other look');
      // This fixture intentionally has no game files. Switch from the
      // original to the first Mod to test actual image pixels.
      if (originalActive) await evaluateComparison(`(() => {
        const left = document.querySelector('header select');
        left.value = [...left.options].find(o=>o.textContent==='PC sample').value;
        left.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      await until(() => evaluateComparison(`document.querySelector('.stage')?.dataset.ready === 'true'`));
      assert.equal(await evaluateComparison("typeof window.api"), "undefined");
      const samples = () => evaluateComparison(`(() => {
        const canvas = document.querySelector('canvas'), gl = canvas.getContext('webgl2');
        const pixel = x => {
          const p = new Uint8Array(4);
          gl.readPixels(Math.floor(canvas.width*x),Math.floor(canvas.height/2),1,1,gl.RGBA,gl.UNSIGNED_BYTE,p);
          return [...p];
        };
        return [pixel(.25), pixel(.75), pixel(.5)];
      })()`);
      assert.equal(await evaluateComparison(`document.querySelector('[data-compare-mode="wipe"]').getAttribute('aria-pressed')`), 'true');
      await evaluateComparison(`document.querySelector('[data-compare-mode="side"]').click()`);
      await until(() => evaluateComparison(`document.querySelector('[data-compare-mode="side"]').getAttribute('aria-pressed') === 'true'`));
      const sides = await samples();
      assert.notDeepEqual(sides[0], sides[1]);
      for (const mode of ['overlay', 'wipe', 'difference']) {
        await evaluateComparison(`document.querySelector('[data-compare-mode="${mode}"]').click()`);
        await until(() => evaluateComparison(`document.querySelector('[data-compare-mode="${mode}"]').getAttribute('aria-pressed') === 'true'`));
        await new Promise(resolve => setTimeout(resolve, 120));
        const pixels = await samples();
        if (mode === 'overlay') for (let channel = 0; channel < 3; channel++)
          assert(Math.abs(pixels[2][channel] - .5*(sides[0][channel]+sides[1][channel])) < 3, 'overlay blends both sources');
        if (mode === 'wipe') assert.deepEqual(pixels.slice(0,2), sides.slice(0,2));
        if (mode === 'difference') {
          assert.equal(await evaluateComparison(`document.querySelector('.tools input[type=range]').value`), '1');
          assert(pixels[2][0] > 235 && pixels[2][0] > pixels[2][1], 'a difference is highlighted at native sensitivity');
          await evaluateComparison(`(() => {
            const slider = document.querySelector('.tools input[type=range]');
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(slider, '4');
            slider.dispatchEvent(new Event('input', { bubbles:true }));
          })()`);
          await until(async () => {
            const [, , high] = await samples();
            return high[0] > 235 && high[1] > 210 && high[1] > pixels[2][1];
          });
        }
      }
      await evaluateComparison(`[...document.querySelectorAll('button')].find(b=>b.textContent==='文件差异').click()`);
      await until(() => evaluateComparison(`document.querySelector('.details')?.textContent.includes("1 个像素不同")`));
      passed('The independent comparison window renders both versions, an overlay, a wipe and a pixel difference view');
    } finally {
      compareWin.destroy();
    }
    await click('[data-ak-version$="›PC sample"] [data-ak-hd-compare]');
    await until(() => other());
    const hdWindow = other();
    try {
      const hdView = code => hdWindow.webContents.executeJavaScript(code);
      await until(() => hdView(`!!document.querySelector('.quality-sizes')`));
      assert.deepEqual(await hdView(`[...document.querySelectorAll('header select')].map(el=>el.selectedOptions[0].textContent)`),
        ['处理前 · PC sample', '高清后 · PC sample']);
    } finally { hdWindow.destroy(); }
    const partSwitch = '.ak-part-detail input[aria-label="部位高清"]';
    const operatorSwitch = '.ak-parts input[aria-label="角色高清"]';
    await waitFor(`document.querySelector('${operatorSwitch}')?.checked && document.querySelector('${partSwitch}')?.checked`, 'enhancement defaults on');
    await click(partSwitch);
    await waitFor(`!document.querySelector('${partSwitch}').checked && !document.querySelector('${operatorSwitch}').disabled`, 'turned off one part');
    await click(operatorSwitch);
    await waitFor(`!document.querySelector('${operatorSwitch}').checked && document.querySelector('${partSwitch}').disabled`, 'operator controls its parts');
    await click(operatorSwitch);
    await waitFor(`document.querySelector('${operatorSwitch}').checked && !document.querySelector('${partSwitch}').disabled && !document.querySelector('${partSwitch}').checked`, 'operator preserves a part exception');
    passed('Comparison opens with the active version on the left and HD controls preserve operator exceptions');
    const synthetic = { characterName: "艾露猫", modName: moving.modName };
    const animated = await evaluate(`window.api.arknightsOpenComparison(${JSON.stringify({
      key: 'arts/dynchars/char_4215_buddy_mh#2.ab::dynamic::char_4215_buddy_mh#2',
      title: 'Spine comparison', versions: [synthetic, synthetic]
    })})`);
    assert.equal(animated.success, true, JSON.stringify(animated));
    await until(() => other());
    const player = other();
    try {
      const run = code => player.webContents.executeJavaScript(code);
      await until(() => run(`!!document.querySelector('.stage[data-ready="true"]') && !!document.querySelector('.seek')`));
      await run(`document.querySelector('[data-compare-mode="difference"]').click();
        document.querySelector('canvas').dispatchEvent(new WheelEvent('wheel', {deltaY:-120, clientX:360, clientY:300}));
        [...document.querySelectorAll('button')].find(b=>b.textContent==='播放').click()`);
      await until(() => run(`+document.querySelector('.seek').value > .12`));
      assert.equal(await run(`(() => {
        const canvas=document.querySelector('canvas'), gl=canvas.getContext('webgl2');
        const data=new Uint8Array(canvas.width*canvas.height*4);
        gl.readPixels(0,0,canvas.width,canvas.height,gl.RGBA,gl.UNSIGNED_BYTE,data);
        let brightest=0;
        for(let i=0; i<data.length; i+=4) brightest=Math.max(brightest,data[i]);
        return brightest>55 && brightest<160;
      })()`), true, 'identical moving models have a visible reference and no false heat');
      passed('The comparison window zooms and plays two synthetic Spine models in sync');
    } finally {
      player.destroy();
    }
    await captureUI('arknights-parts-without-game.png');
    // The button gives the part to a version, the folder follows, and the menu does the rest.
    await click('[data-ak-version$="›other look"] [data-ak-use]');
    await waitFor(`!!document.querySelector('.ak-part-card.is-used[data-ak-version$="›other look"]') && !document.querySelector('[data-ak-version$="›other look"] [data-ak-use]')`, 'the chosen version is in use');
    assert.deepEqual((await call('get-mods', '艾露猫')).mods.filter(mod => mod.enabled).map(mod => mod.name), [named('other look')]);
    await click('[data-ak-version$="›other look"] [data-ak-version-menu]');
    await waitFor(`[...document.querySelectorAll('.ak-version-menu button')].some(button => button.textContent.includes('重命名'))`, 'version menu');
    await captureUI('arknights-version-menu.png');
    await evaluate(`[...document.querySelectorAll('.ak-version-menu button')].find(button => button.textContent.includes('重命名')).click()`);
    await waitFor(`!!document.querySelector('.ak-version-edit input')`, 'rename dialog');
    await evaluate(`(() => { const input = document.querySelector('.ak-version-edit input');
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '红色版'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await click('.ak-version-edit [type="submit"]');
    await waitFor(`document.querySelector('.is-used[data-ak-version$="›红色版"] strong')?.textContent === '红色版' && !document.querySelector('.ak-version-edit')`, 'renamed version');
    assert.deepEqual(fs.readdirSync(path.join(root, 'data/Arknights/Mods/干员/罗德岛隐秘队', skinPart)).sort(), ['DISABLED_PC sample', '红色版'], 'the folder is renamed with it');
    await click('[data-ak-version=""] [data-ak-use]');
    await waitFor(`!!document.querySelector('.ak-part-card.is-used[data-ak-version=""]')`, 'the part goes back to the game');
    assert.equal((await call('arknights:status')).sync.modCount, 0);
  } finally { await evaluate(`document.querySelector('.ak-version-edit') && document.querySelector('.ak-version-edit').close()`); }
  passed('An operator is managed by part: versions are used, renamed and given back on the page, and previews keep their framing, progress bar and height');
  // A version whose card shows an atlas page gets a frame of its skeleton; the page stays in it.
  const dynamicDir = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === moving.modName).path;
  // Simulate a legacy automatic import. Explicit selections are protected now.
  const store = runtimeRequire('./out/main/mods/store.cjs');
  store.set(store.owner(dynamicDir), 'selection', model + '.png');
  store.set(store.owner(dynamicDir), 'arknightsPreview', null);
  fs.copyFileSync(path.join(dynamicDir, model + '.png'), path.join(root, 'arknights-card-before.png'));
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  const card = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === moving.modName);
  assert.match(card.previewUrl, /^data:image\/png;base64,/);
  const frame = electron.nativeImage.createFromDataURL(card.previewUrl);
  assert.ok(frame.getSize().width > 100, JSON.stringify(frame.getSize()));
  fs.writeFileSync(path.join(root, 'arknights-card-after.png'), frame.toPNG());
  assert.equal(fs.existsSync(path.join(dynamicDir, model + '.png')), true);
  // Drawn once: a second look leaves it, and a picture the user picks is never replaced.
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === moving.modName).previewUrl, card.previewUrl);
  const pageUrl = await call('select-mod-preview', { characterName: '艾露猫', modName: moving.modName, imageId: model + '.png', gameId: 'arknights' });
  assert.equal(pageUrl.success, true, JSON.stringify(pageUrl));
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  assert.equal(store.get(store.owner(dynamicDir), 'selection'), model + '.png');
  assert.deepEqual(fs.readdirSync(dynamicDir).sort(), ['.atlas', '.json', '.png'].map(ext => model + ext));
  passed('A Mod card showing an atlas page gets a rendered frame of its skeleton in the background, once');
  await captureUI('arknights-library.png');
  // Exercise the library preload and real overlay IPC scope, separately from
  // the classic overlay below. The operator is reached from Categories.
  const panel = await floating.createOverlayWindow();
  assert.ok(prewarmed.isDestroyed() && floating.overlayShowsLibrary());
  const runPanel = code => panel.webContents.executeJavaScript(code, true);
  const panelWait = async code => {
    for (let attempt = 0; attempt < 200; attempt++) {
      if (await runPanel(code)) return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    throw Error('Library overlay timeout: ' + code + ' ' + (await runPanel('document.body.innerText')).slice(0, 300));
  };
  const panelClick = async selector => {
    await panelWait('!!document.querySelector(' + JSON.stringify(selector) + ')');
    await runPanel('document.querySelector(' + JSON.stringify(selector) + ').click()');
  };
  try {
    await panelWait('!!document.querySelector(".overlay-app-panel")');
    assert.ok(panel.isFullScreenable(), 'the native library overlay can follow the preview into fullscreen');
    panel.webContents.send('overlay-window-shown');
    await panelWait('!!document.querySelector("[data-operator]")');
    assert.equal(await runPanel('document.querySelectorAll(".overlay-app-panel nav, .overlay-app-panel [data-tab]").length'), 0);
    // Windows may round the outer bounds to physical pixels at fractional DPI.
    const requested = await runPanel('window.overlayApi.resizeOverlay(1)');
    const area = electron.screen.getDisplayMatching(panel.getBounds()).workArea;
    assert.equal(requested.height, Math.min(910, area.height - 40), 'the category window grows up to the display margins');
    assert.ok(Math.abs(panel.getBounds().height - requested.height) <= 2, 'the window follows the requested height');
    await panelClick('[data-operator="缪尔赛思"]');
    await panelWait('!!document.querySelector("[data-part]")');
    await panelClick('[data-part]');
    await panelWait('!!document.querySelector(".amr-versions [data-ak-version]")');
    await panelClick('.amr-versions .ak-part-card:not([data-ak-version=""]) [data-ak-use]');
    await panelWait('!!document.querySelector(\'.amr-versions .ak-part-card.is-used:not([data-ak-version=""])\')');
    assert.equal((await call('get-mods', '缪尔赛思')).mods.filter(mod => mod.enabled).length, 1);
    await panelClick('.amr-versions .ak-part-card.is-used [data-ak-version-menu]');
    await panelWait('!!document.querySelector(".ak-version-menu .mod-context-menu-delete")');
    await runPanel("document.body.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true, cancelable:true}))");
    await panelWait('!document.querySelector(".ak-version-menu") && !!document.querySelector(".amr-versions")?.clientWidth');
    await panelClick('.amr-versions [data-ak-version=""] [data-ak-use]');
    await panelWait('!!document.querySelector(\'.amr-versions .ak-part-card.is-used[data-ak-version=""]\')');
    await runPanel("document.body.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true, cancelable:true}))");
    await panelWait('!!document.querySelector("[data-part]")?.clientWidth');
    await runPanel("document.body.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true, cancelable:true}))");
    await panelClick('.amr-header h1 button');
    assert.equal(await runPanel('document.querySelectorAll("[data-option]").length'), 6);
    await panelClick('[data-option="story"]');
    await panelWait('document.querySelector(".amr-header h1").textContent.includes("剧情")');
    passed('The compact library overlay opens categories, operator parts and versions, switches them, and goes back one page at a time');
  } finally { floating.resetOverlayWindowsForModeChange(); }
  await click(partOf('illustration'));
  await click('[data-ak-version$="›PC sample"] [data-ak-version-menu]');
  await waitFor(`[...document.querySelectorAll('.ak-version-menu button')].some(button => button.textContent.includes('诊断'))`, 'version tools');
  assert.equal(await evaluate(`[...document.querySelectorAll('.ak-version-menu button')].some(button => button.textContent === '重载此 MOD')`), false, 'only what is in use can be reloaded');
  await evaluate(`[...document.querySelectorAll('.ak-version-menu button')].find(button => button.textContent.includes('诊断')).click()`);
  await waitFor(`!!document.querySelector('.arknights-plan')`, 'actual worker diagnosis');
  await captureUI('arknights-diagnosis.png');
  await evaluate(`[...document.querySelectorAll('.arknights-dialog button')].find(button => button.textContent.includes('生成修复副本')).click()`);
  await waitFor(`!!document.querySelector('.arknights-result')`, 'create copy');
  mods = await call('get-mods', '艾露猫');
  assert(mods.mods.some(mod => mod.name.startsWith(skinPart + '›') && /Repaired/.test(mod.name) && !mod.enabled), JSON.stringify(mods.mods.map(mod => mod.name)));
  assert.deepEqual(fs.readFileSync(path.join(source, 'illust_char_4215_buddy_mh_2.png')), png);
  await click('.arknights-dialog-heading button');
  const windowFixture = path.join(root, 'window-game');
  fs.mkdirSync(windowFixture);
  const windowGamePath = path.join(windowFixture, 'Arknights.exe');
  fs.writeFileSync(windowGamePath, 'Synthetic window setting fixture, never executed');
  assert.equal((await call('game:update', { gameId: 'arknights', updates: { gamePath: windowGamePath } })).success, true);
  await preview.replacements(png, named('PC sample'));
  const prepared = await call('arknights:prepare-loader');
  assert.equal(prepared.success, true, JSON.stringify(prepared));
  assert.equal(prepared.bundleCount, 0);
  const cached = await call('arknights:prepare-loader');
  assert.equal(cached.success, true, JSON.stringify(cached));
  assert.equal(cached.cached, true, 'Unchanged launch preparation must reuse its build');
  assert.equal(fs.readFileSync(windowGamePath, 'utf8'), 'Synthetic window setting fixture, never executed');
  passed('Launch preparation invokes the real worker and native verifier, reuses an unchanged build, and never starts the synthetic game');
  // An update adds its bundles beside the installed ones, which stay as they were.
  const updates = path.join(windowFixture, 'Arknights_Data/PersistentData/Bundles');
  fs.mkdirSync(updates, { recursive: true });
  fs.writeFileSync(path.join(updates, 'hot_update_list.json'), '{"versionId":"26-12-17-00-00-00-abcdef","abInfos":[]}');
  const updated = await call('arknights:prepare-loader');
  assert.equal(updated.success, true, JSON.stringify(updated));
  assert.notEqual(updated.cached, true, 'A build for the earlier version is not launched');
  assert.equal((await call('arknights:prepare-loader')).cached, true, 'and the new one is kept');
  await click('.character-rail-back');
  await waitFor(`!!document.querySelector('.icon-btn[title="按当前游戏版本重新套用已启用的 Mod"]:not(:disabled)')`, 'Arknights repair button');
  await click('.icon-btn[title="按当前游戏版本重新套用已启用的 Mod"]');
  await waitFor(`document.body.textContent.includes('已启用的 Mod 都已按当前游戏版本套用')`, 'repair result');
  await evaluate(`[...document.querySelectorAll('.character-card')].find(card => card.textContent.includes('罗德岛隐秘队')).click()`);
  await waitFor(`!!document.querySelector('.mod-view-back-btn')`, 'back on the operator page');
  passed('A game update is built for at the next launch, and the wrench fits the Mods to it without asking for a program');
  // Only the start operation is simulated. The rebuild and the checks run on
  // the isolated game fixture, including recovery from a rejected manifest.
  const loaderService = runtimeRequire('./out/main/games/arknights/service.cjs');
  const component = runtimeRequire('./out/main/games/arknights/component.cjs');
  const runNative = component.runNative;
  const calls = [];
  let failure = null;
  component.runNative = async args => {
    calls.push(args[0]);
    if (args[0] !== '--launch') return runNative(args);
    if (failure) {
      const error = failure;
      failure = null;
      throw error;
    }
    return { success: true, pid: 123 };
  };
  try {
    assert.equal((await loaderService.launch()).pid, 123);
    assert.deepEqual(calls.splice(0), ['--status', '--launch']);
    failure = Error('launch already attempted');
    await assert.rejects(loaderService.launch(), /launch already attempted/);
    assert.deepEqual(calls.splice(0), ['--status', '--launch']);
    failure = Object.assign(Error('stale manifest'), { code: 'INVALID_MANIFEST' });
    assert.equal((await loaderService.launch()).pid, 123);
    assert.deepEqual(calls.splice(0), ['--status', '--launch', '--check', '--launch']);
  } finally { component.runNative = runNative; }
  passed('A cached launch verifies once and retries only a pre-launch manifest rejection');
  await click('.topbar-game-settings');
  await waitFor(`!!document.querySelector('[data-section="arknights-input"]')`, 'Arknights settings pages');
  await click('[data-section="arknights-input"]');
  await waitFor(`!!document.querySelector('#settings-arknights-cursor [role="switch"]')`, 'system cursor setting');
  assert.equal(await evaluate(`document.querySelector('#settings-arknights-cursor [role="switch"]').getAttribute('aria-label')`), '使用系统光标');
  await waitFor(`!!document.querySelector('#settings-arknights-window [role="switch"]')`, 'proportional window resize setting');
  assert.equal(await evaluate(`document.querySelector('#settings-arknights-window [role="switch"]').getAttribute('aria-label')`), '等比例拖拽缩放');
  await waitFor(`document.querySelector('#settings-arknights-window [role="switch"]')?.disabled === false`, 'window resize component detected');
  await click('#settings-arknights-window [role="switch"]');
  await waitFor(`document.querySelector('#settings-arknights-window [role="switch"]')?.checked === true && !document.querySelector('#settings-arknights-window [role="switch"]').disabled`, 'window resize enabled');
  assert.equal(JSON.parse(fs.readFileSync(path.join(profile, 'config.json'), 'utf8')).games.find(item => item.id === 'arknights').arknightsResizableWindow, true);
  await click('#settings-arknights-window [role="switch"]');
  await waitFor(`document.querySelector('#settings-arknights-window [role="switch"]')?.checked === false && !document.querySelector('#settings-arknights-window [role="switch"]').disabled`, 'window resize disabled');
  assert.equal((await call('arknights:window-status')).enabled, false);
  passed('Arknights window resizing switch enables and disables through real IPC, persists in the isolated profile, and never launches the game');
  const mouseSwitch = `#settings-arknights-cursor [role="switch"][aria-label="高回报率鼠标优化"]`;
  await waitFor(`document.querySelector('${mouseSwitch}')?.disabled === false`, 'mouse coalescing component detected');
  assert.equal(await evaluate(`document.querySelector('#heading-arknights-cursor').textContent`), '鼠标');
  await click(mouseSwitch);
  await waitFor(`document.querySelector('${mouseSwitch}')?.checked === true && !document.querySelector('${mouseSwitch}').disabled`, 'mouse coalescing enabled');
  const savedGame = JSON.parse(fs.readFileSync(path.join(profile, 'config.json'), 'utf8')).games.find(item => item.id === 'arknights');
  assert.equal(savedGame.arknightsCoalesceMouse, true);
  assert.equal(savedGame.arknightsResizableWindow, false);
  await click(mouseSwitch);
  await waitFor(`document.querySelector('${mouseSwitch}')?.checked === false && !document.querySelector('${mouseSwitch}').disabled`, 'mouse coalescing disabled');
  assert.equal((await call('arknights:mouse-status')).enabled, false);
  passed('Arknights high polling rate mouse switch sits in the mouse section, toggles through real IPC, persists only its own field, and never launches the game');
  await click('[data-section="arknights-quality"]');
  await waitFor(`!!document.querySelector('#settings-arknights-quality')`, 'M4A settings');
  const hd = '#settings-arknights-quality [role="switch"][aria-label="增强游戏原版小人"]';
  const master = '#settings-arknights-quality [role="switch"][aria-label="资源高清化"]';
  await waitFor(`document.querySelector('${master}')?.checked`, 'global enhancement enabled');
  for (const enabled of [false, true]) {
    await click(master);
    await waitFor(`document.querySelector('${master}').checked === ${enabled} && !document.querySelector('${master}').disabled`, 'global enhancement toggled');
    const state = await call('arknights:quality', {});
    assert.equal(state.enabled, enabled);
    assert(state.disabledParts.includes('skinpack/char_4215_buddy.ab::illustration::char_4215_buddy_mh#2'));
  }
  await waitFor(`document.querySelector('${hd}')?.disabled === false`, 'texture enhancement available');
  for (const enabled of [true, false]) {
    await click(hd);
    await waitFor(`document.querySelector('${hd}').checked === ${enabled} && !document.querySelector('${hd}').disabled`, 'texture setting updated');
    assert.equal((await call('arknights:hd-status')).enabled, enabled);
  }
  passed('Original chibi enhancement can be enabled and disabled independently of installed Mods');
  await click('[data-section="loader-overview"]');
  await waitFor(`document.querySelector('.settings-page[data-page="loader-overview"] #settings-arknights-tools')?.textContent.includes('加载器') && !!document.querySelector('.settings-page[data-page="loader-overview"] [aria-label="Mods 文件夹"]')`, 'the loader overview holds the library and the loader files');
  await captureUI('arknights-settings.png');
  await call('game:update', { gameId: 'arknights', updates: { gamePath: game.gamePath || '' } });
  await click('[data-section="game-paths"]');
  await waitFor(`!!document.querySelector('#settings-game-paths')`, 'Arknights paths page');
  assert.equal(await evaluate(`!!document.querySelector('#settings-fixer, [data-section="steam-bridge"], [data-backend-switch]')`), false);
  assert.equal(launchRequests.length, 0, 'No game or loader launches are permitted in this smoke scope');
  passed('The version menu runs the offline worker and creates a disabled copy without changing its source; M4A settings render without the controls of other loaders; no game is launched');
  // The previous declined copy must not affect a new answer. Once kept,
  // importing those same pixels a third time must skip without a dialog.
  const accepted = call('add-mod', { characterName: '艾露猫', filePath: similar, modInfo: { name: 'keep this look' } });
  const untilKeep = Date.now()+12000;
  let kept = false;
  while (Date.now()<untilKeep && !kept) {
    const modal = electron.BrowserWindow.getAllWindows().find(w=>w.webContents.getURL().endsWith('/arknights-compare.html'));
    if (modal) kept = await modal.webContents.executeJavaScript(`(() => {
      const btn=document.querySelector('[data-import-keep]');
      if(!btn || !document.querySelector('[data-ready="true"]')) return false;
      setTimeout(()=>btn.click(),40);return true;
    })()`).catch(()=>false);
    if (!kept) await new Promise(resolve=>setTimeout(resolve,80));
  }
  assert.ok(kept, 'Can keep a near copy');
  const keptResult = await accepted;
  assert.equal(keptResult.versions.length, 1);
  assert.ok(fs.existsSync(keptResult.targetPath));
  const reimport = await call('add-mod', { characterName: '艾露猫', filePath: similar, modInfo: { name: 'same again' } });
  assert.equal(reimport.skippedVersions[0].status, 'identical');
  passed('Keeping a near copy installs it separately and a subsequent exact import skips it');
  await require('./library-performance-smoke.cjs')({ electron, evaluate, waitFor, captureUI, handlers, root, passed, selectNativeAction });
};
