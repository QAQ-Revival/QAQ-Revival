"use strict";

// The in-game keys of a game's Mod loaders, for keyboards without F10, F11 or Insert.
// XXMI: d3dx.ini stays as shipped. A changed key goes into qaqm/qaqm_hotkeys.ini, which d3dx.ini includes through
// QAQR's includer; 3DMigoto lets an included file override a global section's values, so d3dx.ini's own value is the
// default and removing the override restores it. EFF: its keys live in data/EFF/eff.ini [Hotkeys] and are edited there.
const i18n = require("../../shared/i18n/core.cjs");
const fs = require("node:fs");
const path = require("node:path");
const { parseHotkeyExpression } = require("../overlay/hotkey-expression.cjs");
const layout = require("../persist/layout.cjs");
const { getLoaderDataRoot, IMPORTERS } = require("../runtime/data-paths.cjs");
const { resolveXxmiEnvRoot } = require("./environment.cjs");
const gamesSettings = require("./settings.cjs");

const fail = (key, values) => Error(i18n.t(`backend.hotkeys.${key}`, values));

// Keys all sides understand, by KeyboardEvent.code: [label, EFF name, 3DMigoto token]. 3DMigoto takes letters and digits
// bare ("VK_A" does not parse); QAQR's key helper sends the same tokens when it reloads Mods for the user.
const KEYS = new Map([
  ...Array.from({ length: 24 }, (_, i) => [`F${i + 1}`, [`F${i + 1}`, `F${i + 1}`, `VK_F${i + 1}`]]),
  ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("").map(c => [`Key${c}`, [c, c, c]]),
  ..."0123456789".split("").map(d => [`Digit${d}`, [d, d, d]]),
  ..."0123456789".split("").map(d => [`Numpad${d}`, [`Num ${d}`, `NUMPAD${d}`, `VK_NUMPAD${d}`]]),
  ["NumpadAdd", ["Num +", "NUMPADPLUS", "VK_ADD"]],
  ["NumpadSubtract", ["Num -", "NUMPADMINUS", "VK_SUBTRACT"]],
  ["NumpadMultiply", ["Num *", "NUMPADMULTIPLY", "VK_MULTIPLY"]],
  ["NumpadDivide", ["Num /", "NUMPADDIVIDE", "VK_DIVIDE"]],
  ["NumpadDecimal", ["Num .", "NUMPADDECIMAL", "VK_DECIMAL"]],
  ["Insert", ["Insert", "INSERT", "VK_INSERT"]],
  ["Delete", ["Delete", "DELETE", "VK_DELETE"]],
  ["Home", ["Home", "HOME", "VK_HOME"]],
  ["End", ["End", "END", "VK_END"]],
  ["PageUp", ["Page Up", "PAGEUP", "VK_PRIOR"]],
  ["PageDown", ["Page Down", "PAGEDOWN", "VK_NEXT"]],
  ["ArrowUp", ["↑", "UP", "VK_UP"]],
  ["ArrowDown", ["↓", "DOWN", "VK_DOWN"]],
  ["ArrowLeft", ["←", "LEFT", "VK_LEFT"]],
  ["ArrowRight", ["→", "RIGHT", "VK_RIGHT"]],
  ["Space", ["Space", "SPACE", "VK_SPACE"]],
  ["Enter", ["Enter", "ENTER", "VK_RETURN"]],
  ["Backspace", ["Backspace", "BACKSPACE", "VK_BACK"]],
  ["Semicolon", [";", "SEMICOLON", "VK_OEM_1"]],
  ["Equal", ["=", "EQUAL", "VK_OEM_PLUS"]],
  ["Comma", [",", "COMMA", "VK_OEM_COMMA"]],
  ["Minus", ["-", "MINUS", "VK_OEM_MINUS"]],
  ["Period", [".", "PERIOD", "VK_OEM_PERIOD"]],
  ["Slash", ["/", "/", "VK_OEM_2"]],
  ["Backquote", ["`", "TILDE", "VK_OEM_3"]],
  ["BracketLeft", ["[", "LEFTBRACKET", "VK_OEM_4"]],
  ["Backslash", ["\\", "BACKSLASH", "VK_OEM_5"]],
  ["BracketRight", ["]", "RIGHTBRACKET", "VK_OEM_6"]],
  ["Quote", ["'", "QUOTE", "VK_OEM_7"]]
]);
const MODIFIERS = ["ctrl", "alt", "shift"];

