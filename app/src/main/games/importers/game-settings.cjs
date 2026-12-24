"use strict";

// The settings of the games themselves that Mods depend on, set before a start with an importer. The values are the
// ones the authors of the importers ask for; anything already right is left alone, and so is everything else.
const fs = require("node:fs");
const path = require("node:path");
const { decode, editIni, iniValue, FOV } = require("../wuwa/tuning.cjs");
const { writeAtomic } = require("../../install/mi-forks.cjs");
const { wuwaRoot } = require("./profiles.cjs");
const failure = code => Object.assign(Error(code), { code });

// Wuthering Waves keeps them in SQLite. Ray tracing does not work on Direct3D 11, and the wounded effect swaps the
// textures Mods replace after a few hits.
const WUWA = { RayTracing: "0", RayTracedReflection: "0", RayTracedGI: "0", SkinDamageMode: "0" };
const BASE_FOV = 165;
function prepareWuwa({ gamePath }) {
  const root = wuwaRoot(gamePath);
  if (!root) throw failure("gameRequired");
  const folder = path.join(root, "Client/Saved/LocalStorage");
  let databases = [];
  try {
    databases = fs.readdirSync(folder).filter(name => /^LocalStorage\d*\.db$/i.test(name));
  } catch { /* The game was never started. */ }
  const { DatabaseSync } = require("node:sqlite");
  for (const name of databases) {
    const database = new DatabaseSync(path.join(folder, name), { timeout: 2000 });
    try {
      const read = database.prepare("SELECT value FROM LocalStorage WHERE key = ?");
      const write = database.prepare("INSERT INTO LocalStorage(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value");
      for (const [key, value] of Object.entries(WUWA)) if (read.get(key)?.value !== value) write.run(key, value);
    } finally {
      database.close();
    }
  }
  // From this camera angle on, characters switch to a simplified mesh that Mods do not replace. The tuning page keeps
  // the wanted value in UserEngine.ini; the game reads it from Engine.ini on Direct3D 11.
  const text = file => fs.existsSync(file) ? decode(fs.readFileSync(file)) : decode(null);
  const engineFile = path.join(root, "Client/Saved/Config/WindowsNoEditor/Engine.ini"), engine = text(engineFile);
  const wanted = iniValue(text(path.join(root, "Client/Config/UserEngine.ini")).text, FOV) ?? BASE_FOV;
  if (iniValue(engine.text, FOV) !== wanted) writeAtomic(engineFile, engine.encode(editIni(engine.text, { ConsoleVariables: { [FOV]: wanted } })));
}

// Genshin Impact keeps them as JSON in the registry, two of its values being JSON again. Dynamic Character Resolution
// draws characters on a target of another size, where Mods do not match.
const GENSHIN_KEYS = ["SOFTWARE\\miHoYo\\Genshin Impact", "SOFTWARE\\miHoYo\\原神"], GENSHIN_VALUE = "GENERAL_DATA_h2389025596", DYNAMIC_RESOLUTION = 21;
// The settings with it off, or null when it is off already.
function withoutDynamicResolution(bytes) {
  const end = bytes.indexOf(0), settings = JSON.parse(bytes.subarray(0, end < 0 ? bytes.length : end).toString("latin1"));
  const graphics = JSON.parse(settings.graphicsData), performance = JSON.parse(settings.globalPerfData);
  let changed = false;
  const grade = graphics.customVolatileGrades.find(entry => entry.key === DYNAMIC_RESOLUTION);
  if (!grade) changed = !!graphics.customVolatileGrades.push({ key: DYNAMIC_RESOLUTION, value: 1 });
  else if (grade.value === 2) { grade.value = 1; changed = true; }
  const saved = { index: 0, itemVersion: "OSRELWin5.0.0" }, item = performance.saveItems.find(entry => entry.entryType === DYNAMIC_RESOLUTION);
  if (!item) changed = !!performance.saveItems.push({ entryType: DYNAMIC_RESOLUTION, ...saved });
  else if (item.index === 1) { Object.assign(item, saved); changed = true; }
  if (!changed) return null;
  Object.assign(settings, { graphicsData: JSON.stringify(graphics), globalPerfData: JSON.stringify(performance) });
  return Buffer.from(JSON.stringify(settings) + "\0", "latin1");
}
function prepareGenshin({ registry = require("../../system/registry.cjs") }) {
  const key = GENSHIN_KEYS.find(name => registry.readBinary(name, GENSHIN_VALUE));
  if (!key) throw failure("startOnce");
  const next = withoutDynamicResolution(registry.readBinary(key, GENSHIN_VALUE));
  if (next) registry.writeBinary(key, GENSHIN_VALUE, next);
}

