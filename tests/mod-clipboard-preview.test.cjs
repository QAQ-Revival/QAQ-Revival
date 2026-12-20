const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const vm = require('node:vm');
const Module = require('node:module');
const preview = require('../app/src/main/mods/clipboard-preview.cjs');
const gallery = require('../app/src/main/mods/preview-gallery.cjs');
const store = require('../app/src/main/mods/store.cjs');

const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIW2NgYGBgAAAABQABh6FO1AAAAABJRU5ErkJggg==', 'base64');
const webp = Buffer.from('UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA', 'base64');
const gif = Buffer.from('R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==', 'base64');
const url = (type, bytes) => 'data:image/' + type + ';base64,' + bytes.toString('base64');

// Run the isolated-world code against a fake canvas. Real pixel decoding is covered by mod-preview smoke.
function chromium() {
  const calls = [], settings = { output: url('webp', webp) };
  class WebContentsView {
    constructor({ webPreferences }) {
      assert.equal(webPreferences.nodeIntegration, false);
      assert.equal(webPreferences.contextIsolation, true);
      assert.equal(webPreferences.sandbox, true);
      assert.equal(webPreferences.offscreen, true);
      assert.equal(webPreferences.backgroundThrottling, false);
      const call = { closed: false };
      calls.push(call);
      class Image {
        naturalWidth = 15;
        naturalHeight = 26;
        async decode() {
          if (settings.corrupt) throw Error('Decode failed');
          call.source = this.src;
        }
      }
      const document = { createElement: () => ({
        getContext(kind, options) { call.alpha = options.alpha; return { drawImage() {} }; },
        toDataURL(type) { call.type = type; call.size = [this.width, this.height]; return settings.output; }
      }) };
      this.webContents = {
        loadURL: async target => { assert.equal(target, 'about:blank'); },
        executeJavaScriptInIsolatedWorld: (world, [{ code }]) => {
          assert.ok(world > 0);
          if (settings.stall) return new Promise(() => {});
          return vm.runInNewContext(code, { document, Image });
        },
        isDestroyed: () => false, close: () => { call.closed = true; }
      };
    }
  }
  return { WebContentsView, calls, settings };
}

test('a stalled hidden encoder times out, releases the view and allows the next paste', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { WebContentsView, calls, settings } = chromium();
  settings.stall = true;
  const stalled = preview.encode(png, WebContentsView);
  await new Promise(setImmediate);
  assert.equal(calls[0].closed, false);
  t.mock.timers.tick(15_000);
  await assert.rejects(stalled, { message: require('../app/src/shared/i18n/core.cjs').t('common.errors.timeout') });
  assert.equal(calls[0].closed, true);
  settings.stall = false;
  assert.deepEqual(await preview.encode(png, WebContentsView), { bytes: webp, ext: '.webp' });
  assert.equal(calls[1].closed, true);
});

