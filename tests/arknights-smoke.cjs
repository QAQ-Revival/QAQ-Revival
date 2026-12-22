const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

module.exports = async ({ electron, window, evaluate, waitFor, captureUI, handlers, root, profile, passed, launchRequests, selectNativeAction }) => {
  const call = (name, ...args) => handlers.get(name)({}, ...args);
  const click = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const preview = require('./arknights-preview-smoke.cjs')({ window, evaluate, waitFor, click, captureUI, call, root, passed });
  // An operator's page opens by part. These checks start from its list of whole Mods.
  await evaluate(`localStorage.setItem('qaqr.arknights.operatorView', 'whole')`);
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
  assert.equal(split.modCount, 2, JSON.stringify(split));
  const pieces = (await call("get-mods", "缪尔赛思")).mods;
  assert.deepEqual(pieces.map(item => item.name).sort(), ["原皮 · 动态立绘", "原皮 · 立绘＋小人"].sort());
  for (const item of pieces) {
    assert.equal(item.enabled, false);
    assert.deepEqual([...new Set(item.arknightsScope.bundles.map(part => part.bundle))], [bundles[Number(item.name.endsWith("动态立绘"))]]);
  }
  assert.equal((await call("toggle-mod", { characterName: "缪尔赛思", modName: "原皮 · 立绘＋小人", enable: true })).success, true);
  assert.equal((await call("arknights:status")).sync.fileCount, 2);
  assert.deepEqual((await call("get-mods", "缪尔赛思")).mods.filter(m => m.enabled).map(m => m.name), ["原皮 · 立绘＋小人"]);
  assert.equal((await call("toggle-mod", { characterName: "缪尔赛思", modName: "原皮 · 立绘＋小人", enable: false })).success, true);
  passed("Static art and chibis share one PC bundle while the dynamic illustration has an independent Mod entry");
  const imported = await call('add-mod', { characterName: '艾露猫', filePath: source, modInfo: { name: 'PC sample' } });
  assert.equal(imported.success, true, JSON.stringify(imported));
  let mods = await call('get-mods', '艾露猫');
  assert.equal(mods.mods[0].enabled, false);
  assert(mods.mods[0].previewUrl);
  const toggle = await call('toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enable: true });
  assert.equal(toggle.success, true, JSON.stringify(toggle));
  let state = await call('arknights:status');
  assert.equal(state.singleModReloadSupported, true);
  assert.equal(state.sync.modCount, 1);
  assert.equal(state.sync.fileCount, 1);
  const conflictingSource = path.join(root, 'arknights-conflicting');
  fs.mkdirSync(conflictingSource);
  fs.writeFileSync(path.join(conflictingSource, 'illust_char_4215_buddy_mh_2.png'), electron.nativeImage.createFromBitmap(Buffer.from([0xff, 0x10, 0x20, 0xff]), { width: 1, height: 1 }).toPNG());
  const second = await call('add-mod', { characterName: '艾露猫', filePath: conflictingSource, modInfo: { name: 'conflict' } });
  assert.equal(second.success, true);
  const conflict = await call('toggle-mod', { characterName: '艾露猫', modName: 'conflict', enable: true });
  assert.equal(conflict.pending, true);
  assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'conflict').enabled, false);
  assert.equal((await call('overlay-get-mods', '艾露猫')).mods.find(mod => mod.name === 'conflict').pendingEnabled, true);
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  const confirmed = await call('confirm-mod-conflicts', { characterName: '艾露猫', overlay: true });
  assert.equal(confirmed.success, true, JSON.stringify(confirmed));
  assert.equal((await call('arknights:status')).sync.modCount, 2);
  assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: 'conflict', enable: false })).success, true);
  passed('Arknights imports start disabled; main and overlay share pending conflicts, with no deployment until explicit confirmation');

  const bundleSource = path.join(root, 'arknights-bundle');
  fs.mkdirSync(bundleSource);
  fs.writeFileSync(path.join(bundleSource, 'char_4215_buddy.ab'), 'UnityFS');
  assert.equal((await call('add-mod', { characterName: '艾露猫', filePath: bundleSource, modInfo: { name: 'mobile pending' } })).success, true);
  assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'mobile pending').appearanceSectionId, 'arknights:shared');
  assert((await call('toggle-mod', { characterName: '艾露猫', modName: 'mobile pending', enable: true })).error);
  assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enable: false })).success, true);
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  assert.equal((await call('overlay-toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enabled: true })).success, true);
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  assert.equal((await call('overlay-toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enabled: false })).success, true);
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  const presets = runtimeRequire('./out/main/presets/service.cjs');
  const applied = await presets.applyPresetModsForGame({ mods: [{ characterName: '艾露猫', modName: 'PC sample' }] }, 'arknights');
  assert.equal(applied.success, true); presets.notifyPresetApplicationChanged('arknights');
  assert.equal((await call('arknights:status')).sync.modCount, 1);
  const hidden = await call('character:set-hidden', { characterName: '艾露猫', hidden: true, gameId: 'arknights' });
  assert.equal(hidden.success, true, JSON.stringify(hidden));
  assert.equal((await call('arknights:status')).sync.modCount, 0);
  assert.equal((await call('character:set-hidden', { characterName: '艾露猫', hidden: false, gameId: 'arknights' })).success, true);
  passed('Raw bundles are blocked until conversion; disabling, applying a preset and hiding an operator update the external M4A directory');

  const sampleEnabled = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'PC sample').enabled;
  if (!sampleEnabled) assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enable: true })).success, true);
  assert.equal((await call('pin-mod', { characterName: '艾露猫', modName: 'conflict', pinned: true })).success, true);
  await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'characters', characterName: '艾露猫' } }))`);
  // Open through the actual character card to exercise the normal manager route.
  await waitFor(`[...document.querySelectorAll('.character-card')].some(card => card.textContent.includes('罗德岛隐秘队'))`, 'operator card');
  await evaluate(`[...document.querySelectorAll('.character-card')].find(card => card.textContent.includes('罗德岛隐秘队')).click()`);
  await waitFor(`!!document.querySelector('.mod-view-container')`, 'M4A Mod library');
  assert.equal(await evaluate(`!!document.querySelector('.arknights-library-notice:not(.is-error)')`), false);
  await waitFor(`!!document.querySelector('[data-ak-type="skins"]') && !!document.querySelector('[data-ak-type="other"]') && document.querySelectorAll('.mod-row').length === 3`, 'content types loaded');
  assert.equal(await evaluate(`document.querySelectorAll('.mod-row').length`), 3);
  assert.equal(await evaluate(`!!document.querySelector('.appearance-section-tab')`), false);
  await evaluate(`[...document.querySelectorAll('[data-ak-detail]')].find(button => button.textContent.includes('露营时间喵')).click()`);
  await waitFor(`!!document.querySelector('[data-mod-name="PC sample"]')`, 'skin-specific Mod');
  assert.equal(await evaluate(`document.querySelector('.mod-view-titlebar-actions button').classList.contains('active')`), false);
  assert.equal(await evaluate(`document.querySelector('[data-mod-name="PC sample"] .mod-content-types .mod-type-badge').textContent`), '皮肤立绘');
  assert.equal(await evaluate(`!!document.querySelector('[data-mod-name="PC sample"] .mod-row-name .mod-type-badge')`), false);
  assert.equal(await evaluate(`document.querySelectorAll('[data-mod-name] .mod-row-tag-row').length`), 0);
  assert.equal(await evaluate(`!!document.querySelector('.mod-sort-bar .mod-tag-filter')`), true);
  await click('.mod-prioritize-enabled-btn');
  await waitFor(`document.querySelector('[data-mod-name]')?.dataset.modName === 'conflict'`, 'disabled pinned Mod stays above enabled Mods');
  assert.equal((await call('pin-mod', { characterName: '艾露猫', modName: 'conflict', pinned: false })).success, true);
  if (!sampleEnabled) assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enable: false })).success, true);
  passed('Enabled-first ordering keeps a disabled pinned Mod above an enabled Mod');
  await click('[data-mod-name="conflict"]');
  await waitFor(`document.querySelector('.mod-detail-name')?.textContent.trim() === 'conflict'`, 'switch away before adding new sample files');
  // Content preview in the manager window: preload, IPC, the source-built worker and file:// reads together.
  const sample = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'PC sample');
  const model = 'dyn_illust_char_4215_buddy_mh_2';
  const previewFiles = ['.json', '.atlas', '.png'].map(suffix => path.join(sample.path, model + suffix));
  const turn = (time, angle) => ({ bones: { root: { rotate: [{ time: 0, angle: 0 }, { time, angle }] } } });
  fs.writeFileSync(previewFiles[0], JSON.stringify({
    skeleton: { spine: '3.8.99' }, bones: [{ name: 'root' }], slots: [{ name: 'body', bone: 'root', attachment: 'body' }],
    skins: [{ name: 'default', attachments: { body: { body: { width: 40, height: 40 } } } }],
    animations: { Attack: {}, Default: {}, Die: {}, Idle: turn(1, 90), Skill_1_Attack: {}, Skill_1_Begin: {}, Skill_1_End: {}, Skill_1_Loop: {}, Interact: turn(2, -90) }
  }));
  fs.writeFileSync(previewFiles[1], `\n${model}.png\nsize: 4,4\nformat: RGBA8888\nfilter: Linear,Linear\nrepeat: none\nbody\n  rotate: false\n  xy: 0, 0\n  size: 4, 4\n  orig: 4, 4\n  offset: 0, 0\n  index: -1\n`);
  fs.writeFileSync(previewFiles[2], electron.nativeImage.createFromBitmap(Buffer.alloc(64, 0xff), { width: 4, height: 4 }).toPNG());
  const canvasDrawn = `(() => { const canvas = document.querySelector('.ak-preview-canvas'); if (!canvas?.width) return false; const copy = document.createElement('canvas'); copy.width = canvas.width; copy.height = canvas.height; const context = copy.getContext('2d'); context.drawImage(canvas, 0, 0); return context.getImageData(canvas.width >> 1, canvas.height >> 1, 1, 1).data[3] > 0; })()`;
  try {
    previewFiles.push(...preview.writeSounds(sample.path));
    // The resource entries sit in the Mod list's title bar, not in a column of their own.
    assert.equal(await evaluate(`[...document.querySelectorAll('.ak-view-switch [data-ak-view]')].map(button => button.textContent).join() === '按部位,按整包,游戏内资源' &&
      document.querySelector('.ak-view-switch [aria-pressed="true"]').dataset.akView === 'whole' &&
      [...document.querySelectorAll('.ak-view-switch, .ak-resource-entry')].every(node => node.closest('.mod-view-titlebar-actions'))`), true);
    // Light theme, as the user runs it.
    await evaluate(`document.documentElement.setAttribute('data-theme', 'light')`);
    await evaluate(`localStorage.removeItem('qaqr.arknights.previewHeight')`);
    // Even the lazy module's first mount must not flash the card picture.
    await evaluate(`(() => {
      window.akCoverFlashed = false;
      window.akCoverObserver = new MutationObserver(changes => {
        for (const change of changes) for (const node of change.addedNodes) {
          if (node.matches?.('.mod-detail-preview') || node.querySelector?.('.mod-detail-preview')) window.akCoverFlashed = true;
        }
      });
      akCoverObserver.observe(document.querySelector('.mod-view-container'), { childList: true, subtree: true });
      document.querySelector('[data-mod-name="PC sample"]').click();
    })()`);
    try {
      await waitFor(`document.querySelector('.ak-inline-preview')?.dataset.ready === 'true' && !!document.querySelector('.ak-inline-view .ak-preview-canvas')?.spineView`, 'preferred dynamic artwork opens directly');
      assert.equal(await evaluate(`akCoverFlashed || [...document.querySelectorAll('.ak-inline-rows .ak-preview-tab')].some(tab => tab.textContent === '预览图')`), false);
    } finally {
      await evaluate('akCoverObserver.disconnect(); delete window.akCoverObserver; delete window.akCoverFlashed');
    }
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
    await preview.recoverFiles();
    await preview.audio();
    // Without a game path the game's own resources explain what is missing.
    await click('[data-ak-view="game"]');
    await waitFor(`document.querySelector('.ak-game-view .ak-preview .ak-preview-empty')?.textContent.includes('游戏路径')`, 'game resources need the game');
    // A loose PC skin with a flattened outfit number is selectable without a game.
    await click('[data-ak-view="parts"]');
    const samplePart = '[data-ak-part="skinpack/char_4215_buddy.ab::illustration::char_4215_buddy_mh#2"]';
    await waitFor(`!!document.querySelector('.ak-parts .ak-parts-note') && !!document.querySelector('${samplePart}')`, 'loose PC skin listed by part');
    assert.equal(await evaluate(`!!document.querySelector('[data-ak-whole="PC sample"]')`), false);
    await click(samplePart);
    await waitFor(`!!document.querySelector('[data-ak-version$="/conflict"] [data-ak-compare]')`, 'part comparison is available');
    assert.equal(await evaluate(`!!document.querySelector('.ak-part-card.is-used [data-ak-compare]')`), false);
    const originalActive = await evaluate(`document.querySelector('.ak-part-card.is-used')?.dataset.akVersion === ""`);
    await click('[data-ak-version$="/conflict"] [data-ak-compare]');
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
      assert.equal(pair[1], 'conflict');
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
    await click('[data-ak-version$="/PC sample"] [data-ak-hd-compare]');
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
    const synthetic = { characterName: "艾露猫", modName: "PC sample" };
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
    assert.equal(await evaluate(`!document.querySelector('.mod-row [role="switch"]') && !document.querySelector('.mod-detail-panel:not(.ak-part-detail)')`), true);
    await captureUI('arknights-parts-without-game.png');
    await click('[data-ak-version$="/PC sample"] .link-btn');
    await waitFor(`document.querySelector('.ak-view-switch [aria-pressed="true"]')?.dataset.akView === 'whole' && document.querySelector('.mod-row.selected')?.textContent.includes('PC sample')`, 'a whole Mod opens in the list of Mods');
    assert.equal(await evaluate(`localStorage.getItem('qaqr.arknights.operatorView')`), 'parts', 'only a click on the switch changes the remembered view');
    await evaluate(`localStorage.setItem('qaqr.arknights.operatorView', 'whole')`);
  } finally { for (const file of previewFiles) fs.rmSync(file, { force: true }); }
  passed('Mod details show the content in rows of tabs through the preview worker: inset controls, framing inside the canvas, a working progress bar, a height that keeps the animation and is remembered, and the larger window at the same item');
  // A Mod whose card shows an atlas page gets a frame of its skeleton; the page stays in the Mod.
  const dynamicDir = path.join(path.dirname(sample.path), 'DISABLED_PC dynamic');
  fs.mkdirSync(dynamicDir);
  fs.writeFileSync(path.join(dynamicDir, model + '.json'), JSON.stringify({ skeleton: { spine: '3.8.99' }, bones: [{ name: 'root' }], slots: [{ name: 'body', bone: 'root', attachment: 'body' }], skins: [{ name: 'default', attachments: { body: { body: { width: 40, height: 40 } } } }], animations: { Idle: {} } }));
  fs.writeFileSync(path.join(dynamicDir, model + '.atlas'), `\n${model}.png\nsize: 4,4\nformat: RGBA8888\nfilter: Linear,Linear\nrepeat: none\nbody\n  rotate: false\n  xy: 0, 0\n  size: 4, 4\n  orig: 4, 4\n  offset: 0, 0\n  index: -1\n`);
  fs.writeFileSync(path.join(dynamicDir, model + '.png'), electron.nativeImage.createFromBitmap(Buffer.from(Array.from({ length: 16 }, (_, index) => index % 2 ? [0x20, 0x40, 0xe0, 0xff] : [0xe0, 0x40, 0x20, 0x80]).flat()), { width: 4, height: 4 }).toPNG());
  // Simulate a legacy automatic import. Explicit selections are protected now.
  const store = runtimeRequire('./out/main/mods/store.cjs');
  store.set(store.owner(dynamicDir), 'selection', model + '.png');
  fs.copyFileSync(path.join(dynamicDir, model + '.png'), path.join(root, 'arknights-card-before.png'));
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  const card = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'PC dynamic');
  assert.match(card.previewUrl, /^data:image\/png;base64,/);
  const frame = electron.nativeImage.createFromDataURL(card.previewUrl);
  assert.ok(frame.getSize().width > 100, JSON.stringify(frame.getSize()));
  fs.writeFileSync(path.join(root, 'arknights-card-after.png'), frame.toPNG());
  assert.equal(fs.existsSync(path.join(dynamicDir, model + '.png')), true);
  // Drawn once: a second look leaves it, and a picture the user picks is never replaced.
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'PC dynamic').previewUrl, card.previewUrl);
  const pageUrl = await call('select-mod-preview', { characterName: '艾露猫', modName: 'PC dynamic', imageId: model + '.png', gameId: 'arknights' });
  assert.equal(pageUrl.success, true, JSON.stringify(pageUrl));
  await runtimeRequire('./out/main/games/arknights/service.cjs').refreshCardPreviews();
  assert.equal(store.get(store.owner(dynamicDir), 'selection'), model + '.png');
  assert.deepEqual(fs.readdirSync(dynamicDir).sort(), ['.atlas', '.json', '.png'].map(ext => model + ext));
  fs.rmSync(dynamicDir, { recursive: true });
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
    await panelClick('.amr-versions .amr-open-version');
    await panelWait('!!document.querySelector(".amr-page:not([hidden]) .amr-toggle")');
    await runPanel("window.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape'}))");
    await panelWait('!!document.querySelector(".amr-versions")?.clientWidth');
    await runPanel("window.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape'}))");
    await panelWait('!!document.querySelector("[data-part]")?.clientWidth');
    await runPanel("window.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape'}))");
    await panelClick('.amr-header h1 button');
    assert.equal(await runPanel('document.querySelectorAll("[data-option]").length'), 6);
    await panelClick('[data-option="story"]');
    await panelWait('document.querySelector(".amr-header h1").textContent.includes("剧情")');
    passed('The compact library overlay opens categories, operator parts, versions and Mod details and goes back one page at a time');
  } finally { floating.resetOverlayWindowsForModeChange(); }
  const overlay = new electron.BrowserWindow({ show: false, webPreferences: { preload: path.join(process.resourcesPath, 'app/out/preload/overlay.js'), sandbox: false, contextIsolation: true, offscreen: true } });
  const runOverlay = code => overlay.webContents.executeJavaScript(code, true);
  async function overlayWait(code) {
    for (let attempt = 0; attempt < 150; attempt++) { if (await runOverlay(code)) return; await new Promise(resolve => setTimeout(resolve, 40)); }
    throw Error('Overlay timeout: ' + code);
  }
  try {
    await overlay.loadFile(path.join(process.resourcesPath, 'app/out/renderer/overlay/index.html'));
    await overlayWait(`!!document.querySelector('.char-chip[data-name="罗德岛隐秘队"]')`);
    assert.equal(await runOverlay(`!!document.querySelector('.char-chip.active')`), false, 'hidden overlay did not select a large folder');
    overlay.webContents.send('overlay-window-shown');
    await overlayWait(`!!document.querySelector('.char-chip.active')`);
    await runOverlay(`document.querySelector('.char-chip[data-name="罗德岛隐秘队"]').click()`);
    await overlayWait(`document.querySelectorAll('#appearanceSections [role="tab"]').length > 1`);
    assert.equal(await runOverlay(`document.querySelector('#exclusiveBtn').classList.contains('active')`), false);
    await runOverlay(`[...document.querySelectorAll('#appearanceSections button')].find(button => button.textContent.includes('跨皮肤')).click()`);
    await waitFor(`!!document.querySelector('[data-ak-detail="arknights:shared"][aria-pressed="true"]') && !!document.querySelector('[data-mod-name="mobile pending"]')`, 'the overlay can still reveal other resources');
    await runOverlay(`[...document.querySelectorAll('#appearanceSections button')].find(button => button.textContent.includes('露营时间喵')).click()`);
    await overlayWait(`!!document.querySelector('[data-toggle="1"][data-mod="PC sample"]')`);
    assert.equal(await runOverlay(`document.querySelector('[data-mod="PC sample"] .mod-content-types .mod-type-badge').textContent`), '皮肤立绘');
    assert.equal(await runOverlay(`!!document.querySelector('[data-mod="PC sample"] .mod-name .mod-type-badge')`), false);
    await runOverlay(`document.querySelector('[data-toggle="1"][data-mod="PC sample"]').click()`);
    await overlayWait(`document.querySelector('[data-toggle="1"][data-mod="PC sample"]')?.dataset.enabled === 'true'`);
    await runOverlay(`document.querySelector('[data-toggle="1"][data-mod="conflict"]').click()`);
    await overlayWait(`!document.querySelector('#conflictConfirm').hidden`);
    assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'conflict').enabled, false);
    assert.equal(await runOverlay(`document.querySelector('#toast').textContent`), 'MOD冲突，请确认');
    await waitFor(`!!document.querySelector('.mod-conflict-confirm')`, 'main sees overlay pending conflict');
    await captureUI('arknights-pending-conflict.png');
    await runOverlay(`document.querySelector('#conflictConfirm button').click()`);
    await overlayWait(`document.querySelector('#conflictConfirm').hidden`);
    assert.equal((await call('get-mods', '艾露猫')).mods.filter(mod => mod.enabled).length, 2);
    fs.writeFileSync(path.join(root, 'arknights-overlay.png'), (await overlay.webContents.capturePage()).toPNG());
    await runOverlay(`document.querySelector('#bubbleToggleBtn').click()`);
    let side;
    for (let attempt = 0; attempt < 150; attempt++) { side = electron.BrowserWindow.getAllWindows().find(win => win.webContents.getURL().endsWith('/side-panel.html')); if (side && await side.webContents.executeJavaScript(`!!document.querySelector('.bubble-avatar')`)) break; await new Promise(resolve => setTimeout(resolve, 40)); }
    assert.ok(side);
    const visible = await side.webContents.executeJavaScript(`(() => { const input = document.querySelector('#sideCharacterSearch'); input.value = 'luodedao'; input.dispatchEvent(new Event('input')); return [...document.querySelectorAll('.bubble-avatar:not([hidden])')].map(el => el.dataset.name); })()`);
    assert.deepEqual(visible, ['罗德岛隐秘队']);
    await new Promise(resolve => setTimeout(resolve, 250));
    fs.writeFileSync(path.join(root, 'arknights-overlay-search.png'), (await side.webContents.capturePage()).toPNG());
    side.hide();
    await call('toggle-mod', { characterName: '艾露猫', modName: 'conflict', enable: false });
    await call('toggle-mod', { characterName: '艾露猫', modName: 'PC sample', enable: false });
    passed('Overlay skin tabs, type badges, pinyin character search and conflict confirmation work and synchronize with the main window');
  } finally { overlay.destroy(); }
  await evaluate(`document.querySelector('[data-mod-name="PC sample"]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 480, clientY: 330 }))`);
  await waitFor(`[...document.querySelectorAll('.mod-context-menu button')].some(button => button.textContent.includes('诊断'))`, 'M4A context tools');
  assert.equal(await evaluate(`[...document.querySelectorAll('.mod-context-menu button')].some(button => button.textContent === '重载此 MOD')`), true);
  await evaluate(`[...document.querySelectorAll('.mod-context-menu button')].find(button => button.textContent === '重载此 MOD').click()`);
  await waitFor(`document.querySelector('.toast-error')?.textContent.includes('QAQR')`, 'reload requires a connected game runtime');
  assert.equal(await evaluate(`!!document.querySelector('.mod-context-menu')`), false);
  await evaluate(`document.querySelector('[data-mod-name="PC sample"]').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 480, clientY: 330 }))`);
  await waitFor(`!!document.querySelector('.mod-context-menu')`, 'context menu after reload');
  await evaluate(`[...document.querySelectorAll('.mod-context-menu button')].find(button => button.textContent.includes('诊断')).click()`);
  await waitFor(`!!document.querySelector('.arknights-plan')`, 'actual worker diagnosis');
  await captureUI('arknights-diagnosis.png');
  await evaluate(`[...document.querySelectorAll('.arknights-dialog button')].find(button => button.textContent.includes('生成修复副本')).click()`);
  await waitFor(`!!document.querySelector('.arknights-result')`, 'create copy');
  mods = await call('get-mods', '艾露猫');
  assert(mods.mods.some(mod => /Repaired/.test(mod.name) && !mod.enabled));
  assert.deepEqual(fs.readFileSync(path.join(source, 'illust_char_4215_buddy_mh_2.png')), png);
  await click('.arknights-dialog-heading button');
  const windowFixture = path.join(root, 'window-game');
  fs.mkdirSync(windowFixture);
  const windowGamePath = path.join(windowFixture, 'Arknights.exe');
  fs.writeFileSync(windowGamePath, 'Synthetic window setting fixture, never executed');
  assert.equal((await call('game:update', { gameId: 'arknights', updates: { gamePath: windowGamePath } })).success, true);
  await preview.replacements(png);
  const prepared = await call('arknights:prepare-loader');
  assert.equal(prepared.success, true, JSON.stringify(prepared));
  assert.equal(prepared.bundleCount, 0);
  const cached = await call('arknights:prepare-loader');
  assert.equal(cached.success, true, JSON.stringify(cached));
  assert.equal(cached.cached, true, 'Unchanged launch preparation must reuse its build');
  assert.equal(fs.readFileSync(windowGamePath, 'utf8'), 'Synthetic window setting fixture, never executed');
  passed('Launch preparation invokes the real worker and native verifier, reuses an unchanged build, and never starts the synthetic game');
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
  await click('[data-section="arknights-tools"]');
  await waitFor(`!!document.querySelector('#settings-arknights-tools')`, 'M4A settings');
  const hd = '#settings-arknights-tools [role="switch"][aria-label="增强游戏原版小人"]';
  const master = '#settings-arknights-tools [role="switch"][aria-label="资源高清化"]';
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
  assert.equal(await evaluate(`document.querySelector('.settings-page[data-page="arknights-tools"] .settings-page-title').textContent`), '加载器');
  await captureUI('arknights-settings.png');
  await call('game:update', { gameId: 'arknights', updates: { gamePath: game.gamePath || '' } });
  await click('[data-section="game-paths"]');
  await waitFor(`!!document.querySelector('#settings-game-paths')`, 'Arknights paths page');
  assert.equal(await evaluate(`!!document.querySelector('#settings-fixer, [data-section="steam-bridge"], [data-backend-switch]')`), false);
  assert.equal(launchRequests.length, 0, 'No game or loader launches are permitted in this smoke scope');
  passed('Actual renderer context menu runs the offline worker and creates a disabled copy without changing its source; M4A settings render without XXMI controls; no game is launched');
  await require('./library-performance-smoke.cjs')({ electron, evaluate, waitFor, captureUI, handlers, root, passed, selectNativeAction });
  if (process.env.QAQR_ARKNIGHTS_GAME_EXE && process.env.QAQR_ARKNIGHTS_MOBILE_ZIP && process.env.QAQR_ARKNIGHTS_PC_ZIP) {
    const crypto = require('node:crypto');
    const hash = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
    const gamePath = process.env.QAQR_ARKNIGHTS_GAME_EXE;
    const protectedFiles = [gamePath, path.join(path.dirname(gamePath), 'Arknights_Data/StreamingAssets/AB/Windows/skinpack/char_4215_buddy.ab'), process.env.QAQR_ARKNIGHTS_MOBILE_ZIP, process.env.QAQR_ARKNIGHTS_PC_ZIP];
    const before = protectedFiles.map(hash);
    assert.equal((await call('game:update', { gameId: 'arknights', updates: { gamePath } })).success, true);
    const reports = [];
    for (const [name, filePath, expected] of [['Mobile attachment', process.env.QAQR_ARKNIGHTS_MOBILE_ZIP, 10], ['PC attachment', process.env.QAQR_ARKNIGHTS_PC_ZIP, 1]]) {
      const imported = await call('add-mod', { characterName: '艾露猫', filePath, modInfo: { name } });
      assert.equal(imported.success, true, JSON.stringify(imported));
      const analysis = await call('arknights:analyze', { characterName: '艾露猫', modName: name });
      assert.equal(analysis.success, true, JSON.stringify(analysis));
      assert.equal(analysis.plans.length, expected); assert.equal(analysis.matched, expected);
      if (expected === 1) assert.equal(analysis.renamed, 1);
      const copy = await call('arknights:create-copy', { token: analysis.token, selectedIds: analysis.plans.map(plan => plan.id) });
      assert.equal(copy.success, true, JSON.stringify(copy));
      assert.equal((await call('get-mods', '艾露猫')).mods.find(mod => mod.name === copy.modName).enabled, false);
      reports.push({ name, count: copy.count, path: copy.path, plans: analysis.plans, warnings: analysis.warnings });
    }
    const converted = (await call('get-mods', '艾露猫')).mods.find(mod => mod.name === 'Mobile attachment (PC)');
    assert(converted);
    assert.equal((await call('toggle-mod', { characterName: '艾露猫', modName: converted.name, enable: true })).success, true);
    const prepared = await call('arknights:prepare-loader');
    assert.equal(prepared.success, true, JSON.stringify(prepared));
    assert.equal(prepared.resourceCount, 10);
    assert.equal(prepared.bundleCount, 1);
    const component = await call('arknights:status');
    assert.match(component.loader, /ArkLoader\.exe$/);
    assert.equal(component.source, 'https://github.com/QAQ-Revival/Arknights-Mod-Tools');
    assert.equal(component.experimental, true);
    assert.equal(handlers.has('arknights:select-loader'), false);
    assert.deepEqual(protectedFiles.map(hash), before);
    assert.equal(launchRequests.length, 0);
    fs.writeFileSync(path.join(root, 'arknights-samples.json'), JSON.stringify(reports, null, 2));
    passed('Both supplied archives converted; the source-built worker rebuilt 10 resources into a verified external PC bundle, and the source-built loader checked it without starting the game; original files retain identical SHA-256');
  }
};
