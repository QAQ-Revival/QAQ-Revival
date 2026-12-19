// Colour presets, accent derivation and the shareable appearance file. No DOM access here.
import {
  contrastRatio,
  mix,
  normalizeHex,
  parseColor,
  toHex,
  toRgba,
} from "./colorContrast.js";

const THEME_MODES = ["dark", "light", "system"];
const DEFAULT_PRESET = "default";
// Body text, icons on buttons and status text all aim at WCAG AA for normal text.
const MIN_TEXT_CONTRAST = 4.5;

// Mirrors tokens.css. The default preset never writes these; they only feed contrast maths for a custom accent.
const DEFAULT_PALETTE = {
  dark: {
    bg: "#111015",
    raised: "#17161c",
    surface: "#1d1c23",
    surface2: "#25242c",
    surface3: "#2f2e37",
    sunken: "#0c0b10",
    fg: "#f1f0f5",
    fg2: "#b0aebb",
    fg3: "#878592",
    accent: "#ff5d8f",
    accentFg: "#2b0511",
    success: "#3ecf8e",
    warning: "#f0b232",
    danger: "#ff6b62",
    info: "#6cb6ff",
  },
  light: {
    bg: "#f3f2f5",
    raised: "#fbfafc",
    surface: "#ffffff",
    surface2: "#f0eff3",
    surface3: "#e6e4ea",
    sunken: "#e9e8ec",
    fg: "#1b1a21",
    fg2: "#5b5966",
    fg3: "#737080",
    accent: "#d6246e",
    accentFg: "#ffffff",
    success: "#12804f",
    warning: "#a66300",
    danger: "#c9302c",
    info: "#1f6fc4",
  },
};

