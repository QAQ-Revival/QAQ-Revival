const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const load = async () => ({
  ...(await import('../app/src/renderer/app/colorContrast.js')),
  ...(await import('../app/src/renderer/app/themePresets.js'))
});

// Pairs every preset must meet, as [foreground, background(s), minimum]. Backgrounds may be translucent
// over another background ([soft, base]); disabled controls are drawn at half opacity.
const PAIRS = [
  ['--fg', ['--bg', '--bg-raised', '--surface', '--surface-2'], 7],
  ['--fg', ['--surface-3'], 4.5],
  ['--fg-2', ['--bg', '--bg-raised', '--surface', '--surface-2'], 4.5],
  ['--fg-3', ['--bg-raised', '--surface'], 4.5],
  ['disabled', ['--bg-raised', '--surface'], 3],
  ['--accent-fg', ['--accent', '--accent-hover', '--accent-press'], 4.5],
  ['--accent-text', ['--bg-raised', '--surface', '--surface-2'], 4.5],
  ['--danger-fg', ['--danger'], 4.5],
  ['--danger', [['--danger-soft', '--bg-raised'], ['--danger-soft', '--surface']], 4.5],
  ['--fg', [['--warning-soft', '--bg-raised'], ['--danger-soft', '--bg-raised'], ['--success-soft', '--bg-raised'], ['--info-soft', '--bg-raised']], 4.5],
  ['--warning', ['--bg-raised', '--surface'], 4.5],
  ['--danger', ['--bg-raised', '--surface'], 4.5],
  ['--success', ['--bg-raised', '--surface'], 4.5],
  ['--info', ['--bg-raised', '--surface'], 4.5],
  ['--focus', ['--bg', '--bg-raised'], 3]
];

function contrastReport(vars, { contrastRatio, compositeOver, parseColor }) {
  const rows = [];
  const solid = name => {
    if (Array.isArray(name)) return compositeOver(vars[name[0]], vars[name[1]]);
    return parseColor(vars[name]);
  };
  for (const [foreground, backgrounds, min] of PAIRS) {
    for (const background of backgrounds) {
      const base = solid(background);
      const top = foreground === 'disabled' ? { ...parseColor(vars['--fg']), a: 0.5 } : vars[foreground];
      rows.push({ pair: `${foreground} / ${[].concat(background).join(' over ')}`, ratio: contrastRatio(top, base), min });
    }
  }
  return rows;
}

function tokensFromCss(mode) {
  const css = fs.readFileSync(path.join(__dirname, '../app/src/renderer/styles/tokens.css'), 'utf8');
  const blocks = [...css.matchAll(/(:root(?:,\s*:root\[data-theme="dark"\])?|:root\[data-theme="(?:dark|light)"\])\s*\{([^}]*)\}/g)];
  const vars = {};
  for (const [, selector, body] of blocks) {
    const forMode = selector.includes('light') ? 'light' : selector.includes('dark') ? 'dark' : 'any';
    if (forMode !== 'any' && forMode !== mode) continue;
    for (const [, name, value] of body.matchAll(/(--[a-z0-9-]+):\s*([^;]+);/g)) vars[name] = value.trim();
  }
  return vars;
}

test('contrast ratio follows the WCAG formula, including translucent colours', async () => {
  const { contrastRatio, relativeLuminance, parseColor, normalizeHex, compositeOver } = await load();
  assert.equal(contrastRatio('#000000', '#ffffff').toFixed(2), '21.00');
  assert.equal(contrastRatio('#ffffff', '#ffffff'), 1);
  assert.equal(contrastRatio('#777777', '#ffffff').toFixed(2), '4.48');
  assert.equal(contrastRatio('#ffffff', '#777777'), contrastRatio('#777777', '#ffffff'), 'order does not matter');
  assert.equal(relativeLuminance('#ffffff'), 1);
  assert.equal(relativeLuminance('#000000'), 0);
  assert.deepEqual(parseColor('#abc'), { r: 170, g: 187, b: 204, a: 1 });
  assert.deepEqual(parseColor('rgba(255, 93, 143, 0.13)'), { r: 255, g: 93, b: 143, a: 0.13 });
  assert.equal(parseColor('rgb(300, 0, 0)'), null);
  assert.equal(parseColor('red'), null);
  assert.equal(normalizeHex('#ABC'), '#aabbcc');
  assert.equal(normalizeHex('rgb(1, 2, 3)'), null, 'shared files only carry hex');
  assert.deepEqual(compositeOver('rgba(255, 255, 255, 0.5)', '#000000'), { r: 127.5, g: 127.5, b: 127.5, a: 1 });
  assert.equal(contrastRatio('rgba(0, 0, 0, 0)', '#ffffff'), 1, 'a transparent foreground is the background');
});

