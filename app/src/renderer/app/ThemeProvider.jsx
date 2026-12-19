import React from "react";
import { ThemeContext } from "./ThemeContext.js";
import { normalizeHex } from "./colorContrast.js";
import {
  DEFAULT_PRESET,
  PRESET_IDS,
  THEME_MODES,
  themeVars,
} from "./themePresets.js";

const THEME_STORAGE_KEY = "qaqr.theme";
const PRESET_STORAGE_KEY = "qaqr.theme.preset";
const ACCENT_STORAGE_KEY = "qaqr.theme.accent";
// Both modes' properties, read by the bootstrap script in index.html so a preset paints before React loads.
const VARS_STORAGE_KEY = "qaqr.theme.vars";

function readStored(key, accept, fallback) {
  try {
    const stored = localStorage.getItem(key);
    return accept(stored) ? stored : fallback;
  } catch {
    return fallback;
  }
}

function writeStored(key, value) {
  try {
    if (value === null || value === undefined) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {}
}

function readBootstrapNames() {
  try {
    const cached = JSON.parse(localStorage.getItem(VARS_STORAGE_KEY) || "{}");
    return [
      ...new Set([
        ...Object.keys(cached?.dark || {}),
        ...Object.keys(cached?.light || {}),
      ]),
    ].filter((name) => name.startsWith("--"));
  } catch {
    return [];
  }
}

function resolveTheme(mode) {
  if (mode !== "system") return mode;
  return window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

function ThemeProvider({ children }) {
  const [mode, setModeState] = React.useState(() =>
    readStored(THEME_STORAGE_KEY, (value) => THEME_MODES.includes(value), "dark"),
  );
  const [preset, setPresetState] = React.useState(() =>
    readStored(
      PRESET_STORAGE_KEY,
      (value) => PRESET_IDS.includes(value),
      DEFAULT_PRESET,
    ),
  );
  const [accent, setAccentState] = React.useState(() =>
    readStored(ACCENT_STORAGE_KEY, (value) => !!normalizeHex(value), null),
  );
  const [resolved, setResolved] = React.useState(() =>
    document.documentElement.getAttribute("data-theme") === "light"
      ? "light"
      : "dark",
  );
  const themes = React.useMemo(
    () => ({
      dark: themeVars({ preset, accent, mode: "dark" }),
      light: themeVars({ preset, accent, mode: "light" }),
    }),
    [preset, accent],
  );
  const themesRef = React.useRef(themes);
  themesRef.current = themes;
  // Inline properties on <html> override tokens.css; stale names from the previous preset are cleared first.
  const applied = React.useRef(null);
  const paint = React.useCallback((next) => {
    const style = document.documentElement.style;
    // The first pass also clears whatever the bootstrap script painted from the cache.
    applied.current ??= readBootstrapNames();
    for (const name of applied.current) style.removeProperty(name);
    const vars = themesRef.current[next].vars;
    for (const [name, value] of Object.entries(vars))
      style.setProperty(name, value);
    applied.current = Object.keys(vars);
    document.documentElement.setAttribute("data-theme", next);
  }, []);
  React.useLayoutEffect(() => {
    paint(resolved);
  }, [themes, resolved, paint]);
  React.useEffect(() => {
    let active = true;
    const apply = () => {
      if (!active) return;
      const next = resolveTheme(mode);
      paint(next);
      setResolved(next);
    };
    // Native menus and file pickers follow the same choice as the window.
    const synced = window.api.setNativeTheme?.(mode);
    if (synced?.then) synced.then(apply, apply);
    else apply();
    if (mode !== "system")
      return () => {
        active = false;
      };
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    query.addEventListener("change", apply);
    return () => {
      active = false;
      query.removeEventListener("change", apply);
    };
  }, [mode, paint]);
  React.useEffect(() => {
    const empty =
      !Object.keys(themes.dark.vars).length &&
      !Object.keys(themes.light.vars).length;
    writeStored(
      VARS_STORAGE_KEY,
      empty
        ? null
        : JSON.stringify({ dark: themes.dark.vars, light: themes.light.vars }),
    );
  }, [themes]);
  const setMode = React.useCallback((next) => {
    if (!THEME_MODES.includes(next)) return;
    writeStored(THEME_STORAGE_KEY, next);
    setModeState(next);
  }, []);
  const setPreset = React.useCallback((next) => {
    if (!PRESET_IDS.includes(next)) return;
    writeStored(PRESET_STORAGE_KEY, next === DEFAULT_PRESET ? null : next);
    setPresetState(next);
  }, []);
  // null returns the accent to the preset's own.
  const setAccent = React.useCallback((next) => {
    const hex = next === null ? null : normalizeHex(next);
    if (next !== null && !hex) return;
    writeStored(ACCENT_STORAGE_KEY, hex);
    setAccentState(hex);
  }, []);
  const value = React.useMemo(
    () => ({
      mode,
      setMode,
      resolved,
      preset,
      setPreset,
      accent,
      setAccent,
      accentInfo: themes[resolved].accent,
    }),
    [mode, setMode, resolved, preset, setPreset, accent, setAccent, themes],
  );
  return (
    <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>
  );
}
export { ThemeProvider };