// Each preset carries a full dark and light palette. `line` is the tint used for borders and scroll thumbs.
const THEME_PRESETS = [
  { id: DEFAULT_PRESET, palettes: DEFAULT_PALETTE },
  {
    id: "ocean",
    palettes: {
      dark: {
        bg: "#0d1219",
        raised: "#121923",
        surface: "#17202c",
        surface2: "#1e2937",
        surface3: "#283545",
        sunken: "#090d13",
        fg: "#eef3f8",
        fg2: "#a9b6c6",
        fg3: "#8a99ab",
        line: "#dcebff",
        accent: "#4cb0ff",
        success: "#34d399",
        warning: "#f2b84b",
        danger: "#ff7470",
        info: "#7cc4ff",
      },
      light: {
        bg: "#eef2f6",
        raised: "#f8fafc",
        surface: "#ffffff",
        surface2: "#e9eef4",
        surface3: "#dde4ec",
        sunken: "#e3e9ef",
        fg: "#121a24",
        fg2: "#4a5868",
        fg3: "#5c6a7a",
        line: "#101e30",
        accent: "#0a66c2",
        success: "#0f7a4d",
        warning: "#975a00",
        danger: "#c42e2a",
        info: "#0b6e99",
      },
    },
  },
  {
    id: "forest",
    palettes: {
      dark: {
        bg: "#0e1411",
        raised: "#131a16",
        surface: "#18211c",
        surface2: "#1f2a24",
        surface3: "#29362f",
        sunken: "#0a0f0c",
        fg: "#eef5f0",
        fg2: "#a8b8ad",
        fg3: "#89998e",
        line: "#dcffeb",
        accent: "#4cc38a",
        success: "#8bd450",
        warning: "#e9b949",
        danger: "#ff7a6b",
        info: "#6cb6ff",
      },
      light: {
        bg: "#f0f4f1",
        raised: "#f9fbf9",
        surface: "#ffffff",
        surface2: "#e9efea",
        surface3: "#dce5de",
        sunken: "#e4eae5",
        fg: "#142019",
        fg2: "#4b5b51",
        fg3: "#5c6c62",
        line: "#14281c",
        accent: "#1f7a4d",
        success: "#3a7512",
        warning: "#8f5d00",
        danger: "#c0362c",
        info: "#1f6fc4",
      },
    },
  },
  {
    id: "amber",
    palettes: {
      dark: {
        bg: "#14110d",
        raised: "#1a1612",
        surface: "#211c17",
        surface2: "#2a241e",
        surface3: "#352e27",
        sunken: "#0f0c09",
        fg: "#f7f2ec",
        fg2: "#bfb4a7",
        fg3: "#9d9285",
        line: "#fff0dc",
        accent: "#f5a524",
        success: "#6fcf8a",
        warning: "#ffcf5c",
        danger: "#ff6f62",
        info: "#7ab8ff",
      },
      light: {
        bg: "#f6f2ec",
        raised: "#fcfaf7",
        surface: "#ffffff",
        surface2: "#f1ebe3",
        surface3: "#e6ded3",
        sunken: "#ebe5dd",
        fg: "#1f1a14",
        fg2: "#5c5247",
        fg3: "#6b6054",
        line: "#281c0e",
        accent: "#a85300",
        success: "#2f7d3a",
        warning: "#875800",
        danger: "#c0392b",
        info: "#1f6fc4",
      },
    },
  },
  {
    id: "amethyst",
    palettes: {
      dark: {
        bg: "#120f18",
        raised: "#18141f",
        surface: "#1e1927",
        surface2: "#262031",
        surface3: "#302a3d",
        sunken: "#0c0a11",
        fg: "#f3f0f8",
        fg2: "#b5adc4",
        fg3: "#958ca6",
        line: "#f0e6ff",
        accent: "#a78bfa",
        success: "#4ade80",
        warning: "#f5b83d",
        danger: "#ff6b81",
        info: "#67b7ff",
      },
      light: {
        bg: "#f4f2f8",
        raised: "#fbfafd",
        surface: "#ffffff",
        surface2: "#efecf5",
        surface3: "#e4dfee",
        sunken: "#e9e6f0",
        fg: "#1b1626",
        fg2: "#574f66",
        fg3: "#685f78",
        line: "#1e1432",
        accent: "#6d3fd6",
        success: "#16803f",
        warning: "#975b00",
        danger: "#c22a4a",
        info: "#1f6fc4",
      },
    },
  },
  {
    id: "graphite",
    palettes: {
      dark: {
        bg: "#101011",
        raised: "#161617",
        surface: "#1c1c1e",
        surface2: "#242426",
        surface3: "#2e2e31",
        sunken: "#0b0b0c",
        fg: "#f2f2f3",
        fg2: "#b2b2b6",
        fg3: "#909095",
        line: "#ffffff",
        accent: "#e4e4e7",
        success: "#4ade80",
        warning: "#f0b232",
        danger: "#ff6b62",
        info: "#7ab8ff",
      },
      light: {
        bg: "#f2f2f3",
        raised: "#fafafa",
        surface: "#ffffff",
        surface2: "#eeeeef",
        surface3: "#e3e3e5",
        sunken: "#e8e8ea",
        fg: "#18181b",
        fg2: "#52525b",
        fg3: "#67676f",
        line: "#18181b",
        accent: "#27272a",
        success: "#15803d",
        warning: "#975c06",
        danger: "#c62828",
        info: "#1d4ed8",
      },
    },
  },
  {
    id: "terracotta",
    palettes: {
      dark: {
        bg: "#15100e",
        raised: "#1b1512",
        surface: "#221a17",
        surface2: "#2b221e",
        surface3: "#362b26",
        sunken: "#0f0b09",
        fg: "#f7f0ed",
        fg2: "#c0b0a8",
        fg3: "#9e8d85",
        line: "#ffebe1",
        accent: "#ff7a50",
        success: "#5fcf8f",
        warning: "#f2c14e",
        danger: "#ff6161",
        info: "#78b6ff",
      },
      light: {
        bg: "#f7f1ee",
        raised: "#fdfaf8",
        surface: "#ffffff",
        surface2: "#f3ebe7",
        surface3: "#e9ddd7",
        sunken: "#eee5e0",
        fg: "#221612",
        fg2: "#5f4c45",
        fg3: "#705c54",
        line: "#28140e",
        accent: "#b0401c",
        success: "#1f7a45",
        warning: "#8a5900",
        danger: "#b3261e",
        info: "#1f6fc4",
      },
    },
  },
  {
    id: "contrast",
    palettes: {
      dark: {
        bg: "#000000",
        raised: "#0a0a0a",
        surface: "#121212",
        surface2: "#1c1c1c",
        surface3: "#262626",
        sunken: "#000000",
        fg: "#ffffff",
        fg2: "#e0e0e0",
        fg3: "#c8c8c8",
        line: "#ffffff",
        lineAlpha: [0.24, 0.5],
        accent: "#ffd400",
        success: "#5cf29a",
        warning: "#ffb020",
        danger: "#ff8080",
        info: "#8cc8ff",
      },
      light: {
        bg: "#ffffff",
        raised: "#ffffff",
        surface: "#ffffff",
        surface2: "#f0f0f0",
        surface3: "#e0e0e0",
        sunken: "#ebebeb",
        fg: "#000000",
        fg2: "#222222",
        fg3: "#3d3d3d",
        line: "#000000",
        lineAlpha: [0.28, 0.6],
        accent: "#0041c2",
        success: "#006b2e",
        warning: "#704400",
        danger: "#b00020",
        info: "#0041c2",
      },
    },
  },
];

const PRESET_IDS = THEME_PRESETS.map((preset) => preset.id);

