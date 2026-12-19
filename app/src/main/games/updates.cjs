"use strict";

const path = require("node:path");
const crypto = require("node:crypto");
const { readJsonFileSync, writeJsonFileSync } = require("../core/json-store.cjs");
const { localClient, checkClient } = require("./update-versions.cjs");
const INTERVAL = 60 * 60 * 1000;
const REGIONS = new Set(["auto", "cn", "global", "bilibili"]);

function createGameUpdates({ userData, getGame, checkMi, readMi, supportsMi, extraSources = () => ({}), fetch: fetchImpl = globalThis.fetch, now = Date.now, onChange = () => {} }) {
  const file = path.join(userData, "game-updates.json");
  let saved = { games: {} }, storageError = false;
  const running = new Map();
  try {
    const data = readJsonFileSync(file);
    if (!data?.games || typeof data.games !== "object" || Array.isArray(data.games)) throw Error("Invalid game update preferences");
    saved = data;
  } catch (error) { storageError = error.code !== "ENOENT"; }
  function context(gameId) {
    const game = getGame(gameId);
    if (!game || game.id !== gameId) throw Error("Unknown game");
    const record = Object.hasOwn(saved.games, gameId) ? saved.games[gameId] : {};
    const region = REGIONS.has(record.region) ? record.region : "auto";
    const local = localClient(game, region);
    // Keep the old zero in the fingerprint for existing profiles. Toggling the timer does not change the installation.
    const fingerprint = crypto.createHash("sha256").update(JSON.stringify([game.gamePath, game.modLoaderPath, game.officialLauncherPath, region, local, 0])).digest("hex");
    return { game, record, region, local, fingerprint };
  }
  function state(gameId) {
    const { record, region, local, fingerprint } = context(gameId);
    const valid = record.fingerprint === fingerprint;
    return { success: true, gameId, enabled: record.enabled !== false, region, checking: running.has(gameId), storageError,
      lastCheckedAt: valid ? record.lastCheckedAt || 0 : 0,
      client: valid && record.client ? record.client : { ...local, state: local.state === "unknown" ? "unchecked" : local.state, latest: "", updateAvailable: false },
      components: valid ? record.components || [] : [], miError: valid ? record.miError || "" : "",
      failedSources: valid ? record.failedSources || [] : [] };
  }
  function persist(gameId, record) {
    if (storageError) throw Error("Game update settings could not be read");
    const next = { ...saved, games: { ...saved.games, [gameId]: record } };
    writeJsonFileSync(file, next);
    saved = next;
  }
  function configure({ gameId, enabled, region }) {
    const { record } = context(gameId);
    if (typeof enabled !== "boolean" || !REGIONS.has(region)) throw Error("Invalid game update preferences");
    const changed = region !== (record.region || "auto");
    persist(gameId, { ...record, enabled, region, ...(changed && { fingerprint: "", lastAttemptAt: 0 }) });
    onChange(state(gameId));
    return state(gameId);
  }
  // A local change to the MI moves what is installed, not what the last check found upstream:
  // the found versions stay, and the installed ones are read again without asking anyone.
  async function refreshMi(gameId) {
    if (!getGame(gameId)) return;
    const { record, fingerprint } = context(gameId);
    const snapshots = {};
    if (!storageError && record.fingerprint === fingerprint && supportsMi(gameId)) {
      const mi = await Promise.resolve().then(() => readMi(gameId)).catch(() => null);
      const latest = context(gameId);
      if (mi && mi.success !== false && !mi.busy && Array.isArray(mi.components) && latest.record.fingerprint === fingerprint && latest.fingerprint === fingerprint) {
        const components = mergeInstalled(latest.record.components, mi.components);
        snapshots.mi = { ...mi, components };
        try { persist(gameId, { ...latest.record, components }); } catch { /* the next check writes it */ }
      }
    }
    onChange({ ...state(gameId), snapshots });
  }
  async function check({ gameId, manual = false }) {
    if (running.has(gameId)) {
      const fingerprint = context(gameId).fingerprint;
      await running.get(gameId);
      const latest = context(gameId);
      if (latest.fingerprint === fingerprint && latest.record.fingerprint !== fingerprint && (manual || latest.record.enabled !== false)) return check({ gameId, manual });
      return state(gameId);
    }
    const { game, record, local, fingerprint } = context(gameId);
    if (storageError || (!manual && record.enabled === false)) return state(gameId);
    const age = now() - (record.lastAttemptAt || 0);
    if (!manual && record.fingerprint === fingerprint && age >= 0 && age < INTERVAL) return state(gameId);
    // Each service keeps its own verified release catalog. Publish their live views with
    // the completed check, without writing paths or machine diagnostics into the preferences.
    const snapshots = {};
    const task = Promise.resolve().then(async () => {
      const sources = Object.entries(extraSources(gameId));
      const [client, mi, ...others] = await Promise.allSettled([
        checkClient(game, local, fetchImpl),
        supportsMi(gameId) ? Promise.resolve().then(() => checkMi(gameId, manual)) : null,
        ...sources.map(([, source]) => Promise.resolve().then(() => source.checkUpdates({ force: manual }))),
      ]);
      const latest = context(gameId);
      if (latest.fingerprint !== fingerprint) return;
      const miState = mi.status === "fulfilled" ? mi.value : null;
      const failedSources = [];
      others.forEach((result, index) => {
        const [key] = sources[index];
        if (result.status === "fulfilled" && result.value?.success) snapshots[key] = result.value;
        else failedSources.push(key);
      });
      if (miState?.success && !miState.busy) snapshots.mi = miState;
      const previous = latest.record.fingerprint === fingerprint ? latest.record.components : [];
      persist(gameId, { ...latest.record, fingerprint, lastAttemptAt: now(), lastCheckedAt: now(),
        client: client.status === "fulfilled" ? client.value : { ...local, state: "error", error: "connection", updateAvailable: false },
        components: snapshots.mi?.components || previous || [], failedSources,
        miError: mi.status === "rejected" || miState?.success === false || miState?.busy || miState?.workerError ? "checkFailed" : "" });
    });
    running.set(gameId, task);
    onChange(state(gameId));
    try { await task; }
    finally { running.delete(gameId); onChange({ ...state(gameId), snapshots }); }
    return state(gameId);
  }
  return { state, check, configure, refreshMi };
}