// A chord is { ctrl, alt, shift, key }, key being a KeyboardEvent.code from KEYS.
function chordFromInput(input) {
  if (!input || typeof input !== "object" || !KEYS.has(input.code) || MODIFIERS.some(m => input[m] !== undefined && typeof input[m] !== "boolean")) throw fail("unsupportedKey");
  return { ctrl: !!input.ctrl, alt: !!input.alt, shift: !!input.shift, key: input.code };
}
const sameChord = (a, b) => !!a && !!b && a.key === b.key && MODIFIERS.every(m => a[m] === b[m]);
const label = chord => [chord.ctrl && "Ctrl", chord.alt && "Alt", chord.shift && "Shift", KEYS.get(chord.key)[0]].filter(Boolean).join(" + ");
const keyByName = (index, name) => [...KEYS].find(([, names]) => names[index].toUpperCase() === name)?.[0] || null;

const effText = chord => [chord.ctrl && "Ctrl", chord.shift && "Shift", chord.alt && "Alt", KEYS.get(chord.key)[1]].filter(Boolean).join("+");
const EFF_ALIASES = { CONTROL: "CTRL", SLASH: "/", GRAVE: "TILDE" };
function parseEff(text) {
  const chord = { ctrl: false, alt: false, shift: false, key: null };
  for (const part of String(text || "").split("+")) {
    const name = EFF_ALIASES[part.trim().toUpperCase()] || part.trim().toUpperCase();
    const modifier = { CTRL: "ctrl", ALT: "alt", SHIFT: "shift" }[name];
    if (modifier) {
      if (chord[modifier]) return null;
      chord[modifier] = true;
    } else if (chord.key || !(chord.key = keyByName(1, name))) return null;
  }
  return chord.key ? chord : null;
}

// Modifiers not held are excluded explicitly, so Ctrl+F10 and F10 stay two different bindings.
function migotoText(chord) {
  const key = KEYS.get(chord.key)[2];
  return MODIFIERS.some(m => chord[m]) ? [...MODIFIERS.map(m => (chord[m] ? m : `no_${m}`)), key].join(" ") : `no_modifiers ${key}`;
}
const bare = token => token.toUpperCase().replace(/^VK_/, "");
const MIGOTO_MODIFIERS = { CTRL: "ctrl", CONTROL: "ctrl", ALT: "alt", MENU: "alt", SHIFT: "shift" };
// The chord a binding fires on, or null when it is more than one key and modifiers (left to its text then).
function parseMigoto(text) {
  const chord = { ctrl: false, alt: false, shift: false, key: null };
  for (const token of String(text || "").trim().split(/\s+/).filter(Boolean)) {
    if (/^no_/i.test(token)) continue;
    const modifier = MIGOTO_MODIFIERS[bare(token)];
    if (modifier) chord[modifier] = true;
    else if (chord.key || !(chord.key = [...KEYS].find(([, names]) => bare(names[2]) === bare(token))?.[0] || null)) return null;
  }
  return chord.key ? chord : null;
}
// The keys a binding holds down, in the labels the recorder uses.
function migotoLabel(text) {
  const names = { ctrl: "Ctrl", alt: "Alt", shift: "Shift" };
  const parts = String(text || "").trim().split(/\s+/).filter(token => token && !/^no_/i.test(token)).map(token => {
    const modifier = MIGOTO_MODIFIERS[bare(token)];
    return modifier ? names[modifier] : [...KEYS.values()].find(entry => bare(entry[2]) === bare(token))?.[0] || parseHotkeyExpression(token).displayLabel || token;
  });
  return parts.join(" + ");
}