function findPreset(id) {
  return THEME_PRESETS.find((preset) => preset.id === id) || THEME_PRESETS[0];
}

function rgbTriplet(value) {
  const { r, g, b } = parseColor(value);
  return `${r} ${g} ${b}`;
}

// Picks light or dark text for a filled colour by WCAG ratio; the dark choice keeps a hint of the fill's hue.
function pickForeground(fill) {
  const light = "#ffffff";
  const dark = toHex(mix(fill, "#000000", 0.85));
  const lightRatio = contrastRatio(light, fill);
  const darkRatio = contrastRatio(dark, fill);
  return lightRatio >= darkRatio
    ? { fg: light, ratio: lightRatio }
    : { fg: dark, ratio: darkRatio };
}

// Accent family for one mode. When neither text colour reaches AA, the fill itself is nudged
// away from the chosen text colour in small steps until it does; `adjusted` reports that.
function accentTokens(input, mode, palette) {
  const requested = normalizeHex(input) || palette.accent;
  let accent = requested;
  let { fg, ratio } = pickForeground(accent);
  const away = fg === "#ffffff" ? "#000000" : "#ffffff";
  for (let step = 0; ratio < MIN_TEXT_CONTRAST && step < 40; step += 1) {
    accent = toHex(mix(accent, away, 0.04));
    ratio = contrastRatio(fg, accent);
  }
  // Hover and press move further from the text colour, so they never read worse than the rest state.
  const hover = toHex(mix(accent, away, 0.1));
  const press = toHex(mix(accent, away, 0.2));
  // Accent used as text on cards: pull it towards the body text colour until it is legible everywhere.
  const textOn = [palette.raised, palette.surface, palette.surface2];
  const towards = mode === "dark" ? "#ffffff" : "#000000";
  let text = accent;
  for (
    let step = 0;
    step < 40 &&
    Math.min(...textOn.map((background) => contrastRatio(text, background))) <
      MIN_TEXT_CONTRAST;
    step += 1
  ) {
    text = toHex(mix(text, towards, 0.05));
  }
  const base = parseColor(accent);
  const [soft, soft2] = mode === "dark" ? [0.13, 0.22] : [0.09, 0.16];
  return {
    requested,
    accent,
    fg,
    ratio,
    adjusted: accent !== requested,
    vars: {
      "--accent": accent,
      "--accent-hover": hover,
      "--accent-press": press,
      "--accent-fg": fg,
      "--accent-text": text,
      "--accent-soft": toRgba(base, soft),
      "--accent-soft-2": toRgba(base, soft2),
      "--focus": text,
    },
  };
}

function paletteVars(palette, mode) {
  const dark = mode === "dark";
  const line = parseColor(palette.line);
  const [lineWeak, lineStrong] =
    palette.lineAlpha || (dark ? [0.07, 0.14] : [0.09, 0.18]);
  const soft = (value, alpha) => toRgba(parseColor(value), alpha);
  return {
    "--bg-rgb": rgbTriplet(palette.bg),
    "--bg": palette.bg,
    "--bg-raised": palette.raised,
    "--surface": palette.surface,
    "--surface-2": palette.surface2,
    "--surface-3": palette.surface3,
    "--surface-sunken": palette.sunken,
    "--bg-raised-solid": palette.raised,
    "--surface-solid": palette.surface,
    "--surface-2-solid": palette.surface2,
    "--input-bg": dark ? toRgba(line, 0.045) : palette.surface,
    "--line": toRgba(line, lineWeak),
    "--line-strong": toRgba(line, lineStrong),
    "--fg": palette.fg,
    "--fg-2": palette.fg2,
    "--fg-3": palette.fg3,
    "--success": palette.success,
    "--success-soft": soft(palette.success, dark ? 0.14 : 0.11),
    "--warning": palette.warning,
    "--warning-soft": soft(palette.warning, dark ? 0.14 : 0.13),
    "--danger": palette.danger,
    "--danger-fg": pickForeground(palette.danger).fg,
    "--danger-soft": soft(palette.danger, dark ? 0.14 : 0.1),
    "--info": palette.info,
    "--info-soft": soft(palette.info, dark ? 0.14 : 0.1),
    "--tile-bg": `linear-gradient(160deg, ${palette.surface3}, ${palette.raised})`,
    "--scroll-thumb": toRgba(line, dark ? 0.16 : 0.2),
    "--scroll-thumb-hover": toRgba(line, dark ? 0.28 : 0.34),
    "--switch-off": toRgba(line, dark ? 0.2 : 0.24),
    "--skeleton": toRgba(line, 0.06),
    "--skeleton-shine": toRgba(line, 0.1),
  };
}

