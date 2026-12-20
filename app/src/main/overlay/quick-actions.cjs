"use strict";

// Overlay quick actions, both temporary: pause every Mod of the game, and put one character back in its original
// look. Neither changes a preset.
//
// EFMR hides all Mods itself; that state lives only in the game process and a reload or a new game shows them again.
// The manager asks it through its control pipe, which also reports the real state, and presses its mods_key only
// when the pipe cannot be reached (an older runtime). Otherwise the enabled Mods are disabled through the
// regular Mod switch, after the list of them is written here, and a restore enables exactly those again. A list
// still here when the manager starts (it quit or crashed while paused) is restored then; what cannot be restored
// stays listed and the overlay says so.
//
// Disabling a Mod must not cost its saved choices. EFMR keeps the values of disabled Mods in efmr-user.ini, and
// Arknights and Neverness pak Mods keep none in a loader file. 3DMigoto drops the variables of unloaded Mods on its
// next save, so there the manager's state saving (persist bridge) has to be on to bring them back.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../shared/i18n/core.cjs");
const definitions = require("../games/definitions.cjs");
const { ControlError, preferChannel } = require("../games/endfield/efmr-control.cjs");

const VERSION = 1;
const ALL = "all";

// What a pause does for the game's current loader.
function pauseRoute({ loaderId, modsKey, keepsState }) {
  if (loaderId === "efmr") {
    if (!modsKey) return { kind: "keyUnknown" };
    if (modsKey === "off") return { kind: "keyOff" };
    return { kind: "key", key: modsKey.toUpperCase() };
  }
  return { kind: keepsState ? "files" : "needsPersist" };
}

// The Mods each pause turned off, per game: { all: Entry, characters: { [name]: Entry } }, with
// Entry = { since, primaryLoader?, mods: [{ characterName, modName, loader? }], interrupted? }.
// Old entries deliberately have no owner until the player confirms one.
function createSnapshotStore(file) {
  function read() {
    let data;
    try {
      data = JSON.parse(fs.readFileSync(file, "utf8"));
    } catch (error) {
      if (error.code === "ENOENT") return { version: VERSION, games: {} };
      throw error;
    }
    if (data?.version !== VERSION || !data.games || typeof data.games !== "object") throw Error("Unsupported quick restore file: " + file);
    return data;
  }
  function write(data) {
    for (const [gameId, game] of Object.entries(data.games)) {
      if (game.characters && !Object.keys(game.characters).length) delete game.characters;
      if (!game.all && !game.characters) delete data.games[gameId];
    }
    if (!Object.keys(data.games).length) {
      fs.rmSync(file, { force: true });
      return;
    }
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const temporary = file + "." + crypto.randomUUID() + ".tmp";
    try {
      fs.writeFileSync(temporary, JSON.stringify(data, null, 2), { flag: "wx", flush: true });
      fs.renameSync(temporary, file);
    } finally {
      fs.rmSync(temporary, { force: true });
    }
  }
  const game = gameId => read().games[gameId] || {};
  function entry(gameId, slot) {
    const record = game(gameId);
    return (slot === ALL ? record.all : record.characters?.[slot]) || null;
  }
  // A null value removes the entry.
  function set(gameId, slot, value) {
    const data = read();
    const record = data.games[gameId] ||= {};
    if (slot === ALL) {
      if (value) record.all = value;
      else delete record.all;
    } else {
      record.characters ||= {};
      if (value) record.characters[slot] = value;
      else delete record.characters[slot];
    }
    write(data);
  }
  const games = () => Object.keys(read().games);
  return { game, entry, set, games };
}