// Sections and keys as 3DMigoto reads one file: case-insensitive, the first section and first value of a key win.
function readIni(file) {
  let text;
  try {
    text = fs.readFileSync(file, "utf8");
  } catch {
    return new Map();
  }
  const sections = new Map();
  let current = null;
  for (const raw of text.replace(/^﻿/, "").split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith(";")) continue;
    const header = /^\[(.+)\]$/.exec(line);
    if (header) {
      const name = header[1].trim().toLowerCase();
      current = sections.has(name) ? null : new Map();
      if (current) sections.set(name, current);
      continue;
    }
    const equals = line.indexOf("=");
    if (!current || equals < 1) continue;
    const key = line.slice(0, equals).trim().toLowerCase();
    if (!current.has(key)) current.set(key, line.slice(equals + 1).trim());
  }
  return sections;
}
const iniValue = (sections, key) => {
  const [section, name] = key.split("/");
  return sections.get(section)?.get(name) ?? null;
};

// XXMI rows; `hunting` ones are only registered while d3dx.ini [Hunting] hunting is not 0.
const MI_ROWS = [
  { id: "reload", keys: ["hunting/reload_config", "hunting/reload_fixes"] },
  { id: "wipe", keys: ["hunting/wipe_user_config"] },
  { id: "input", keys: ["input/toggle_input"] },
  { id: "showOriginal", keys: ["hunting/show_original"], hunting: true },
  { id: "toggleHunting", keys: ["hunting/toggle_hunting"], hunting: true, group: "debug" },
  { id: "analyseFrame", keys: ["hunting/analyse_frame"], hunting: true, group: "debug" },
  { id: "monitorPerformance", keys: ["hunting/monitor_performance"], group: "debug" },
  { id: "freezePerformance", keys: ["hunting/freeze_performance_monitor"], group: "debug" }
];
// Mod authors' hunting keys, listed under their ini names when d3dx.ini binds them.
const HUNTING_TARGETS = ["pixelshader", "vertexshader", "computeshader", "geometryshader", "domainshader", "hullshader", "indexbuffer", "vertexbuffer", "rendertarget"];
const HUNTING_KEYS = ["next_marking_mode", ...HUNTING_TARGETS.flatMap(target => [`previous_${target}`, `next_${target}`, `mark_${target}`]),
  "previous_vertexbuffer_slot", "next_vertexbuffer_slot", "done_hunting", "kill_deferred", ...[1, 2, 3, 4].flatMap(i => [`tune${i}_up`, `tune${i}_down`])];
const SECTION_NAMES = { hunting: "Hunting", input: "Input" };