test('the default palette in code mirrors tokens.css, and the default preset writes no properties', async () => {
  const { DEFAULT_PALETTE, themeVars } = await load();
  const names = { bg: '--bg', raised: '--bg-raised', surface: '--surface', surface2: '--surface-2', surface3: '--surface-3', sunken: '--surface-sunken', fg: '--fg', fg2: '--fg-2', fg3: '--fg-3', accent: '--accent', accentFg: '--accent-fg', success: '--success', warning: '--warning', danger: '--danger', info: '--info' };
  for (const mode of ['dark', 'light']) {
    const css = tokensFromCss(mode);
    for (const [key, name] of Object.entries(names)) assert.equal(DEFAULT_PALETTE[mode][key], css[name], `${mode} ${name}`);
    assert.deepEqual(themeVars({ preset: 'default', accent: null, mode }).vars, {});
    assert.deepEqual(themeVars({ preset: 'unknown', accent: 'not a colour', mode }).vars, {}, 'bad stored values fall back to the default look');
  }
});

test('the accent foreground is the lighter or darker text by contrast, and weak fills are nudged until legible', async () => {
  const { accentTokens, pickForeground, contrastRatio, DEFAULT_PALETTE } = await load();
  assert.equal(pickForeground('#ffe14d').fg === '#ffffff', false, 'light yellow takes dark text');
  assert.equal(pickForeground('#0b3d91').fg, '#ffffff', 'deep blue takes white text');
  for (const mode of ['dark', 'light']) {
    const palette = DEFAULT_PALETTE[mode];
    for (const input of ['#ffffff', '#000000', '#ffe14d', '#7a7a7a', '#8a6bff', '#00a86b', '#ff0000', '#20b2aa', '#949494', '#d6246e']) {
      const result = accentTokens(input, mode, palette);
      for (const fill of ['--accent', '--accent-hover', '--accent-press'])
        assert.ok(contrastRatio(result.vars['--accent-fg'], result.vars[fill]) >= 4.5, `${mode} ${input} ${fill}`);
      for (const surface of [palette.raised, palette.surface, palette.surface2])
        assert.ok(contrastRatio(result.vars['--accent-text'], surface) >= 4.5, `${mode} ${input} accent text`);
      assert.equal(result.adjusted, result.accent !== input);
    }
  }
  // Mid grey is where both text colours are weakest; the dark candidate keeps the hue, so the fill is nudged.
  const grey = accentTokens('#7a7a7a', 'dark', DEFAULT_PALETTE.dark);
  assert.equal(grey.adjusted, true);
  assert.ok(grey.ratio >= 4.5);
  const fine = accentTokens('#0b3d91', 'light', DEFAULT_PALETTE.light);
  assert.equal(fine.adjusted, false);
  assert.equal(fine.accent, '#0b3d91');
});

test('every preset meets the contrast floor for text, disabled controls, buttons and alerts in dark and light', async () => {
  const lib = await load();
  assert.ok(lib.THEME_PRESETS.length >= 7 && lib.THEME_PRESETS.length <= 9);
  for (const preset of lib.THEME_PRESETS) {
    if (preset.id === 'default') continue;
    for (const mode of ['dark', 'light']) {
      const vars = lib.themeVars({ preset: preset.id, accent: null, mode }).vars;
      const failures = contrastReport(vars, lib).filter(row => row.ratio < row.min);
      assert.deepEqual(failures, [], `${preset.id} ${mode}`);
      const accent = lib.themeVars({ preset: preset.id, accent: null, mode }).accent;
      assert.equal(accent.adjusted, false, `${preset.id} ${mode} accent is legible as designed`);
    }
  }
});