// inspect(gameId) -> { loaderId, modsKey, keepsState, running }
// enabledMods(gameId, characterName | null) -> [{ characterName, modName }]
// setMods(gameId, mods, enable) -> { done, missing, failed: [{ ...mod, error }] }, without a game reload
// reload(gameId) reloads the game's Mods and pressKey(key) sends a key to the game.
// control(gameId) is the EFMR control (games/endfield/efmr-control.cjs) when that is the game's loader, else null;
// effControl(gameId) that of EFF (eff-control.cjs) when it runs beside it. One pause hides and shows both.
function createQuickActions({ store, inspect, enabledMods, setMods, reload, pressKey, control = () => null, effControl = () => null,
  confirmLegacy = async () => false, now = () => new Date() }) {
  let queue = Promise.resolve();
  const serial = action => {
    const result = queue.then(action);
    queue = result.catch(() => {});
    return result;
  };
  const multiple = gameId => definitions.primaryLoaders(gameId).length > 1;
  const ownerNow = gameId => multiple(gameId) ? inspect(gameId).loaderId : null;
  const changed = () => ({ success: false, code: "loaderChanged", error: i18n.t("mods.presets.changedLoader") });

  // EFF's live state: null when it is not in this game. An EFF without a pipe throws, and the pause then goes by the
  // key, which EFF obeys too.
  async function effState(gameId) {
    const eff = effControl(gameId);
    if (!eff) return null;
    try {
      return { control: eff, status: await eff.status() };
    } catch (error) {
      if (error instanceof ControlError && error.code === "notRunning") return null;
      throw error;
    }
  }

  async function status(gameId) {
    const record = store.game(gameId);
    const info = inspect(gameId);
    const route = pauseRoute(info);
    const characters = Object.keys(record.characters || {});
    const entries = [record.all, ...characters.map(name => record.characters[name])].filter(Boolean);
    // Keep the restore action visible when a different primary is active. Clicking it explains how to recover.
    const channel = record.all ? null : control(gameId);
    let live = null;
    if (channel) {
      try {
        const eff = await effState(gameId);
        live = await channel.status();
        if (eff) live = { ...live, hidden: live.hidden === true && eff.status.hidden === true };
      } catch (error) {
        // Without an answer the button falls back to the key and shows no state.
        if (!(error instanceof ControlError)) throw error;
      }
    }
    return {
      success: true,
      gameId,
      allMode: live ? "channel" : !record.all && route.kind === "key" ? "key" : "files",
      key: route.key || null,
      paused: live ? live.hidden === true : !!record.all,
      pausedCount: record.all?.mods.length || 0,
      characters,
      interrupted: entries.filter(entry => entry.interrupted || (multiple(gameId) && entry.primaryLoader !== info.loaderId))
        .reduce((count, entry) => count + entry.mods.length, 0),
      // The overlay offers the Mods' own controls through EFMR and EFF.
      controls: info.loaderId === "efmr" || !!effControl(gameId)
    };
  }

  function pauseByKey(info) {
    const route = pauseRoute(info);
    if (route.kind !== "key") return { success: false, code: route.kind };
    if (!info.running) return { success: false, code: "notRunning" };
    return pressKey(route.key).then(() => ({ success: true, mode: "key", key: route.key }));
  }

  async function pause(gameId, slot) {
    const owner = ownerNow(gameId);
    const mods = await enabledMods(gameId, slot === ALL ? null : slot);
    if (ownerNow(gameId) !== owner) return changed();
    if (!mods.length) return { success: false, code: "nothing" };
    // Recorded before any switch moves, so an interrupted pause can still be undone.
    const entry = { since: now().toISOString(), ...(owner ? { primaryLoader: owner } : {}), mods };
    store.set(gameId, slot, entry);
    const result = await setMods(gameId, mods, false, owner);
    const failed = new Set(result.failed.map(key));
    const paused = mods.filter(mod => !failed.has(key(mod)));
    if (!paused.length) {
      store.set(gameId, slot, null);
      return { success: false, code: "failed", error: result.failed[0]?.error || "" };
    }
    if (paused.length !== mods.length) store.set(gameId, slot, { ...entry, mods: paused });
    if (ownerNow(gameId) !== owner) return changed();
    await reload(gameId);
    return { success: true, mode: "files", paused: true, count: paused.length, failed: result.failed.length };
  }

  async function restore(gameId, slot, { sendReload = true } = {}) {
    let entry = store.entry(gameId, slot);
    const owner = ownerNow(gameId);
    if (multiple(gameId)) {
      const current = definitions.getGameLoader(gameId, owner);
      if (!current?.primary) return changed();
      if (entry.primaryLoader == null) {
        // Never guess during start-up, even when just one library happens to contain the names today.
        if (!sendReload || !await confirmLegacy(current.label, entry.mods))
          return { success: false, code: "unbound", error: i18n.t("mods.presets.quickUnbound") };
        if (ownerNow(gameId) !== owner) return changed();
        entry = { ...entry, primaryLoader: owner };
        store.set(gameId, slot, entry);
      } else if (entry.primaryLoader !== owner) {
        const original = definitions.getGameLoader(gameId, entry.primaryLoader);
        return { success: false, code: "wrongLoader", error: i18n.t("mods.presets.quickWrongLoader", {
          owner: original?.label || entry.primaryLoader, current: current.label
        }) };
      }
    }
    const result = await setMods(gameId, entry.mods, true, owner);
    const failed = new Set(result.failed.map(key));
    const left = entry.mods.filter(mod => failed.has(key(mod)));
    store.set(gameId, slot, left.length ? { ...entry, mods: left, ...(sendReload ? {} : { interrupted: true }) } : null);
    if (ownerNow(gameId) !== owner) return changed();
    if (sendReload && result.done.length) await reload(gameId);
    if (left.length) return { success: false, code: "partial", count: left.length, restored: result.done.length, error: result.failed[0].error };
    return { success: true, mode: "files", paused: false, restored: result.done.length, missing: result.missing.length };
  }

  const toggleAll = gameId => serial(async () => {
    if (store.entry(gameId, ALL)) return restore(gameId, ALL);
    const info = inspect(gameId);
    const channel = control(gameId);
    if (channel) {
      return preferChannel(async () => {
        const eff = await effState(gameId);
        const current = await channel.status();
        const hide = !(current.hidden === true && (!eff || eff.status.hidden === true));
        const result = await channel.setHidden(hide);
        if (eff) await eff.control.setHidden(hide);
        return { success: true, mode: "channel", paused: result.hidden === true };
      }, error => error.code === "notRunning" ? { success: false, code: "notRunning" } : pauseByKey(info));
    }
    const route = pauseRoute(info);
    if (route.kind === "key") return pauseByKey(info);
    if (route.kind !== "files") return { success: false, code: route.kind };
    return pause(gameId, ALL);
  });

  const toggleCharacter = (gameId, characterName) => serial(async () => {
    if (!characterName || characterName === ALL) return { success: false, code: "failed" };
    if (store.entry(gameId, characterName)) return restore(gameId, characterName);
    if (!inspect(gameId).keepsState) return { success: false, code: "needsPersist" };
    return pause(gameId, characterName);
  });

  // At manager start: the game is not reloaded, it reads its Mods when it starts.
  const restorePending = () => serial(async () => {
    const results = [];
    for (const gameId of store.games()) {
      const record = store.game(gameId);
      for (const slot of [...(record.all ? [ALL] : []), ...Object.keys(record.characters || {})]) {
        try {
          results.push({ gameId, slot, ...await restore(gameId, slot, { sendReload: false }) });
        } catch (error) {
          results.push({ gameId, slot, success: false, error: error.message });
        }
      }
    }
    return results;
  });

  return { status, toggleAll, toggleCharacter, restorePending };
}
const key = mod => JSON.stringify([mod.characterName, mod.modName, mod.loader]);

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

