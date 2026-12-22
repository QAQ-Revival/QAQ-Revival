"use strict";

// Presets, pins, marks and dates name a Mod by its character and folder. When a library is brought
// into the layout by part (migration.cjs), they follow: a package becomes the versions made of it.
// Running it again changes nothing, as the older names are gone from the lists then.
const fs = require("node:fs");
const path = require("node:path");
const configStore = require("../../config/store.cjs");
const { mergedKey, bundleOf, selectionKey } = require("./resource-groups.cjs");

const GAME = "arknights";
const userData = name => path.join(require("electron").app.getPath("userData"), name);
const readJson = file => { try { return JSON.parse(fs.readFileSync(file, "utf8")); } catch { return null; } };
function writeJson(file, value) {
  fs.writeFileSync(file + ".new", JSON.stringify(value, null, 2));
  fs.renameSync(file + ".new", file);
}
const canonical = name => require("../../characters/catalog.cjs").getCharacterMappingEntry(name, GAME)?.displayName || name;
const id = mod => mod.characterName + "/" + mod.modName;
// Folders are the same whatever the case of their letters.
const nameOf = (characterName, modName) => (canonical(characterName) + "/" + modName).toLowerCase();

// The versions a preset's entry stands for: all of the package's, or the parts it had chosen.
function chosen(versions, keys) {
  if (!Array.isArray(keys)) return versions;
  const wanted = new Set(keys.map(selectionKey));
  return versions.filter(({ key }) => wanted.has(key) || wanted.has(mergedKey(key)) || (!key.startsWith("?") && wanted.has(bundleOf(key))));
}

function converter(packages) {
  const byName = new Map(packages.map(item => [nameOf(item.characterName, item.modName), item]));
  const compare = new Intl.Collator("zh-CN").compare;
  return {
    find: (characterName, modName) => byName.get(nameOf(characterName, modName)),
    // Of two packages on one part the later one by name was what the game showed.
    mods(list) {
      const known = [], rest = [];
      for (const mod of list || []) {
        const item = mod && mod.enabled !== false && byName.get(nameOf(mod.characterName || mod.character, mod.modName || mod.mod));
        if (item) known.push({ mod, item }); else rest.push(mod);
      }
      if (!known.length) return list;
      const parts = new Map();
      for (const { mod, item } of known.sort((a, b) => compare(id(a.item), id(b.item)))) {
        const { bundleKeys, characterName, modName, character, mod: _mod, ...extra } = mod;
        for (const version of chosen(item.versions, bundleKeys === undefined ? item.selection : bundleKeys))
          parts.set(version.key, { ...extra, characterName: version.characterName, modName: version.modName });
      }
      return [...rest, ...parts.values()];
    },
  };
}

const files = () => ({ presetsFile: userData("presets.json"), pauseFile: userData("overlay-quick-restore.json") });
// The first conversion of a library keeps what the lists were, for going back (migration.cjs).
function convert(packages, { root }) {
  if (!packages.length) return;
  const config = configStore.currentConfig, { presetsFile, pauseFile } = files();
  require("./migration.cjs").keepSettings(root, {
    presets: readJson(presetsFile)?.presetsByGame?.[GAME] || null, pauses: readJson(pauseFile)?.games?.[GAME] || null,
    config: { pinnedMods: config.pinnedMods, modOrders: config.modOrders, marked: config.markedMods?.[GAME], dates: config.modAddedAt?.["game:" + GAME], approvals: config.arknightsConflictApprovals },
  });
  apply(packages);
  delete config.arknightsConflictApprovals;
  configStore.saveConfig(config);
}
// A version that was renamed or moved: { from, to }, each a character and a Mod name.
function follow(moves) {
  if (!moves.length) return;
  apply(moves.map(({ from, to }) => ({ ...from, versions: [{ ...to, key: id(to) }] })));
  configStore.saveConfig(configStore.currentConfig);
}
function apply(packages) {
  const config = configStore.currentConfig, convertTo = converter(packages), { presetsFile, pauseFile } = files();
  const presets = readJson(presetsFile), pauses = readJson(pauseFile);
  const dates = config.modAddedAt?.["game:" + GAME];
  const scope = presets?.presetsByGame?.[GAME];
  if (Array.isArray(scope?.presets)) {
    for (const preset of scope.presets) preset.mods = convertTo.mods(preset.mods);
    writeJson(presetsFile, presets);
  }
  const paused = pauses?.games?.[GAME];
  if (paused) {
    if (paused.all) paused.all.mods = convertTo.mods(paused.all.mods);
    for (const entry of Object.values(paused.characters || {})) entry.mods = convertTo.mods(entry.mods);
    writeJson(pauseFile, pauses);
  }
  for (const field of ["pinnedMods", "modOrders"]) for (const [name, list] of Object.entries(config[field] || {})) {
    if (!Array.isArray(list) || !list.some(modName => convertTo.find(name, modName))) continue;
    // Versions filed under another character, such as a portrait of it, are listed there.
    config[field][name] = [...new Set(list.flatMap(modName => convertTo.find(name, modName)?.versions
      .filter(version => canonical(version.characterName) === canonical(name)).map(version => version.modName) || [modName]))];
  }
  const marked = config.markedMods?.[GAME];
  for (const [name, mods] of Object.entries(marked || {})) for (const [modName, entry] of Object.entries(mods)) {
    const item = convertTo.find(name, modName);
    if (!item) continue;
    delete mods[modName];
    for (const version of item.versions) (marked[version.characterName] ||= {})[version.modName] = { ...entry, name: version.modName, characterName: version.characterName, path: version.path, originalPath: version.path };
  }
  if (dates) for (const item of packages) {
    const name = canonical(item.characterName) + "/" + item.modName;
    if (!Number.isFinite(dates[name])) continue;
    for (const version of item.versions) dates[canonical(version.characterName) + "/" + version.modName] = dates[name];
    delete dates[name];
  }
}

function restore({ root }) {
  const saved = require("./migration.cjs").savedSettings(root);
  if (!saved) return;
  const config = configStore.currentConfig;
  const presetsFile = userData("presets.json"), presets = readJson(presetsFile);
  if (presets?.presetsByGame && saved.presets) { presets.presetsByGame[GAME] = saved.presets; writeJson(presetsFile, presets); }
  const { pinnedMods, modOrders, marked, dates, approvals } = saved.config;
  if (pinnedMods) config.pinnedMods = pinnedMods;
  if (modOrders) config.modOrders = modOrders;
  if (marked) (config.markedMods ||= {})[GAME] = marked;
  if (dates) (config.modAddedAt ||= {})["game:" + GAME] = dates;
  if (approvals) config.arknightsConflictApprovals = approvals;
  configStore.saveConfig(config);
}

module.exports = { convert, follow, restore, converter };