// CSS custom properties for a preset in one resolved mode. The default preset without a custom
// accent yields no properties, so tokens.css stays the single source of the default look.
function themeVars({ preset, accent, mode }) {
  const resolved = mode === "light" ? "light" : "dark";
  const entry = findPreset(preset);
  const palette = entry.palettes[resolved];
  const custom = normalizeHex(accent);
  if (entry.id === DEFAULT_PRESET && !custom) {
    // Report what tokens.css actually draws on the accent.
    const info = accentTokens(palette.accent, resolved, palette);
    return {
      vars: {},
      accent: {
        ...info,
        fg: palette.accentFg,
        ratio: contrastRatio(palette.accentFg, palette.accent),
      },
    };
  }
  const accentInfo = accentTokens(custom || palette.accent, resolved, palette);
  const vars =
    entry.id === DEFAULT_PRESET
      ? { ...accentInfo.vars }
      : { ...paletteVars(palette, resolved), ...accentInfo.vars };
  return { vars, accent: accentInfo };
}

// Shareable appearance file. The wallpaper image never travels; only how it is framed.
const SHARE_FORMAT = "qaqr-appearance";
const SHARE_VERSION = 1;
const SHARE_MAX_LENGTH = 16 * 1024;
const WALLPAPER_LIMITS = {
  focusX: [0, 100],
  focusY: [0, 100],
  overlay: [0, 0.8],
  blur: [0, 20],
};

function exportAppearance({ mode, preset, accent, wallpaper = {} }) {
  const framing = {};
  for (const [key, [min, max]] of Object.entries(WALLPAPER_LIMITS)) {
    const value = Number(wallpaper[key]);
    if (Number.isFinite(value))
      framing[key] = Math.min(max, Math.max(min, value));
  }
  return {
    format: SHARE_FORMAT,
    version: SHARE_VERSION,
    mode: THEME_MODES.includes(mode) ? mode : "dark",
    preset: PRESET_IDS.includes(preset) ? preset : DEFAULT_PRESET,
    accent: normalizeHex(accent),
    wallpaper: framing,
  };
}

function fail(error, field) {
  return { ok: false, error, field };
}

// Untrusted input. Only listed fields are read; any listed field with a bad value rejects the whole
// file, so nothing is half-applied. Unknown fields are ignored and reported.
function parseAppearanceImport(text) {
  if (typeof text !== "string") return fail("notJson");
  if (text.length > SHARE_MAX_LENGTH) return fail("tooLarge");
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return fail("notJson");
  }
  if (!data || typeof data !== "object" || Array.isArray(data))
    return fail("notObject");
  const own = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
  if (data.format !== SHARE_FORMAT) return fail("wrongFormat", "format");
  if (data.version !== SHARE_VERSION)
    return fail("unsupportedVersion", "version");
  const known = ["format", "version", "mode", "preset", "accent", "wallpaper"];
  const ignored = Object.keys(data).filter((key) => !known.includes(key));
  const value = {};
  if (own(data, "mode")) {
    if (!THEME_MODES.includes(data.mode)) return fail("invalidField", "mode");
    value.mode = data.mode;
  }
  if (own(data, "preset")) {
    if (!PRESET_IDS.includes(data.preset))
      return fail("invalidField", "preset");
    value.preset = data.preset;
  }
  if (own(data, "accent")) {
    if (data.accent === null) value.accent = null;
    else {
      const hex = normalizeHex(data.accent);
      if (!hex) return fail("invalidField", "accent");
      value.accent = hex;
    }
  }
  if (own(data, "wallpaper")) {
    const framing = data.wallpaper;
    if (!framing || typeof framing !== "object" || Array.isArray(framing))
      return fail("invalidField", "wallpaper");
    value.wallpaper = {};
    for (const key of Object.keys(framing)) {
      const limits = WALLPAPER_LIMITS[key];
      if (!limits) {
        ignored.push(`wallpaper.${key}`);
        continue;
      }
      const number = framing[key];
      if (
        typeof number !== "number" ||
        !Number.isFinite(number) ||
        number < limits[0] ||
        number > limits[1]
      )
        return fail("invalidField", `wallpaper.${key}`);
      value.wallpaper[key] = number;
    }
  }
  return { ok: true, value, ignored };
}

export {
  THEME_MODES,
  DEFAULT_PRESET,
  DEFAULT_PALETTE,
  THEME_PRESETS,
  PRESET_IDS,
  MIN_TEXT_CONTRAST,
  WALLPAPER_LIMITS,
  SHARE_FORMAT,
  SHARE_VERSION,
  SHARE_MAX_LENGTH,
  findPreset,
  pickForeground,
  accentTokens,
  paletteVars,
  themeVars,
  exportAppearance,
  parseAppearanceImport,
};