// The game only takes EFMR keys while its window is in front, and 3DMigoto only while the overlay's background keys
// option is on, so the overlay gives up the foreground before a key goes out.
async function handFocusToGame() {
  const overlay = require("./window.cjs");
  const side = overlay.overlaySideWindow;
  if (side && !side.isDestroyed() && side.isVisible()) overlay.hideSideWindow(false);
  const window = overlay.overlayWindow;
  if (!window || window.isDestroyed() || !window.isFocused()) return;
  window.blur();
  await sleep(150);
}

function productionDependencies() {
  const efmrControl = require("../games/endfield/efmr-control.cjs");
  const settings = require("../games/settings.cjs");
  const directories = require("../characters/directories.cjs");
  const hidden = require("../characters/hidden.cjs");
  const loaders = require("../mods/loaders.cjs");
  const neverness = require("../games/neverness/loader.cjs");
  const persistTracking = require("../persist/tracking.cjs");
  const { getLoaderDataRoot } = require("../runtime/data-paths.cjs");

  function inspect(gameId) {
    const loader = definitions.currentPrimaryLoader(settings.getGameById(gameId) || { id: gameId });
    let modsKey = null, running = false;
    if (loader?.id === "efmr") {
      const root = getLoaderDataRoot(loader.dataRoot);
      const options = require("../games/endfield/native-settings.cjs").savedShortcuts(root);
      modsKey = options.readOnly ? null : options.mods_key;
      running = !!efmrControl.gameProcessId(root);
    }
    const keepsState = loader?.id === "efmr" || gameId === "arknights" || neverness.isNevernessDx12Mode(gameId) ||
      persistTracking.isPersistBridgeEnabled(gameId);
    return { loaderId: loader?.id || null, modsKey, keepsState, running };
  }

  function characterMods(gameId, characterName, entry) {
    if (neverness.isNevernessDx12Mode(gameId)) {
      const listed = require("../games/neverness/paks.cjs").getNevernessDx12Mods(characterName);
      return (listed?.mods || []).filter(mod => mod.enabled).map(mod => ({ modName: mod.name }));
    }
    const root = entry?.characterRootPath || directories.resolveCharacterPath(characterName, gameId);
    let folders = [];
    try {
      folders = fs.readdirSync(root, { withFileTypes: true }).filter(dirent => dirent.isDirectory()).map(dirent => dirent.name);
    } catch { /* No folder of the current loader for this character. */ }
    const current = definitions.currentPrimaryLoader(settings.getGameById(gameId) || { id: gameId })?.id;
    const scoped = definitions.primaryLoaders(gameId).length > 1;
    const own = folders.filter(name => !name.startsWith("DISABLED_"))
      .map(modName => scoped ? { modName, loader: current } : { modName });
    // The Mods page also lists the parked primary's library. It contributes nothing to the current look.
    const counts = loaders.characterCounts(gameId, characterName, entry || { modCount: 0, enabledCount: 0 });
    const others = Object.entries(counts.loaders || {}).some(([id, count]) => id !== current && count.enabledCount > 0)
      ? loaders.entries({
        gameId,
        characterName,
        primaryCharacterPath: root,
        taken: folders.map(name => name.replace(/^DISABLED_/, "")),
        addedAtAccessor: { get: () => ({}) },
        imageUrl: () => null
      }).filter(mod => mod.enabled && !definitions.getGameLoader(gameId, mod.loader)?.primary)
        .map(mod => scoped ? { modName: mod.name, loader: mod.loader } : { modName: mod.name })
      : [];
    return [...own, ...others];
  }

  async function enabledMods(gameId, characterName) {
    const entries = characterName
      ? [{ displayName: characterName, entry: directories.resolveCharacterEntry(characterName, gameId) }]
      : directories.listCharacterDirectories(settings.getModsPath(gameId), gameId)
        // A hidden character's Mods cannot be enabled again, so they are left as they are.
        .filter(entry => !hidden.isCharacterHidden(entry.displayName, gameId))
        .map(entry => ({ displayName: entry.displayName, entry }));
    return entries.flatMap(({ displayName, entry }) =>
      characterMods(gameId, displayName, entry).map(mod => ({ characterName: displayName, ...mod })));
  }

  async function setMods(gameId, mods, enable, owner) {
    const ipcMods = require("../ipc/mods.cjs");
    const batch = {}, pending = [], done = [], missing = [], failed = [];
    let companionChanged = false;
    for (const mod of mods) {
      if (owner && definitions.currentPrimaryLoader(settings.getGameById(gameId) || { id: gameId })?.id !== owner)
        throw Error(i18n.t("mods.presets.changedLoader"));
      try {
        const root = directories.resolveCharacterPath(mod.characterName, gameId);
        const companion = loaders.route(gameId, mod.characterName, mod.modName, root);
        if (companion?.loader.primary || (mod.loader && mod.loader !== (companion?.loader.id || owner)))
          throw Error(i18n.t("mods.presets.quickMoved"));
        if (companion) {
          if (companion.mod.enabled !== enable) {
            companion.service.setCharacterModEnabled(companion.mod, enable);
            companionChanged = true;
          }
          done.push(mod);
          continue;
        }
        if (!neverness.isNevernessDx12Mode(gameId) &&
            (!root || ![mod.modName, "DISABLED_" + mod.modName].some(name => fs.existsSync(path.join(root, name))))) {
          missing.push(mod);
          continue;
        }
        // Arknights reloads inside its batch commit; every other game gets one reload from the caller.
        pending.push({ mod, result: await ipcMods.applyModToggle({ characterName: mod.characterName, modName: mod.modName, enable, gameId, autoReload: gameId === "arknights", batch }) });
      } catch (error) {
        failed.push({ ...mod, error: error.message });
      }
    }
    await ipcMods.commitModToggleBatch(batch);
    // Arknights fills its results in during the commit.
    for (const { mod, result } of pending) {
      if (result?.success) done.push(mod);
      else failed.push({ ...mod, error: result?.error || "" });
    }
    if (companionChanged) require("../desktop/notifications.cjs").notifyAllModWindowsChanged("__all__", { gameId, reason: "quick-restore" });
    return { done, missing, failed };
  }

  async function reload(gameId) {
    if (gameId === "arknights") return;
    await require("./helper.cjs").triggerOverlayReload({ gameId, beforeKeys: handFocusToGame });
  }

  async function pressKey(key) {
    const { helperToken } = require("../games/endfield/native-settings.cjs");
    if (key === "NUMPAD_ENTER") throw Error(require("../../shared/i18n/core.cjs").t("settings.efmrKeys.manualEnter"));
    await handFocusToGame();
    await require("./helper.cjs").applyOverlayHotkey([helperToken(key.toLowerCase())]);
  }

  async function confirmLegacy(loader, mods) {
    const { response } = await require("electron").dialog.showMessageBox({
      type: "warning",
      message: i18n.t("mods.presets.quickConfirm", { loader, count: mods.length }),
      detail: mods.slice(0, 8).map(mod => mod.characterName + " / " + mod.modName).join("\n") + (mods.length > 8 ? "\n…" : ""),
      buttons: [i18n.t("common.actions.cancel"), i18n.t("mods.presets.quickRestore", { loader })],
      defaultId: 0, cancelId: 0
    });
    return response === 1;
  }
  return { inspect, enabledMods, setMods, reload, pressKey, confirmLegacy, control: efmrControl.controlFor, effControl: require("../games/endfield/eff-control.cjs").effControlFor };
}