test('both clipboard handlers save verified WebP in the store, keeping file picks and existing images intact', async t => {
  const temp = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(temp, 'qaqr-clipboard-'));
  for (const key of ['QAQR_DATA_DIR', 'QAQR_USER_DATA']) {
    const previous = process.env[key];
    process.env[key] = path.join(root, key);
    t.after(() => { if (previous === undefined) delete process.env[key]; else process.env[key] = previous; });
  }
  const file = require.resolve('../app/src/main/ipc/mods.cjs');
  t.after(() => {
    delete require.cache[file];
    store.close();
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true });
  });
  const mod = path.join(root, 'Mods', 'Demo', 'Mod');
  fs.mkdirSync(mod, { recursive: true });
  const imagePath = path.join(mod, 'preview.png');
  fs.writeFileSync(imagePath, png);
  const { WebContentsView, calls, settings } = chromium();
  const handlers = new Map(), notices = [];
  const clipboard = { availableFormats: () => [], readImage: () => ({ isEmpty: () => false, toPNG: () => png }) };
  const mocks = {
    '../../shared/i18n/core.cjs': { t: key => key },
    electron: { WebContentsView, clipboard, ipcMain: { handle: (key, action) => handlers.set(key, action), on() {} } },
    '../characters/directories.cjs': { resolveCharacterPath: () => path.dirname(mod) },
    '../characters/skins.cjs': { assertSafeAppearancePathSegment() {} },
    '../characters/images.cjs': { getLocalImageUrl: value => value },
    '../games/settings.cjs': { getActiveGameScopeId: () => 'demo' },
    '../games/endfield/preview3d/index.cjs': { register() {} },
    '../desktop/notifications.cjs': { notifyAllModWindowsChanged: (_, payload) => notices.push(payload) },
    '../mods/appearance.cjs': { resolveExistingModDirectoryAnyMode: () => ({ modPath: mod }) },
    '../mods/loaders.cjs': { route: () => null },
    '../mods/preview-gallery.cjs': gallery,
    '../mods/clipboard-preview.cjs': preview
  };
  const load = Module._load;
  t.mock.method(Module, '_load', function (name, parent, ...rest) {
    if (parent?.filename === file && (name === 'electron' || name.startsWith('../'))) return mocks[name] || {};
    return load.call(this, name, parent, ...rest);
  });
  require(file).registerIpc();
  const call = (suffix, args = {}) => handlers.get('set-mod-preview' + suffix)({}, { characterName: 'Demo', modName: 'Mod', ...args });
  const picked = call('', { imagePath });
  assert.equal(picked.success, true, picked.error);
  assert.equal(picked.previewUrl, url('png', png));
  assert.equal(gallery.findPreviewImageFile(mod), url('png', png));
  assert.equal(calls.length, 0);
  const results = await Promise.all([call('-from-data', { dataUrl: url('png', png) }), call('-from-clipboard')]);
  for (const result of results) {
    assert.equal(result.success, true, result.error);
    assert.equal(result.previewUrl, url('webp', webp));
  }
  assert.equal(calls.length, 2);
  for (const record of calls) assert.deepEqual(record, { closed: true, source: url('png', png), type: 'image/webp', alpha: true, size: [15, 26] });
  assert.equal(store.get(store.owner(mod), 'mime'), 'webp');
  assert.deepEqual(Buffer.from(store.get(store.owner(mod), 'image')), webp);
  assert.deepEqual(fs.readdirSync(mod), ['preview.png']);
  assert.deepEqual(fs.readFileSync(imagePath), png);
  settings.output = url('png', png);
  assert.equal((await call('-from-clipboard')).success, false);
  assert.equal(calls.at(-1).closed, true);
  settings.output = url('webp', png);
  assert.equal((await call('-from-data', { dataUrl: url('png', png) })).success, false);
  assert.equal((await call('-from-data', { dataUrl: 'data:image/png;base64,not-an-image' })).success, false);
  clipboard.readImage = () => ({ isEmpty: () => true });
  assert.deepEqual(await call('-from-clipboard'), { success: false, code: 'NO_IMAGE' });
  assert.equal(gallery.findPreviewImageFile(mod), url('webp', webp));
  assert.equal(notices.length, 3);
});

test('GIF, existing WebP and animated PNG keep their original bytes, including native clipboard formats', async () => {
  const { WebContentsView, calls, settings } = chromium();
  const acTL = Buffer.from('000000086163544c000000020000000000000000', 'hex');
  const apng = Buffer.concat([png.subarray(0, 33), acTL, png.subarray(33)]);
  for (const [type, original] of [['gif', gif], ['webp', webp], ['png', apng]]) {
    const data = preview.fromDataUrl(url(type, original));
    const clipboard = {
      availableFormats: () => ['image/' + type],
      readBuffer: () => original,
      readImage: () => assert.fail('would flatten to a single frame')
    };
    for (const source of [data, preview.fromClipboard(clipboard)]) {
      const saved = await preview.encode(source, WebContentsView);
      assert.deepEqual(saved, { bytes: original, ext: '.' + type });
      assert.equal(calls.at(-1).type, undefined, 'no canvas encoding');
    }
  }
  assert.throws(() => preview.fromDataUrl(url('png', gif)));
  assert.throws(() => preview.fromDataUrl('data:image/svg+xml;base64,PHN2Zz4='));
  settings.corrupt = true;
  await assert.rejects(preview.encode(gif, WebContentsView));
  assert.equal(calls.at(-1).closed, true);
});
