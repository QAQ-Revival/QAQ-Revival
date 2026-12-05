"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const electron = require("electron");
const fs = require("fs");
const path = require("path");
const crypto = require("node:crypto");
const { getGameLoaders, getGameLoader } = require("../games/definitions.cjs");
const { getLoaderDataRoot } = require("../runtime/data-paths.cjs");
const previews = require("./preview-gallery.cjs");
// The Mod loaders games/definitions.cjs declares, at work: which are there and switched on, what their Mods count
// to, and the service behind every loader that does not own the game's Mod folder. A service brings
//   installed(), isEnabled(), setEnabled(enabled), characterMods(character), resolveCharacterMod(character, name, suffix),
//   setCharacterModEnabled(mod, enabled), removeCharacterMod(mod), renameCharacterMod(mod, name),
//   setCharacterModPreview(mod, png), adoptImported(character, dir, name), describeMod(mod),
//   prepareLaunch(startGame), which does nothing while it is off and may start the game itself when offered
//   (returning { gameStarted: true }), and cancelLaunch().
const services = new Map();
const serviceKey = (gameId, loaderId) => `${gameId}/${loaderId}`;
function register(gameId, loaderId, service) {
  if (!getGameLoader(gameId, loaderId)) throw Error(`Undeclared Mod loader: ${gameId}/${loaderId}`);
  services.set(serviceKey(gameId, loaderId), service);
}
// Loaders beside the primary one, with the service that runs each of them.
const companions = gameId => getGameLoaders(gameId).flatMap(loader => {
  const service = loader.primary ? null : services.get(serviceKey(gameId, loader.id));
  return service ? [{ ...loader, service }] : [];
});
const installedCompanions = gameId => companions(gameId).filter(loader => loader.service.installed());
function present(gameId) {
  const installed = new Set(installedCompanions(gameId).map(loader => loader.id));
  return getGameLoaders(gameId).filter(loader => loader.primary || installed.has(loader.id));
}
// Loaders are peers: each has a switch, and a launch loads those that are on. With a single declared loader there
// is nothing to choose between, so it has none and is always on.
const switchable = gameId => getGameLoaders(gameId).length > 1;
const gameSettings = () => require("../games/settings.cjs");
const switchedOff = gameId => {
  const ids = gameSettings().getGameById(gameId)?.disabledLoaders;
  return Array.isArray(ids) ? ids : [];
};
function primaryEnabled(gameId) {
  const primary = getGameLoaders(gameId).find(loader => loader.primary);
  return !switchable(gameId) || !primary || !switchedOff(gameId).includes(primary.id);
}
async function setEnabled(gameId, loaderId, enabled) {
  const loader = switchable(gameId) ? getGameLoader(gameId, loaderId) : null;
  if (!loader || typeof enabled !== "boolean") throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
  if (loader.primary) {
    const others = switchedOff(gameId).filter(id => id !== loaderId);
    gameSettings().updateActiveGameConfig({ disabledLoaders: enabled ? others : [...others, loaderId] }, gameId);
    return;
  }
  const service = services.get(serviceKey(gameId, loaderId));
  if (!service?.installed()) throw Error(i18n.t("backend.games.launch.loaderUnavailable"));
  await service.setEnabled(enabled);
}
// What the interface needs. One entry means there is nothing to tell apart.
const describe = gameId => present(gameId).map(loader => ({
  id: loader.id,
  label: loader.label,
  primary: !!loader.primary,
  switchable: switchable(gameId),
  enabled: loader.primary ? primaryEnabled(gameId) : services.get(serviceKey(gameId, loader.id)).isEnabled()
}));
// The loader fields of the primary loader's Mods, none while it is the only loader.
function primaryFields(gameId) {
  const loaders = present(gameId), primary = loaders.find(loader => loader.primary);
  return loaders.length > 1 && primary ? { loader: primary.id, loaderLabel: primary.label } : {};
}
const isFile = file => {
  try {
    return fs.statSync(file).isFile();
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
      if (!enabled && !modState.disabledSuffixes.some(suffix => isFile(marker + suffix))) continue;
    } else enabled = !entry.name.startsWith(modState.prefix);
    counts.modCount += 1;
    if (enabled) counts.enabledCount += 1;
  }
  return counts;
}
const modsRoot = loader => path.join(getLoaderDataRoot(loader.dataRoot), "Mods");
// A character's counts per loader and in total, from the primary loader's own.
function characterCounts(gameId, characterName, primary) {
  const own = { modCount: Number(primary?.modCount || 0), enabledCount: Number(primary?.enabledCount || 0) };
  const loaders = present(gameId);
  if (loaders.length < 2) return own;
  const byLoader = {}, total = { modCount: 0, enabledCount: 0 };
  for (const loader of loaders) {
    const counts = loader.primary ? own
      : path.basename(String(characterName || "")) === characterName ? countMods(path.join(modsRoot(loader), characterName), loader.modState)
        : { modCount: 0, enabledCount: 0 };
    byLoader[loader.id] = counts;
    total.modCount += counts.modCount;
    total.enabledCount += counts.enabledCount;
  }
  return { ...total, loaders: byLoader };
}
// The character entries of a list with the counts of all loaders, the form lists show and sort by.
const withCounts = (entries, gameId) => entries.map(entry => ({ ...entry, ...characterCounts(gameId, entry.displayName, entry) }));
const nameSuffix = loader => ` (${loader.label})`;
function primaryHas(gameId, characterPath, name) {
  const prefix = getGameLoaders(gameId).find(loader => loader.primary)?.modState.prefix || "";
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
    const preview = previews.findPreviewImageFile(mod.path, previewOptions({ loader, mod }));
    return {
      name,
      originalName: name,
      enabled: mod.enabled,
      path: mod.path,
      previewUrl: preview ? imageUrl(preview) : null,
      addedAt,
      addedAtMs,
      tags: [],
      notes: "",
      hotkeyAliases: {},
      appearanceSectionId: "base",
      framework: loader.id,
      loader: loader.id,
      loaderLabel: loader.label,
      [loader.id]: loader.service.describeMod?.(mod)
    };
  });
}
// A companion loader may validate the files beside a Mod, so manager preferences stay outside it.
function previewOptions({ loader, mod }) {
  const key = crypto.createHash("sha256").update(path.resolve(mod.path).toLowerCase()).digest("hex");
  return { stateFile: path.join(electron.app.getPath("userData"), "mod-previews", loader.id, key + ".json") };
}
function movePreviewSelection({ loader, mod }, to) {
  const source = previewOptions({ loader, mod }).stateFile;
  if (fs.existsSync(source)) fs.renameSync(source, previewOptions({ loader, mod: { path: to } }).stateFile);
}
// Companion Mods keep their preview as a PNG, whatever picture it comes from.
function pngBytes(bytes) {
  const image = electron.nativeImage.createFromBuffer(bytes);
  if (image.isEmpty()) throw Error("Unsupported image");
  return image.toPNG();
}
// An imported Mod belongs to the first companion loader that recognises it.
function adoptImported(gameId, characterName, directory, name) {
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
module.exports = {
  register,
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
  movePreviewSelection,
  pngBytes,
  adoptImported,
  prepareLaunch,
  cancelLaunch
};