test('preset properties are plain colour values that cannot carry CSS or addresses', async () => {
  const { THEME_PRESETS, themeVars } = await load();
  for (const preset of THEME_PRESETS)
    for (const mode of ['dark', 'light'])
      for (const [name, value] of Object.entries(themeVars({ preset: preset.id, accent: '#123456', mode }).vars)) {
        assert.match(name, /^--[a-z0-9-]+$/);
        assert.match(value, /^(#[0-9a-f]{6}|rgba\(\d{1,3}, \d{1,3}, \d{1,3}, [\d.]+\)|\d{1,3} \d{1,3} \d{1,3}|linear-gradient\(160deg, #[0-9a-f]{6}, #[0-9a-f]{6}\))$/, `${preset.id} ${mode} ${name}`);
      }
});

test('appearance files round-trip and carry no wallpaper image', async () => {
  const { exportAppearance, parseAppearanceImport } = await load();
  const exported = exportAppearance({ mode: 'system', preset: 'ocean', accent: '#ABCDEF', wallpaper: { focusX: 20, focusY: 75, overlay: 0.4, blur: 6, image: 'file:///C:/secret.png' } });
  assert.deepEqual(exported, { format: 'qaqr-appearance', version: 1, mode: 'system', preset: 'ocean', accent: '#abcdef', wallpaper: { focusX: 20, focusY: 75, overlay: 0.4, blur: 6 } });
  const parsed = parseAppearanceImport(JSON.stringify(exported));
  assert.deepEqual(parsed, { ok: true, value: { mode: 'system', preset: 'ocean', accent: '#abcdef', wallpaper: { focusX: 20, focusY: 75, overlay: 0.4, blur: 6 } }, ignored: [] });
  assert.deepEqual(exportAppearance({ mode: 'neon', preset: '../x', accent: 'url(x)' }), { format: 'qaqr-appearance', version: 1, mode: 'dark', preset: 'default', accent: null, wallpaper: {} });
  assert.deepEqual(parseAppearanceImport('{"format":"qaqr-appearance","version":1,"accent":null}').value, { accent: null });
});

test('wallpaper paths become quoted-safe file addresses and Settings writes win over per-game leftovers', async () => {
  const store = new Map();
  global.localStorage = {
    getItem: key => (store.has(key) ? store.get(key) : null),
    setItem: (key, value) => store.set(key, String(value)),
    removeItem: key => store.delete(key),
    key: index => [...store.keys()][index] ?? null,
    get length() { return store.size; }
  };
  const events = [];
  global.window = { dispatchEvent: event => events.push(event.type) };
  global.CustomEvent ??= class { constructor(type) { this.type = type; } };
  try {
    const bg = await import('../app/src/renderer/app/background.js');
    const url = bg.fileUrlFromPath('C:\\Users\\a b\\壁纸 #1 ("x").png');
    assert.equal(url, 'file:///C:/Users/a%20b/%E5%A3%81%E7%BA%B8%20%231%20(%22x%22).png');
    assert.equal(/["\\\s]/.test(url), false, 'nothing can close url("...")');
    assert.equal(bg.fileUrlFromPath('\\\\server\\share\\a.png'), 'file://server/share/a.png');
    store.set('personalization:endfield:customBgUrl', 'file:///C:/old.png');
    store.set('personalization:endfield:customBgBlur', '9');
    assert.equal(bg.readScopedBackgroundState('endfield').customBg, 'file:///C:/old.png', 'older per-game wallpapers still show');
    assert.deepEqual([bg.readScopedBackgroundState('endfield').focusX, bg.readScopedBackgroundState('endfield').focusY], [50, 50]);
    bg.writeBackgroundState({ customBg: url, focusX: 20, focusY: 80 });
    assert.equal(store.has('personalization:endfield:customBgUrl'), false);
    assert.equal(store.get('personalization:endfield:customBgBlur'), '9', 'values not written stay');
    const state = bg.readScopedBackgroundState('endfield');
    assert.deepEqual([state.customBg, state.focusX, state.focusY, state.bgBlur], [url, 20, 80, 9]);
    bg.writeBackgroundState({ customBg: null });
    assert.equal(bg.readScopedBackgroundState('wuthering-waves').customBg, null);
    assert.deepEqual(events, [bg.BACKGROUND_CHANGED_EVENT, bg.BACKGROUND_CHANGED_EVENT]);
  } finally {
    delete global.localStorage;
    delete global.window;
  }
});

test('appearance import rejects malformed and hostile files without applying any part', async () => {
  const { parseAppearanceImport } = await load();
  const base = { format: 'qaqr-appearance', version: 1 };
  const rejected = (input, error, field) => {
    const result = parseAppearanceImport(typeof input === 'string' ? input : JSON.stringify(input));
    assert.equal(result.ok, false, JSON.stringify(input).slice(0, 80));
    assert.equal(result.error, error);
    if (field) assert.equal(result.field, field);
    assert.equal('value' in result, false);
  };
  rejected('not json', 'notJson');
  rejected('[1,2]', 'notObject');
  rejected('null', 'notObject');
  rejected('"text"', 'notObject');
  rejected('x'.repeat(16 * 1024 + 1), 'tooLarge');
  rejected({ version: 1, preset: 'ocean' }, 'wrongFormat');
  rejected({ ...base, version: 2 }, 'unsupportedVersion');
  rejected({ ...base, version: '1' }, 'unsupportedVersion');
  for (const accent of ['red', '#12345', '#1234567', 'url(https://example.com/x.png)', '#fff;background:url(x)', 'rgb(1,2,3)', 'expression(alert(1))', 'var(--accent)', '#ff00ff\n', 42, true, {}, ['#ffffff']])
    rejected({ ...base, accent }, 'invalidField', 'accent');
  for (const mode of ['auto', 'DARK', '', null, 1]) rejected({ ...base, mode }, 'invalidField', 'mode');
  for (const preset of ['__proto__', 'constructor', '../../etc', '<script>', null, 'Ocean']) rejected({ ...base, preset }, 'invalidField', 'preset');
  rejected({ ...base, wallpaper: [] }, 'invalidField', 'wallpaper');
  rejected({ ...base, wallpaper: 'file:///C:/a.png' }, 'invalidField', 'wallpaper');
  rejected({ ...base, wallpaper: { focusX: 101 } }, 'invalidField', 'wallpaper.focusX');
  rejected({ ...base, wallpaper: { focusY: '50' } }, 'invalidField', 'wallpaper.focusY');
  rejected({ ...base, wallpaper: { overlay: 0.95 } }, 'invalidField', 'wallpaper.overlay');
  rejected({ ...base, wallpaper: { blur: -1 } }, 'invalidField', 'wallpaper.blur');
  rejected('{"format":"qaqr-appearance","version":1,"wallpaper":{"blur":1e999}}', 'invalidField', 'wallpaper.blur');
  // Unknown fields, including prototype keys, are reported and never copied.
  const extra = parseAppearanceImport('{"format":"qaqr-appearance","version":1,"preset":"forest","css":"body{display:none}","__proto__":{"polluted":true},"wallpaper":{"image":"file:///C:/a.png","blur":2}}');
  assert.equal(extra.ok, true);
  assert.deepEqual(extra.value, { preset: 'forest', wallpaper: { blur: 2 } });
  assert.deepEqual(extra.ignored.sort(), ['__proto__', 'css', 'wallpaper.image']);
  assert.equal({}.polluted, undefined);
  assert.equal(Object.getPrototypeOf(extra.value), Object.prototype);
});