// Zenless Zone Zero keeps them as JSON in one .NET string, scrambled with a fixed word. A character that lands on
// certain letters of the word is spread over two bytes.
const ZZZ_HEAD = Buffer.from("0001000000ffffffff01000000000000000601000000", "hex"), ZZZ_END = 0x0b;
const ZZZ_WORD = Buffer.from("556ed19674d183ce956e67696ed0b52e47d0b06d65ce9f626a65d18174", "hex");
const spread = index => (ZZZ_WORD[index % ZZZ_WORD.length] & 0xc0) === 0xc0;
function decodeZzz(bytes) {
  if (!bytes.subarray(0, ZZZ_HEAD.length).equals(ZZZ_HEAD)) throw failure("unknownFormat");
  let at = ZZZ_HEAD.length, length = 0;
  for (let shift = 0; ; shift += 7) {
    const byte = bytes[at++];
    if (byte === undefined || shift > 28) throw failure("unknownFormat");
    length |= (byte & 0x7f) << shift;
    if (!(byte & 0x80)) break;
  }
  if (at + length + 1 !== bytes.length || bytes.at(-1) !== ZZZ_END) throw failure("unknownFormat");
  let text = "", high = 0;
  for (let index = 0; index < length; index++) {
    const value = bytes[at + index] ^ ZZZ_WORD[index % ZZZ_WORD.length];
    if (spread(index)) high = value ? 0x40 : 0;
    else { text += String.fromCharCode(value + high); high = 0; }
  }
  return text;
}
function encodeZzz(text) {
  const out = [];
  for (const letter of text) {
    let code = letter.charCodeAt(0);
    if (code > 0x7f) throw failure("unknownFormat");
    if (spread(out.length)) {
      const high = code > 0x40 ? 1 : 0;
      out.push(high ^ ZZZ_WORD[out.length % ZZZ_WORD.length]);
      code -= high * 0x40;
    }
    out.push(code ^ ZZZ_WORD[out.length % ZZZ_WORD.length]);
  }
  const length = [];
  for (let rest = out.length; ; rest >>>= 7) {
    length.push(rest > 0x7f ? rest & 0x7f | 0x80 : rest);
    if (rest <= 0x7f) break;
  }
  return Buffer.concat([ZZZ_HEAD, Buffer.from(length), Buffer.from(out), Buffer.from([ZZZ_END])]);
}
// The game's own layout: Windows line ends, four spaces, and each colon after the longest key so far.
function layoutZzz(value, level = 1) {
  if (value === null || typeof value !== "object") return typeof value === "string" ? `"${value.replace(/["\\]/g, "\\$&")}"` : String(value);
  const list = Array.isArray(value), entries = list ? value.map(item => [null, item]) : Object.entries(value);
  let longest = 0;
  const lines = entries.map(([key, item]) => {
    const label = list ? "" : `"${key}"${" ".repeat((longest = Math.max(longest, key.length)) - key.length + 1)}: `;
    return "    ".repeat(level) + label + layoutZzz(item, level + 1);
  });
  return `${list ? "[" : "{"}\r\n${lines.join(",\r\n")}${lines.length ? "\r\n" : ""}${"    ".repeat(level - 1)}${list ? "]" : "}"}`;
}
// Image Quality "Custom", High-Precision Character Animation off, Character Quality "High".
const ZZZ = { 3: 3, 13162: 0, 99: 1 };
function prepareZzz({ gamePath }) {
  const file = path.join(path.dirname(gamePath), "ZenlessZoneZero_Data/Persistent/LocalStorage/GENERAL_DATA.bin");
  if (!fs.existsSync(file)) throw failure("startOnce");
  const settings = JSON.parse(decodeZzz(fs.readFileSync(file)).replace(/^\uFEFF/, ""));
  const map = settings.SystemSettingDataMap ||= {};
  let changed = false;
  for (const [id, data] of Object.entries(ZZZ)) {
    if (map[id]?.Data === data) continue;
    map[id] = { ...(map[id] || { $Type: "MoleMole.SystemSettingLocalData", Version: 0 }), Data: data };
    changed = true;
  }
  if (changed) writeAtomic(file, encodeZzz("\r\n" + layoutZzz(settings)));
}
const PREPARE = { "wuthering-waves": prepareWuwa, "genshin-impact": prepareGenshin, zzz: prepareZzz };
module.exports = { adjusts: gameId => Object.hasOwn(PREPARE, gameId), adjust: (gameId, options) => PREPARE[gameId]?.(options), withoutDynamicResolution, decodeZzz, encodeZzz, layoutZzz };