function miPaths(gameId) {
  if (!IMPORTERS[gameId]) throw fail("unknownLoader");
  const env = resolveXxmiEnvRoot(gameId);
  return env && { ...env, overrides: layout.getQaqmBridgeFilePath(env.root, layout.QAQR_HOTKEYS_FILE), includer: layout.getQaqmBridgeFilePath(env.root, layout.QAQR_INCLUDER_FILE) };
}
function readOverrides(file) {
  const overrides = new Map();
  for (const [section, values] of readIni(file)) for (const [key, value] of values) overrides.set(`${section}/${key}`, value);
  return overrides;
}
function miState(paths) {
  const base = readIni(paths.d3dxPath), overrides = readOverrides(paths.overrides);
  const hunting = Number(iniValue(base, "hunting/hunting") || 0) !== 0;
  const extra = HUNTING_KEYS.filter(key => iniValue(base, `hunting/${key}`) !== null || overrides.has(`hunting/${key}`))
    .map(key => ({ id: key, name: key, keys: [`hunting/${key}`], hunting: true, group: "debug" }));
  const rows = [...MI_ROWS, ...extra].map(row => {
    const fallback = iniValue(base, row.keys[0]), text = overrides.get(row.keys[0]) ?? fallback;
    return { ...row, group: row.group || "common", text, chord: parseMigoto(text), value: migotoLabel(text), defaultValue: migotoLabel(fallback),
      customized: row.keys.some(key => overrides.has(key)), active: !row.hunting || hunting };
  });
  return { base, overrides, hunting, rows };
}
function writeOverrides(paths, overrides) {
  layout.ensureQaqmBridgeDir(paths.root);
  const includerExists = fs.existsSync(paths.includer);
  let includer = includerExists ? fs.readFileSync(paths.includer, "utf8") : "";
  if (!overrides.size) {
    fs.rmSync(paths.overrides, { force: true });
    includer = layout.removeIncludeEntry(includer, layout.QAQR_HOTKEYS_SECTION);
  } else {
    const lines = ["; Written by QAQ-Revival. Overrides key bindings in d3dx.ini; change them in QAQ-Revival."];
    for (const section of Object.keys(SECTION_NAMES)) {
      const entries = [...overrides].filter(([key]) => key.startsWith(`${section}/`));
      if (entries.length) lines.push("", `[${SECTION_NAMES[section]}]`, ...entries.map(([key, value]) => `${key.slice(section.length + 1)} = ${value}`));
    }
    fs.writeFileSync(paths.overrides, `${lines.join("\n")}\n`, "utf8");
    includer = layout.ensureIncludeEntry(includer, layout.QAQR_HOTKEYS_SECTION, layout.QAQR_HOTKEYS_FILE);
  }
  if (includerExists || overrides.size) layout.writeFileIfChanged(paths.includer, includer);
}
// d3dx.ini reaches the overrides through the includer the launch bridge adds; the next launch adds it otherwise.
async function ensureIncluded(gameId, paths) {
  let d3dx = "";
  try {
    d3dx = fs.readFileSync(paths.d3dxPath, "utf8");
  } catch { /* The bridge reports a missing d3dx.ini itself. */ }
  const included = new RegExp(`^\\s*include\\s*=\\s*${layout.escapeRegExp(layout.QAQR_BRIDGE_DIR)}[/\\\\]${layout.escapeRegExp(layout.QAQR_INCLUDER_FILE)}\\s*$`, "im").test(d3dx);
  if (!included && gameId === gamesSettings.getActiveGameScopeId()) await require("../overlay/keypress.cjs").ensureKeypressBridgeForActiveGame();
}
async function setMi(gameId, id, input) {
  const paths = miPaths(gameId);
  if (!paths) throw fail("xxmiMissing");
  const { base, overrides, rows } = miState(paths), row = rows.find(item => item.id === id);
  if (!row) throw fail("unknownKey");
  if (input === null) row.keys.forEach(key => overrides.delete(key));
  else {
    const chord = chordFromInput(input), clash = rows.find(other => other.id !== id && other.active && sameChord(other.chord, chord));
    if (clash) throw fail("conflict", { name: clash.name || i18n.t(`settings.hotkeys.rows.${clash.id}`) });
    for (const key of row.keys) {
      if (sameChord(parseMigoto(iniValue(base, key)), chord)) overrides.delete(key);
      else overrides.set(key, migotoText(chord));
    }
  }
  writeOverrides(paths, overrides);
  await ensureIncluded(gameId, paths);
}