// A disk read can be partial, or finish with empty upstream fields after a check.
// Keep the checked rows and only replace the installed side on the rows that were read.
function mergeInstalled(previous = [], local) {
  const { compareVersions } = require("./update-versions.cjs");
  const rows = new Map(previous.map(item => [item.id, item]));
  for (const item of local) {
    const checked = rows.get(item.id);
    if (checked?.latest) {
      rows.set(item.id, { ...checked, ...item, latest: checked.latest, ...(checked.error && { error: checked.error }),
        updateAvailable: checked.installed === item.installed ? checked.updateAvailable
          : !!item.installed && compareVersions(checked.latest, item.installed) > 0 });
    } else rows.set(item.id, item);
  }
  return [...rows.values()];
}

function extraSources(gameId) {
  if (gameId === "endfield") {
    const { efmiVulkanService, effService, hdrService, efmrService } = require("./endfield/service.cjs");
    return { efmr: efmrService, vulkan: efmiVulkanService, eff: effService, hdr: hdrService };
  }
  if (gameId === "wuthering-waves") return { dx12: require("./wuwa/service.cjs").wuwaDx12Service };
  return {};
}

let service;
function registerIpc() {
  const electron = require("electron"), settings = require("./settings.cjs"), xxmi = require("../install/xxmi.cjs");
  const { IMPORTERS } = require("../runtime/data-paths.cjs");
  service = createGameUpdates({ userData: electron.app.getPath("userData"), getGame: id => settings.getGameById(id),
    checkMi: (id, manual) => xxmi.status(id, "check", { force: manual }), readMi: id => xxmi.status(id),
    supportsMi: id => Object.hasOwn(IMPORTERS, id), extraSources,
    onChange: value => {
      for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send("game-updates:changed", value);
    } });
  for (const [channel, action] of [["state", id => service.state(id)], ["check", payload => service.check(payload)], ["configure", payload => service.configure(payload)]]) {
    electron.ipcMain.handle("game-updates:" + channel, async (_, payload) => {
      try { return await action(payload); }
      catch { return { success: false, error: require("../../shared/i18n/core.cjs").t("games.updates.failed") }; }
    });
  }
}
// The component versions the last check saved for this game, if they still describe it.
function checkedComponents(gameId) {
  try { return service?.state(gameId).components || []; }
  catch { return []; }
}
module.exports = { createGameUpdates, registerIpc, checkedComponents, mergeInstalled, refreshMi: async gameId => service?.refreshMi(gameId) };
