const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

// Two short, silent PCM clips. The worker reads their durations and extracts the WAVs normally.
function writeSounds(directory) {
  return [4, 7].map(seconds => {
    const size = 8000 * seconds;
    const wav = Buffer.alloc(44 + size, 128);
    wav.write('RIFF');
    wav.writeUInt32LE(36 + size, 4);
    wav.write('WAVEfmt ', 8);
    wav.writeUInt32LE(16, 16);
    wav.writeUInt16LE(1, 20);
    wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(8000, 24);
    wav.writeUInt32LE(8000, 28);
    wav.writeUInt16LE(1, 32);
    wav.writeUInt16LE(8, 34);
    wav.write('data', 36);
    wav.writeUInt32LE(size, 40);
    const file = path.join(directory, `sound-${seconds}.wav`);
    fs.writeFileSync(file, wav);
    return file;
  });
}

module.exports = ({ window, evaluate, waitFor, click, captureUI, call, root, passed, electron, handlers }) => {
  const tab = (scope, text) => evaluate(`[...document.querySelectorAll('${scope} .ak-preview-tab')].find(b => b.textContent === '${text}').click()`);
  const close = async () => {
    await click('.ak-preview-header .icon-btn');
    await waitFor(`!document.querySelector('.ak-preview')`, 'content preview closed');
  };
  const seek = (scope, time) => evaluate(`(() => {
    const range = document.querySelector('${scope} .ak-seekbar input');
    range.value = '${time}';
    range.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);

  // The renderer already has the animation and the picture. Leave the worker's completion
  // markers intact to simulate partial cleanup, then open the part again.
  async function recoverFiles({ named, animated, open }) {
    const lost = async (modName, pick, file, role, ready) => {
      const source = { kind: 'mod', characterName: '艾露猫', modName };
      const index = await call('arknights:preview-open', source);
      assert.equal(index.success, true, JSON.stringify(index));
      const item = index.items.find(pick);
      assert.equal((await call('arknights:preview-extract', { source, key: index.key, ids: [item.id] })).success, true);
      const target = path.join(root, 'data/Arknights/Preview', index.key, item.id, file);
      fs.unlinkSync(target);
      await open(role === 'dynamic' ? 'illustration' : 'dynamic');
      await open(role);
      await waitFor(ready, 'missing ' + file + ' restored');
      assert.ok(fs.existsSync(target));
    };
    await lost(named('PC sample'), item => item.category === 'illustration', 'image.png', 'illustration', `document.querySelector('[data-ak-version$="›PC sample"] .ak-preview-image')?.naturalWidth > 0`);
    await lost(animated, item => item.role === 'dynamic', 'page1.png', 'dynamic', `!!document.querySelector('.ak-inline-view .ak-preview-canvas')?.spineView`);
    passed('Opening a part again repairs a missing picture or atlas page of its version');
  }

  async function audio() {
    const rows = '.ak-inline-view .ak-audio-line';
    const idle = `[...document.querySelectorAll('${rows} .ak-audio-time')].map(t => t.textContent).join(',') === '00:04,00:07' && !document.querySelector('${rows} .ak-seekbar')`;
    await waitFor(idle, 'idle sounds show only total durations');
    // Control the media clock without an audio device. Keep the real tabs, IPC, extraction and slider.
    await evaluate(`(() => {
      window.akSounds = { original: window.Audio, clips: [] };
      window.Audio = class {
        constructor(src) { this.src = src; this.currentTime = 0; window.akSounds.clips.push(this); }
        play() { this.paused = false; return Promise.resolve(); }
        pause() { this.paused = true; }
      };
    })()`);
    try {
      await click(rows + ':first-child .ak-audio-button');
      await waitFor(`document.querySelector('${rows}:first-child .ak-audio-time')?.textContent === '00:00/00:04' && window.akSounds.clips[0]?.paused === false`, 'first sound playing');
      const clip = await evaluate('window.akSounds.clips[0].src');
      assert.equal(fs.readFileSync(new URL(clip)).length, 44 + 4 * 8000);
      await evaluate('window.akSounds.clips[0].currentTime = 1.25');
      await waitFor(`document.querySelector('${rows}:first-child .ak-audio-time').textContent === '00:01/00:04' && document.querySelector('${rows}:first-child input')?.valueAsNumber === 1.25`, 'clock and range follow the clip');
      await seek(rows + ':first-child', 2.5);
      await waitFor(`window.akSounds.clips[0].currentTime === 2.5 && document.querySelector('${rows}:first-child .ak-audio-time').textContent === '00:02/00:04'`, 'seeking moves the media clock');
      await captureUI('arknights-audio-playing.png');
      await click(rows + ':last-child .ak-audio-button');
      await waitFor(`window.akSounds.clips[0].paused && window.akSounds.clips[1]?.paused === false &&
        document.querySelector('${rows}:first-child .ak-audio-time').textContent === '00:04' &&
        document.querySelector('${rows}:last-child .ak-audio-time').textContent === '00:00/00:07' &&
        document.querySelector('${rows}:last-child input')?.max === '7' && document.querySelectorAll('${rows} .ak-seekbar').length === 1`, 'only the second sound has a slider');
      await evaluate('window.akSounds.clips[1].onended()');
      await waitFor(idle, 'end of playback restores both totals');
      await click(rows + ':first-child .ak-audio-button');
      await waitFor('akSounds.clips[2]?.paused === false', 'sound replayed');
      await evaluate("window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', ctrlKey: true }))");
      await waitFor(`akSounds.clips[2].paused && ${idle}`, 'Ctrl+Tab stops preview audio');
      await click('.ak-preview-expand');
      await waitFor(`document.querySelectorAll('.ak-preview .ak-audio-line').length === 2`, 'expanded preview keeps the sound tab');
      await click('.ak-preview .ak-audio-button');
      await waitFor('akSounds.clips[3]?.paused === false', 'sound playing in expanded preview');
      await close();
      await waitFor('akSounds.clips.every(clip => clip.paused)', 'closing the preview stops audio');
    } finally {
      await evaluate('window.Audio = window.akSounds.original; delete window.akSounds');
    }
    passed('Audio lists show durations, track playback, seek, switch the single active row and restore totals at the end');
  }

  async function replacements(png, modName) {
    // Use the empty synthetic game's own preview key. Supply only its cached bundle index and
    // pictures. The main process still discovers the enabled Mod and its binding on every open.
    const characterName = await evaluate(`document.querySelector('.mod-view-title').textContent.trim()`);
    const index = await call('arknights:preview-open', { kind: 'game', characterName });
    assert.equal(index.success, true, JSON.stringify(index));
    const cache = path.join(root, 'data/Arknights/Preview', index.key);
    const bundles = ['skinpack/char_4215_buddy.ab', 'chararts/char_4215_buddy.ab'];
    const items = bundles.map((source, i) => {
      const id = String(i + 1).repeat(16);
      fs.mkdirSync(path.join(cache, id));
      fs.writeFileSync(path.join(cache, id, 'image.png'), png);
      fs.writeFileSync(path.join(cache, id, 'result.json'), JSON.stringify({ image: 'image.png' }));
      // The first is the picture the Mod is for: only what a Mod really replaces is marked.
      return { id, source, origin: 'game', kind: 'image', name: ['char_4215_buddy_mh_2', 'B.png'][i], title: ['A.png', 'B.png'][i] };
    });
    fs.writeFileSync(path.join(cache, 'index.json'), JSON.stringify({ items, bundles, warnings: [] }));
    const sample = (await call('get-mods', characterName)).mods.find(mod => mod.name === modName);
    assert.equal(sample.enabled, false);
    const file = 'illust_char_4215_buddy_mh_2.png';
    const manifest = path.join(sample.path, '.qaqr-resources.json');
    fs.writeFileSync(manifest, JSON.stringify({ schemaVersion: 1, resources: [{ file, target: file, bundle: bundles[0] }] }));
    assert.equal((await call('toggle-mod', { characterName, modName: sample.name, enable: true })).success, true);
    // The synthetic game has no bundle to lay the Mod over, so the pictures come from the cache above.
    const extract = handlers.get('arknights:preview-extract');
    electron.ipcMain.removeHandler('arknights:preview-extract');
    electron.ipcMain.handle('arknights:preview-extract', (event, args) =>
      extract(event, args.source?.effective ? { ...args, source: { ...args.source, effective: false }, key: index.key } : args));
    await click('[data-ak-view="game"]');
    const note = `document.querySelector('.ak-preview-replaced[role="note"]')?.textContent.includes('已启用的 Mod 替换') &&
      document.querySelector('.ak-preview-replaced-mod .link-btn')?.textContent === 'PC sample' &&
      document.querySelector('.ak-preview-replaced-mod [role="switch"]')?.getAttribute('aria-checked') === 'true'`;
    await waitFor(note, 'game resource shows the enabled Mod bound to its bundle');
    const marked = `document.querySelectorAll('.ak-preview .ak-preview-mod-dot').length === 1 &&
      document.querySelector('.ak-preview-tab[title="char_4215_buddy_mh_2"] .ak-preview-mod-dot')?.closest('button').textContent === 'A.png'`;
    assert.equal(await evaluate(marked), true, 'only the replaced tab gets a dot and its label stays unchanged');
    await captureUI('arknights-resource-replaced.png');
    await tab('.ak-preview', 'B.png');
    await waitFor(`document.querySelector('.ak-preview-tab.is-active[title="B.png"]') && !document.querySelector('.ak-preview-replaced')`, 'unrelated resource has no replacement note');
    assert.equal(await evaluate(marked), true, 'the dot follows the bundle, independently of the active tab');
    await tab('.ak-preview', 'A.png');
    await waitFor(note, 'returning to the bound resource restores the note');
    await click('.ak-preview-replaced-mod [role="switch"]');
    await waitFor(`document.querySelector('.ak-preview-tab.is-active[title="char_4215_buddy_mh_2"]') && !document.querySelector('.ak-preview-replaced, .ak-preview-mod-dot')`, 'disabling the Mod clears the note and the dot in place');
    assert.equal((await call('get-mods', characterName)).mods.find(mod => mod.name === sample.name).enabled, false);
    await click('[data-ak-view="parts"]');
    await waitFor(`!document.querySelector('.ak-preview')`, 'the parts replace the game resources');
    electron.ipcMain.removeHandler('arknights:preview-extract');
    electron.ipcMain.handle('arknights:preview-extract', extract);
    fs.unlinkSync(manifest);
    passed('Game resource replacements follow the selected bundle and refresh when the named Mod is disabled');
  }

  // Read the white square in the same ResizeObserver delivery as the player's resize.
  // Waiting for the next animation tick would miss a blank frame during a drag.
  async function resize() {
    await evaluate(`(() => {
      const canvas = document.querySelector('.ak-inline-view canvas');
      const copy = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
      const check = window.akResize = { width: canvas.clientWidth, height: canvas.clientHeight, blank: [] };
      check.observer = new ResizeObserver(() => {
        copy.clearRect(0, 0, 1, 1);
        copy.drawImage(canvas, canvas.width >> 1, canvas.height >> 1, 1, 1, 0, 0, 1, 1);
        if (!copy.getImageData(0, 0, 1, 1).data[3]) check.blank.push([canvas.width, canvas.height]);
        check.w = canvas.clientWidth;
        check.h = canvas.clientHeight;
      });
      check.observer.observe(canvas);
    })()`);
    try {
      const change = (selector, key) => evaluate(`document.querySelector('${selector}').dispatchEvent(new KeyboardEvent('keydown', { key: '${key}', bubbles: true }))`);
      await change('.mod-gallery-splitter-handle', 'ArrowLeft');
      await waitFor('akResize.w > akResize.width', 'preview widened');
      await change('.mod-gallery-splitter-handle', 'ArrowRight');
      await waitFor('akResize.w === akResize.width', 'preview width restored');
      await change('.ak-inline-resize', 'ArrowDown');
      await waitFor('akResize.h === akResize.height + 20', 'picture height changed');
      assert.deepEqual(await evaluate('akResize.blank'), [], 'a canvas resize must paint the current pose immediately');
    } finally {
      await evaluate('akResize.observer.disconnect(); delete window.akResize');
    }
  }

  async function layout() {
    const zoom = window.webContents.getZoomFactor();
    const originalWidth = await evaluate('innerWidth');
    const scaled = `Math.abs(innerWidth - ${originalWidth * zoom / 1.5}) <= 1`;
    const fitted = scope => `(() => {
      const canvas = document.querySelector('${scope} .ak-preview-canvas');
      const view = canvas?.spineView;
      return !!view && canvas.clientWidth > 0 && canvas.clientHeight > 0 &&
        canvas.width === Math.round(canvas.clientWidth * devicePixelRatio) && canvas.height === Math.round(canvas.clientHeight * devicePixelRatio) &&
        view.camera.zoom * view.bounds.width <= canvas.width + 1 && view.camera.zoom * view.bounds.height <= canvas.height + 1;
    })()`;
    await click('.character-rail-toggle');
    try {
      await waitFor(`document.querySelector('.character-rail.is-collapsed')?.offsetWidth === 52`, 'collapsed character rail');
      window.webContents.setZoomFactor(1.5);
      await waitFor(`${scaled} && document.documentElement.dataset.theme === 'light' && ${fitted('.ak-inline-view')}`, '150% light inline preview');
      assert.equal(await evaluate(`(() => {
        const box = document.querySelector('.ak-inline-preview');
        const canvas = box.querySelector('canvas').getBoundingClientRect();
        const actions = box.querySelector('.ak-preview-overlay .ak-preview-tabs');
        const controls = [...box.querySelectorAll('.ak-preview-overlay .ak-preview-tab, .ak-preview-controls, .ak-preview-actions')];
        return actions.lastElementChild.offsetTop > actions.firstElementChild.offsetTop &&
          box.querySelector('.ak-inline-rows').getBoundingClientRect().bottom <= canvas.top &&
          Math.abs(canvas.height - Number(box.querySelector('.ak-inline-resize').getAttribute('aria-valuenow'))) < 1 &&
          controls.every(el => {
            const rect = el.getBoundingClientRect();
            return rect.top >= canvas.bottom && rect.left >= canvas.left - 1 && rect.right <= canvas.right + 1 && el.scrollWidth <= el.clientWidth + 1;
          });
      })()`), true, 'content tabs stay above the picture and animation controls wrap below it');
      assert.equal(await evaluate(`(() => {
        const rail = document.querySelector('.character-rail').getBoundingClientRect();
        const panel = document.querySelector('.mod-library-panel').getBoundingClientRect();
        const entries = document.querySelectorAll('.ak-resource-entry');
        return Math.abs(panel.left - rail.right) < 1 && entries.length === 1 && !!document.querySelector('.ak-view-switch') &&
          [...entries].every(button => button.getBoundingClientRect().right <= panel.right + 1);
      })()`), true);
      await captureUI('arknights-collapsed-150.png');
      await click('.ak-preview-expand');
      await waitFor(fitted('.ak-preview'), 'larger window opens on the same model at 150%');
      assert.equal(await evaluate(`(() => {
        const dialog = document.querySelector('.ak-preview');
        const picture = dialog.querySelector('canvas').getBoundingClientRect();
        const tabs = [...dialog.querySelectorAll(':scope > .ak-preview-tabs')];
        return tabs.every(row => row.getBoundingClientRect().bottom <= picture.top) &&
          dialog.querySelector('.ak-preview-overlay').getBoundingClientRect().top >= picture.bottom;
      })()`), true, 'large preview keeps both category rows above the picture and player controls below it');
      await captureUI('arknights-content-preview.png');
      await click('.ak-preview .ak-preview-actions button:last-child');
      await waitFor(`document.fullscreenElement?.matches('.ak-preview .ak-preview-player.is-fullscreen') && ${fitted('.ak-preview')}`, 'fullscreen player is fitted');
      await tab('.ak-preview .ak-preview-overlay', 'Default');
      await waitFor(`document.fullscreenElement.querySelector('canvas').spineView.animation.name === 'Default' &&
        !document.fullscreenElement.querySelector('.ak-icon-button, .ak-seekbar, .ak-preview-clock') &&
        document.fullscreenElement.querySelectorAll('.ak-preview-actions button').length === 2`, 'static pose keeps view actions without playback controls');
      await tab('.ak-preview .ak-preview-overlay', 'Interact');
      await waitFor(`document.fullscreenElement.querySelector('.ak-seekbar input')?.max === '2'`, 'fullscreen animation switched');
      await evaluate(`(() => {
        const player = document.fullscreenElement;
        if (player.querySelector('canvas').spineView.playing) player.querySelector('.ak-icon-button').click();
      })()`);
      await seek('.ak-preview', 1.25);
      await waitFor(`(() => {
        const view = document.fullscreenElement.querySelector('canvas').spineView;
        return !view.playing && view.animation.name === 'Interact' && Math.abs(view.time - 1.25) < 0.01;
      })()`, 'fullscreen animation pauses and seeks');
      assert.equal(await evaluate(`(async () => {
        const view = document.fullscreenElement.querySelector('canvas').spineView;
        const next = () => new Promise(resolve => requestAnimationFrame(resolve));
        await next(); await next();
        let draws = 0;
        const original = view.render;
        view.render = function () { draws++; return original.call(this); };
        try {
          await next(); await next(); await next();
          return draws;
        } finally { view.render = original; }
      })()`), 0, 'a stationary paused player consumes no render frames');
      // The viewport rounds to whole CSS pixels on scaled displays. Check the actual
      // fullscreen element and its floating controls, independently of the media clock.
      const bounds = await evaluate(`(() => {
        const player = document.fullscreenElement;
        const rect = el => el.getBoundingClientRect().toJSON();
        return { player: rect(player), picture: rect(player.querySelector('canvas')), bar: rect(player.querySelector('.ak-preview-overlay')), width: innerWidth, height: innerHeight };
      })()`);
      const { player, picture, bar } = bounds;
      assert.ok(Math.abs(player.width - bounds.width) <= 1 && Math.abs(player.height - bounds.height) <= 1 &&
        Math.abs(picture.width - player.width) <= 1 && Math.abs(picture.height - player.height) <= 1 &&
        bar.left >= player.left && bar.right <= player.right && bar.top >= player.top && bar.bottom <= player.bottom && bar.height > 0,
      'fullscreen picture and controls fit: ' + JSON.stringify(bounds));
      await captureUI('arknights-fullscreen-150.png');
      await click('.ak-preview .ak-preview-actions button:last-child');
      await waitFor(`!document.fullscreenElement && ${scaled} && ${fitted('.ak-preview')}`, 'fullscreen exit returns to the preview');
      await close();
    } finally {
      await evaluate('document.fullscreenElement && document.exitFullscreen()');
      window.webContents.setZoomFactor(zoom);
      await waitFor(`Math.abs(innerWidth - ${originalWidth}) <= 1`, 'original zoom restored');
      await click('.character-rail-toggle');
    }
    passed('Light theme at 150% keeps the collapsed rail, preview, fullscreen animation controls and framing inside the window');
  }

  return { writeSounds, audio, replacements, recoverFiles, resize, layout };
};