let controller;
function shared() {
  if (controller) return controller;
  const electron = require("electron");
  controller = createQuickActions({
    store: createSnapshotStore(path.join(electron.app.getPath("userData"), "overlay-quick-restore.json")),
    ...productionDependencies()
  });
  return controller;
}

function registerIpc() {
  const electron = require("electron");
  const settings = require("../games/settings.cjs");
  const handle = (channel, action) => electron.ipcMain.handle(channel, async (_, ...args) => {
    try {
      return await action(...args);
    } catch (error) {
      return { success: false, code: "failed", error: error.message };
    }
  });
  handle("overlay-quick-status", () => shared().status(settings.getActiveGameScopeId()));
  handle("overlay-quick-toggle-all", () => shared().toggleAll(settings.getActiveGameScopeId()));
  handle("overlay-quick-toggle-character", characterName => {
    const gameId = settings.getActiveGameScopeId();
    const name = require("../characters/skins.cjs").assertSafeAppearancePathSegment(characterName, require("../../shared/i18n/core.cjs").t("backend.validation.characterName"));
    return shared().toggleCharacter(gameId, require("../characters/directories.cjs").resolveCharacterEntry(name, gameId)?.displayName || name);
  });
  electron.app.whenReady().then(() => shared().restorePending()).then(results => {
    for (const result of results.filter(item => !item.success)) {
      require("../core/logger.cjs").logger.warn(`Quick restore left Mods disabled (${result.gameId}/${result.slot}):`, result.error || "");
    }
  }, error => require("../core/logger.cjs").logger.warn("Quick restore failed:", error.message));
}

module.exports = { pauseRoute, createSnapshotStore, createQuickActions, registerIpc };