const EFF_DEFAULTS = { reload: "F10", gui: "INSERT", toggle_mods: "F11" };
const effPaths = () => {
  const root = getLoaderDataRoot("EFF");
  return { ini: path.join(root, "eff.ini"), runtime: path.join(root, "eff.dll") };
};
function readEffText(file) {
  try {
    return fs.readFileSync(file, "utf8");
  } catch {
    return "";
  }
}
function effRows(text) {
  const values = new Map();
  let section = "";
  for (const raw of text.replace(/^﻿/, "").split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line[0] === ";" || line[0] === "#") continue;
    if (line[0] === "[" && line.endsWith("]")) section = line.slice(1, -1).trim().toLowerCase();
    else if (section === "hotkeys" && line.includes("=")) {
      const key = line.slice(0, line.indexOf("=")).trim().toLowerCase();
      if (!values.has(key)) values.set(key, line.slice(line.indexOf("=") + 1).trim());
    }
  }
  return Object.entries(EFF_DEFAULTS).map(([id, fallback]) => {
    const text = values.get(id) ?? fallback, chord = parseEff(text), standard = parseEff(fallback);
    return { id, group: "common", chord, value: chord ? label(chord) : text, defaultValue: label(standard), customized: !sameChord(chord, standard), active: true };
  });
}
// Changes one [Hotkeys] value in place and leaves every other line of eff.ini as it was.
function writeEffValue(text, key, value) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n", bom = text.startsWith("﻿") ? "﻿" : "";
  const lines = text.replace(/^﻿/, "").split(/\r?\n/);
  let section = "", last = -1, found = false;
  for (let i = 0; i < lines.length && !found; i++) {
    const line = lines[i].trim();
    if (line.startsWith("[") && line.endsWith("]")) {
      if (section === "hotkeys") break;
      section = line.slice(1, -1).trim().toLowerCase();
      if (section === "hotkeys") last = i;
    } else if (section === "hotkeys" && line) {
      if (!line.startsWith(";") && !line.startsWith("#") && line.slice(0, line.indexOf("=")).trim().toLowerCase() === key) {
        lines[i] = `${key}=${value}`;
        found = true;
      } else last = i;
    }
  }
  if (!found && last >= 0) lines.splice(last + 1, 0, `${key}=${value}`);
  else if (!found) {
    while (lines.length && !lines.at(-1).trim()) lines.pop();
    lines.push(...(lines.length ? [""] : []), "[Hotkeys]", `${key}=${value}`, "");
  }
  return bom + lines.join(eol);
}
function setEff(id, input) {
  const { ini, runtime } = effPaths();
  if (!fs.existsSync(ini) && !fs.existsSync(runtime)) throw fail("effMissing");
  const text = readEffText(ini), rows = effRows(text);
  if (!rows.some(row => row.id === id)) throw fail("unknownKey");
  const chord = input === null ? parseEff(EFF_DEFAULTS[id]) : chordFromInput(input);
  // EFF tells its global keys apart by the key alone, whatever the modifiers.
  const clash = rows.find(other => other.id !== id && other.chord?.key === chord.key);
  if (clash) throw fail("effConflict", { name: i18n.t(`settings.hotkeys.rows.${clash.id}`) });
  fs.writeFileSync(ini, writeEffValue(text, id, effText(chord)), "utf8");
}

const visible = rows => rows.map(({ id, name, group, value, defaultValue, customized, active }) => ({ id, name, group, value, defaultValue, customized, active }));
function status(gameId, loader) {
  if (loader === "eff") {
    if (gameId !== "endfield") throw fail("unknownLoader");
    const { ini, runtime } = effPaths(), available = fs.existsSync(ini) || fs.existsSync(runtime);
    return { loader, available, file: ini, rows: available ? visible(effRows(readEffText(ini))) : [] };
  }
  if (loader !== "xxmi") throw fail("unknownLoader");
  const paths = miPaths(gameId);
  if (!paths) return { loader, available: false, file: "", rows: [] };
  const state = miState(paths);
  return { loader, available: true, file: paths.d3dxPath, overrides: paths.overrides, hunting: state.hunting, rows: visible(state.rows) };
}
async function set(gameId, loader, id, input) {
  if (loader === "eff" && gameId === "endfield") setEff(id, input);
  else if (loader === "xxmi") await setMi(gameId, id, input);
  else throw fail("unknownLoader");
  return status(gameId, loader);
}
// The keys QAQR presses to reload the active game's Mods, when they are not plain F10 (which it presses by default).
function customReloadKeys(gameId = gamesSettings.getActiveGameScopeId()) {
  try {
    // These are d3dx.ini's keys, which only XXMI reads.
    const primary = require("./definitions.cjs").currentPrimaryLoader(gamesSettings.getGameById(gameId) || { id: gameId });
    const paths = IMPORTERS[gameId] && !primary?.dataRoot && miPaths(gameId);
    const text = paths && miState(paths).rows.find(row => row.id === "reload").text;
    return text && !sameChord(parseMigoto(text), { ctrl: false, alt: false, shift: false, key: "F10" }) ? text : null;
  } catch {
    return null;
  }
}

module.exports = { status, set, customReloadKeys, chordFromInput, parseEff, effText, parseMigoto, migotoText, migotoLabel, writeEffValue, effRows };
