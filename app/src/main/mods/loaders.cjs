"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const electron = require("electron");
const fs = require("fs");
const path = require("path");
const crypto = require("node:crypto");
const { getGameLoaders, getGameLoader, currentPrimaryLoader } = require("../games/definitions.cjs");
const { getLoaderDataRoot } = require("../runtime/data-paths.cjs");
const previews = require("./preview-gallery.cjs");
const shelves = require("../characters/shelves.cjs");
// The Mod loaders games/definitions.cjs declares, at work: which are there and switched on, what their Mods count
// to, and the service behind every loader that does not own the game's Mod folder right now.
//
// A game may declare several primary loaders (Endfield: EFMR and EFMI). The game configuration's primaryLoader names
// the current one: it owns the game's Mod folder (games/settings.cjs getModsPath follows it), the game's own launch
// starts it and its switch is the disabledLoaders entry. The others are parked: listed with their switch off, their
// Mods shown on the Mods page like a companion loader's through a folder service made here, and left out of launches.
// Switching a parked one on makes it the current one. A primary loader may register { activate() }, which runs before
// it becomes current (EFMR installs itself there).
//
// A companion service (a loader that is not primary) brings
//   installed(), isEnabled(), setEnabled(enabled), characterMods(character), resolveCharacterMod(character, name, suffix),
//   setCharacterModEnabled(mod, enabled), removeCharacterMod(mod),
//   adoptImported(character, dir, name), describeMod(mod),
//   prepareLaunch(startGame), which does nothing while it is off and may start the game itself when offered
//   (returning { gameStarted: true }), and cancelLaunch().
const services = new Map();
const parked = new Map();
const serviceKey = (gameId, loaderId) => `${gameId}/${loaderId}`;
function register(gameId, loaderId, service) {
  if (!getGameLoader(gameId, loaderId)) throw Error(`Undeclared Mod loader: ${gameId}/${loaderId}`);
  services.set(serviceKey(gameId, loaderId), service);
}
const gameSettings = () => require("../games/settings.cjs");
const current = gameId => currentPrimaryLoader(gameSettings().getGameById(gameId) || { id: gameId });
// Where a loader keeps its Mods, whether or not it is the current one.
function loaderModsRoot(gameId, loader) {
  if (loader.dataRoot) return path.join(getLoaderDataRoot(loader.dataRoot), "Mods");
  return gameSettings().getResolvedGamePaths(gameId).folderModsPath || "";
}
// The folder an item has, or gets, in the library of a loader that is not the current one: under the same tab.
const itemFolder = (gameId, root, name) => shelves.rootOf(root, name) || shelves.newRoot(root, name, shelves.placeOf(gameSettings().getModsPath(gameId), name));
const SEGMENT = /^(?!\.)[^<>:"/\\|?*\u0000-\u001f]+(?<![. ])$/;
// A parked primary loader's Mods, by its folder-prefix convention: <root>/<character>/[DISABLED_]<Mod>.
function folderService(gameId, loader) {
  const prefix = loader.modState.prefix;
  const characterDir = characterName => {
    const root = loaderModsRoot(gameId, loader);
    if (!root || !SEGMENT.test(String(characterName || ""))) return null;
    return itemFolder(gameId, root, characterName);
  };
  const describeFolder = (dir, folder) => {
    const enabled = !folder.startsWith(prefix);
    return { folder: enabled ? folder : folder.slice(prefix.length), path: path.join(dir, folder), enabled };
  };
  function characterMods(characterName) {
    const dir = characterDir(characterName);
    if (!dir) return [];
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return [];
    }
    return entries.filter(entry => entry.isDirectory() && !entry.name.startsWith(".")).map(entry => describeFolder(dir, entry.name));
  }
  function resolveCharacterMod(characterName, name, suffix = "") {
    const dir = characterDir(characterName);
    if (!dir) return null;
    for (const base of [name, suffix && name.endsWith(suffix) ? name.slice(0, -suffix.length) : null]) {
      if (!base || !SEGMENT.test(base)) continue;
      for (const folder of [base, prefix + base]) if (isDirectory(path.join(dir, folder))) return describeFolder(dir, folder);
    }
    return null;
  }
  function setCharacterModEnabled(mod, enabled) {
    const dir = path.dirname(mod.path);
    const target = path.join(dir, enabled ? mod.folder : prefix + mod.folder);
    if (path.resolve(target) === path.resolve(mod.path)) return;
    if (fs.existsSync(target)) throw Error(i18n.t("backend.games.launch.parkedModExists"));
    fs.renameSync(mod.path, target);
  }
  return {
    installed: () => true,
    isEnabled: () => false,
    characterMods,
    resolveCharacterMod,
    setCharacterModEnabled,
    removeCharacterMod: mod => require("../system/files.cjs").movePathToRecycleBin(mod.path, "delete parked loader mod"),
    adoptImported: () => null,
    // Only an explicit choice installs into a parked loader; it never claims imports by itself.
    install(characterName, dir, name) {
      const target = characterDir(characterName);
      if (!target) throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
      fs.mkdirSync(target, { recursive: true });
      const base = String(name || path.basename(dir)).replace(/^DISABLED_/i, "");
      let folder = base;
      for (let index = 2; [folder, prefix + folder].some(item => fs.existsSync(path.join(target, item))); index++) folder = `${base} (${index})`;
      const destination = path.join(target, folder);
      try {
        fs.renameSync(dir, destination);
      } catch (error) {
        if (error.code !== "EXDEV") throw error;
        fs.cpSync(dir, destination, { recursive: true });
        fs.rmSync(dir, { recursive: true, force: true });
      }
      return { name: folder, path: destination };
    },
    prepareLaunch: async () => undefined,
    cancelLaunch: () => {}
  };
}
function parkedService(gameId, loader) {
  const key = serviceKey(gameId, loader.id);
  if (!parked.has(key)) parked.set(key, folderService(gameId, loader));
  return parked.get(key);
}
// Loaders beside the current primary one, with the service that runs each of them.
const companions = gameId => {
  const primary = current(gameId);
  return getGameLoaders(gameId).flatMap(loader => {
    if (loader.id === primary?.id) return [];
    const service = loader.primary ? parkedService(gameId, loader) : services.get(serviceKey(gameId, loader.id));
    return service ? [{ ...loader, service }] : [];
  });
};
const installedCompanions = gameId => companions(gameId).filter(loader => !loader.primary && loader.service.installed());
function present(gameId) {
  const installed = new Set(installedCompanions(gameId).map(loader => loader.id));
  return getGameLoaders(gameId).filter(loader => loader.primary || installed.has(loader.id));
}
// Loaders are peers: each has a switch, and a launch loads those that are on. With a single declared loader there
// is nothing to choose between, so it has none and is always on.
const switchable = gameId => getGameLoaders(gameId).length > 1;
const switchedOff = gameId => {
  const ids = gameSettings().getGameById(gameId)?.disabledLoaders;
  return Array.isArray(ids) ? ids : [];
};
function primaryEnabled(gameId) {
  const primary = current(gameId);
  return !switchable(gameId) || !primary || !switchedOff(gameId).includes(primary.id);
}
async function setEnabled(gameId, loaderId, enabled) {
  const loader = switchable(gameId) ? getGameLoader(gameId, loaderId) : null;
  if (!loader || typeof enabled !== "boolean") throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
  if (loader.primary) {
    const others = switchedOff(gameId).filter(id => id !== loaderId);
    if (loader.id === current(gameId)?.id) {
      gameSettings().updateActiveGameConfig({ disabledLoaders: enabled ? others : [...others, loaderId] }, gameId);
      return;
    }
    // A parked primary loader is off already; switched on, it takes over from the current one.
    if (!enabled) return;
    await services.get(serviceKey(gameId, loaderId))?.activate?.();
    gameSettings().updateActiveGameConfig({ primaryLoader: loaderId, loaderPicked: true, disabledLoaders: others }, gameId);
    return;
  }
  const service = services.get(serviceKey(gameId, loaderId));
  if (!service?.installed()) throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
  await service.setEnabled(enabled);
}
// What the interface needs. One entry means there is nothing to tell apart.
// `primary` marks the current primary loader.
function describe(gameId) {
  const primary = current(gameId)?.id;
  return present(gameId).map(loader => ({
    id: loader.id,
    label: loader.label,
    primary: loader.id === primary,
    switchable: switchable(gameId),
    enabled: loader.id === primary ? primaryEnabled(gameId) : !loader.primary && services.get(serviceKey(gameId, loader.id)).isEnabled()
  }));
}
// The loader fields of the current primary loader's Mods, none while it is the only loader.
function primaryFields(gameId) {
  const loaders = present(gameId), primary = current(gameId);
  return { ...(loaders.length > 1 && primary ? { loader: primary.id, loaderLabel: primary.label } : {}), ...modType(primary) };
}
// Pak Mods have no scripts, so the pages leave out what only makes sense for those.
const modType = loader => loader?.id === "pak" ? { modType: "pak" } : {};
const isFile = file => {
  try {
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
const isDirectory = file => {
  try {
    return fs.statSync(file).isDirectory();
  } catch {
    return false;
  }
};
// Counts by the declared convention alone: a list of characters never reads the Mods themselves.
function countMods(directory, modState) {
  const counts = { modCount: 0, enabledCount: 0 };
  let entries;
  try {
    entries = fs.readdirSync(directory, { withFileTypes: true });
  } catch {
    return counts;
  }
  for (const entry of entries) {
    if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
    let enabled;
    if (modState.kind === "marker-file") {
      const marker = path.join(directory, entry.name, modState.file);
      enabled = isFile(marker);
      if (!enabled && !isFile(path.join(directory, entry.name, "DISABLED_" + modState.file)) && !modState.disabledSuffixes.some(suffix => isFile(marker + suffix))) continue;
    } else enabled = !entry.name.startsWith(modState.prefix);
    counts.modCount += 1;
    if (enabled) counts.enabledCount += 1;
  }
  return counts;
}
// A character's counts per loader and in total, from the current primary loader's own.
function countPlan(gameId) {
  const currentId = current(gameId)?.id;
  return present(gameId).map(loader => ({ id: loader.id, modState: loader.modState,
    primary: loader.id === currentId, root: loader.id === currentId ? "" : loaderModsRoot(gameId, loader) }));
}
function characterCounts(gameId, characterName, primary, loaders = countPlan(gameId)) {
  const own = { modCount: Number(primary?.modCount || 0), enabledCount: Number(primary?.enabledCount || 0) };
  if (loaders.length < 2) return own;
  const byLoader = {}, total = { modCount: 0, enabledCount: 0 };
  for (const loader of loaders) {
    const { root, folders } = loader;
    const counts = loader.primary ? own
      : root && (!folders || folders.has(characterName.toLowerCase())) && path.basename(String(characterName || "")) === characterName ? countMods((loader.find || shelves.finder(root))(characterName), loader.modState)
        : { modCount: 0, enabledCount: 0 };
    byLoader[loader.id] = counts;
    total.modCount += counts.modCount;
    total.enabledCount += counts.enabledCount;
  }
  return { ...total, loaders: byLoader };
}
// The character entries of a list with the counts of all loaders, the form lists show and sort by.
function withCounts(entries, gameId) {
  const loaders = countPlan(gameId);
  if (loaders.length < 2) return entries;
  // Probe each companion installation once per list. A sparse companion
  // library need not open a missing directory for every primary character.
  for (const loader of loaders) if (loader.root) {
    try {
      loader.find = shelves.finder(loader.root);
      loader.folders = new Set(shelves.items(loader.root).map(item => item.name.toLowerCase()));
    } catch { /* Count directly when the parent cannot be listed. */ }
  }
  return entries.map(entry => ({ ...entry, ...characterCounts(gameId, entry.displayName, entry, loaders) }));
}
const nameSuffix = loader => ` (${loader.label})`;
function primaryHas(gameId, characterPath, name) {
  const prefix = current(gameId)?.modState.prefix || "";
  return !!characterPath && [name, prefix + name].some(folder => fs.existsSync(path.join(characterPath, folder)));
}
// The companion Mod an action on the Mods page addresses, if that is what it names. A Mod of the primary loader
// with that name wins, so every existing action keeps its target.
function route(gameId, characterName, modName, primaryCharacterPath) {
  const loaders = companions(gameId);
  if (!loaders.length || primaryHas(gameId, primaryCharacterPath, modName)) return null;
  for (const loader of loaders) {
    try {
      const mod = loader.service.resolveCharacterMod(characterName, modName, nameSuffix(loader));
      if (mod) return { loader, service: loader.service, mod };
    } catch { /* A name that loader cannot hold. */ }
  }
  return null;
}
// The Mods page entries of a character's companion Mods, in the shape the primary loader's entries have. One named
// like a Mod already listed carries its loader's name as a suffix.
function entries({ gameId, characterName, primaryCharacterPath, taken, addedAtAccessor, imageUrl }) {
  const names = new Set(taken), listed = [];
  for (const loader of companions(gameId)) {
    let mods = [];
    try {
      mods = loader.service.characterMods(characterName);
    } catch { /* A name that loader cannot hold. */ }
    for (const mod of mods) {
      const name = names.has(mod.folder) || primaryHas(gameId, primaryCharacterPath, mod.folder) ? mod.folder + nameSuffix(loader) : mod.folder;
      names.add(name);
      listed.push({ loader, mod, name });
    }
  }
  return listed.map(({ loader, mod, name }) => {
    const { addedAt, addedAtMs } = addedAtAccessor.get(characterName, name, mod.path);
    const metadata = require("./metadata.cjs").readModMetadataFromDir(mod.path);
    const preview = previews.findPreviewImageFile(mod.path, previewOptions({ loader, mod }));
    return {
      name,
      displayName: metadata.displayName || name,
      originalName: name,
      enabled: mod.enabled,
      path: mod.path,
      previewUrl: preview ? imageUrl(preview) : null,
      addedAt,
      addedAtMs,
      tags: metadata.tags || [],
      notes: metadata.notes || "",
      hotkeyAliases: metadata.hotkeyAliases || {},
      sourceUrl: require("./source-links.cjs").readSourceUrl(metadata),
      appearanceSectionId: "base",
      framework: loader.id,
      loader: loader.id,
      loaderLabel: loader.label,
      ...modType(loader),
      [loader.id]: loader.service.describeMod?.(mod)
    };
  });
}
// A companion loader may validate the files beside a Mod, so manager preferences stay outside it.
function previewOptions({ loader, mod }) {
  const key = crypto.createHash("sha256").update(path.resolve(mod.path).toLowerCase()).digest("hex");
  return { stateFile: path.join(electron.app.getPath("userData"), "mod-previews", loader.id, key + ".json") };
}
// An imported Mod belongs to the first companion loader that recognises it. A `loaderId` the user picked wins:
// the current primary loader keeps the Mod, any other declared loader must take it or the import fails.
function adoptImported(gameId, characterName, directory, name, loaderId = "") {
  if (loaderId) {
    if (loaderId === current(gameId)?.id) return null;
    const loader = companions(gameId).find(item => item.id === loaderId);
    if (!loader || !loader.primary && !loader.service.installed()) throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
    const adopted = loader.primary ? loader.service.install(characterName, directory, name) : loader.service.adoptImported(characterName, directory, name);
    if (!adopted) throw Error(i18n.t("backend.imports.batch.loaderRejected", { loader: loader.label }));
    return { ...adopted, loader };
  }
  for (const loader of companions(gameId)) {
    const adopted = loader.service.adoptImported(characterName, directory, name);
    if (adopted) return { ...adopted, loader };
  }
  return null;
}
// Every other loader that is on joins the launch; one that cannot leaves none of them waiting for the game.
// `startGame` is offered until a loader reports that it started the game itself ({ gameStarted: true }).
async function prepareLaunch(gameId, startGame = null) {
  const prepared = [];
  let gameStarted = false;
  try {
    for (const loader of companions(gameId)) {
      const result = await loader.service.prepareLaunch(gameStarted || !startGame ? undefined : startGame);
      gameStarted ||= result?.gameStarted === true;
      prepared.push(loader);
    }
  } catch (error) {
    for (const loader of prepared) loader.service.cancelLaunch();
    throw error;
  }
  return { gameStarted };
}
function cancelLaunch(gameId) {
  for (const loader of companions(gameId)) loader.service.cancelLaunch();
}
// Presets record the loaders that run beside the primary one: each one's enabled Mods per character and, where its
// service offers readModState/restoreModStates, the state it keeps beside each Mod. A parked primary loader does not
// run, so it is left out. A top-level folder that is itself a Mod, by the loader's convention, is not a character.
const presetLoaders = gameId => companions(gameId).filter(loader => !loader.primary && loader.service.installed());
function presetCharacters(gameId, loader) {
  const root = loaderModsRoot(gameId, loader);
  let entries;
  try {
    entries = shelves.items(root);
  } catch {
    return [];
  }
  const { modState } = loader;
  const isMod = dir => modState.kind === "marker-file" && [modState.file, "DISABLED_" + modState.file, ...modState.disabledSuffixes.map(suffix => modState.file + suffix)].some(name => isFile(path.join(dir, name)));
  return entries.filter(entry => entry.isDirectory() && SEGMENT.test(entry.name) && !isMod(entry.root)).map(entry => entry.name);
}
function presetMods(loader, characterName) {
  try {
    return loader.service.characterMods(characterName);
  } catch {
    return [];
  }
}
function snapshotPresetLoaders(gameId) {
  const recorded = {};
  for (const loader of presetLoaders(gameId)) {
    const mods = [];
    for (const characterName of presetCharacters(gameId, loader)) {
      for (const mod of presetMods(loader, characterName)) {
        if (!mod.enabled) continue;
        const state = loader.service.readModState?.(mod);
        mods.push({ characterName, modName: mod.folder, ...(state && Object.keys(state).length ? { state } : {}) });
      }
    }
    recorded[loader.id] = { label: loader.label, mods };
  }
  return recorded;
}
// Puts each recorded loader's Mods back as recorded; a loader the preset did not record is not touched. Mods of a
// character for which `skip` holds are switched off, as the primary loader's are. Recorded state is restored only
// where the service can do so now (EFF refuses while the game runs, since it would write its own state back).
// With `disableAll` (the built-in "no Mod" preset) every such loader counts as recorded with no Mods: all of their
// Mods go off and the state beside them stays as it is.
async function applyPresetLoaders(gameId, recorded, { skip = () => false, disableAll = false } = {}) {
  const results = { enabled: 0, disabled: 0, missing: 0, errors: [], statesRestored: 0, statesSkipped: 0, skippedLoaders: [], byLoader: [] };
  if (!disableAll && (!recorded || typeof recorded !== "object")) return results;
  for (const loader of presetLoaders(gameId)) {
    const entry = disableAll ? { mods: [] } : recorded[loader.id];
    if (!entry || !Array.isArray(entry.mods)) continue;
    const disabledBefore = results.disabled;
    const wanted = new Map();
    for (const mod of entry.mods) {
      if (!mod || typeof mod.characterName !== "string" || typeof mod.modName !== "string" || skip(mod.characterName)) continue;
      wanted.set(`${mod.characterName}/${mod.modName}`, mod);
    }
    const found = new Set(), states = [];
    for (const characterName of presetCharacters(gameId, loader)) {
      for (const mod of presetMods(loader, characterName)) {
        const key = `${characterName}/${mod.folder}`, want = wanted.get(key);
        if (want) found.add(key);
        if (!!want !== mod.enabled) {
          try {
            await loader.service.setCharacterModEnabled(mod, !!want);
            results[want ? "enabled" : "disabled"] += 1;
          } catch (error) {
            results.errors.push(`${loader.label} ${key}: ${error.message}`);
          }
        }
        if (want?.state && typeof want.state === "object") states.push({ mod, state: want.state });
      }
    }
    results.missing += [...wanted.keys()].filter(key => !found.has(key)).length;
    if (results.disabled > disabledBefore) results.byLoader.push({ label: loader.label, disabled: results.disabled - disabledBefore });
    if (states.length && loader.service.restoreModStates) {
      const restored = await loader.service.restoreModStates(states);
      results.statesRestored += restored.restored;
      if (restored.skipped) {
        results.statesSkipped += restored.skipped;
        results.skippedLoaders.push(loader.label);
      }
    }
  }
  return results;
}
module.exports = {
  register,
  loaderModsRoot,
  itemFolder,
  describe,
  primaryEnabled,
  setEnabled,
  primaryFields,
  countMods,
  characterCounts,
  withCounts,
  route,
  entries,
  previewOptions,
  adoptImported,
  prepareLaunch,
  cancelLaunch,
  snapshotPresetLoaders,
  applyPresetLoaders
};
