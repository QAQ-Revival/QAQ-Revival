"use strict";

const path = require("node:path");
const fs = require("node:fs");
const { Worker } = require("node:worker_threads");
const i18n = require("../../shared/i18n/core.cjs");
const store = require("../mods/store.cjs");
const { sql } = store;
const runtime = require("./runtime.cjs");
const history = require("./history.cjs");
const shelves = require("../characters/shelves.cjs");

function createPersistManager(api) {
  const queue = new Map();
  const overviews = new Map();
  const enabled = id => api.getConfig().persistBridgeByGame?.[id]?.enabled === true;
  function context(gameId) {
    const { id, name } = api.getGame(gameId);
    const mods = api.getModsPath(id) || "";
    const root = mods && path.dirname(mods);
    const scope = id + "|" + (mods && store.location(mods));
    const legacyScopes = ["game:" + id];
    if (mods) legacyScopes.push("root:" + root.toLowerCase(), "mods:" + mods.toLowerCase());
    if (id === "endfield") legacyScopes.push("__default__");
    return { scope, game: { id, name }, mods, root, legacyScopes, profile: api.userData };
  }
  function serial(ctx, action) {
    const previous = queue.get(ctx.scope) || Promise.resolve();
    const result = previous.catch(() => {}).then(action).finally(() => {
      if (queue.get(ctx.scope) === result) queue.delete(ctx.scope);
    });
    queue.set(ctx.scope, result);
    return result;
  }
  async function ensure(ctx, { dirs = [], refresh = false, sync = enabled(ctx.game.id) } = {}) {
    const seen = store.get(ctx.scope, "imported");
    if (seen && !dirs.length && !refresh && !sql("SELECT 1 FROM history WHERE scope=? AND status IN ('removing','restoring')").get(ctx.scope)) {
      if (!sync || runtime.runtimeFiles(ctx).every(({ layer, file }) =>
        store.get(ctx.scope, "file:" + layer) === file + "|" + runtime.version(file))) return;
    }
    // Cold imports and changed multi-megabyte user files must not block Electron.
    await new Promise((resolve, reject) => {
      const worker = new Worker(path.join(__dirname, "worker.cjs"), {
        workerData: { ctx, dataRoot: path.dirname(store.directory()), dirs, refresh, enabled: sync }
      });
      worker.once("error", reject);
      worker.once("exit", code => code ? reject(Error("State import failed (" + code + ")")) : resolve());
    });
  }
  function binding(ctx, row, folders) {
    if (row.kind === "legacy") {
      const [name, ...parts] = row.name.split("/");
      const characterName = api.characterName(ctx.game.id, name);
      const modName = parts.join("/");
      return { characterName, modName, iniPath: i18n.t("backend.persistManager.legacyState"),
        modExists: !!api.resolveMod(ctx.game.id, characterName, modName)?.modPath, active: false };
    }
    if (!row.source) return { iniPath: path.basename(row.name), active: false, modExists: false };
    const parts = row.source.split("/");
    const depth = shelves.modDepth(ctx.mods, parts);
    const folder = parts[depth - 1].replace(/^DISABLED_/i, "");
    const parent = path.join(ctx.mods, ...parts.slice(0, depth - 1));
    const key = path.join(parent, folder);
    if (!folders.has(key)) {
      const active = fs.existsSync(key);
      folders.set(key, { ...api.describeSource(ctx.game.id, ctx.mods, path.join(ctx.mods, row.source)),
        modExists: active || fs.existsSync(path.join(parent, "DISABLED_" + folder)), active });
    }
    const info = folders.get(key);
    return { ...info, iniPath: parts.slice(depth).join("/") };
  }
  function read(ctx, { metadataOnly, ids, characterName, modName, modDir } = {}) {
    const selected = ids && new Set(ids);
    const fields = metadataOnly ? "" : ",s.defaults";
    const owner = modDir ? store.owner(modDir) : null;
    const columns = `s.id,s.kind,s.name,s.ns,s.modified${fields}`;
    const rows = owner ? sql(`SELECT ${columns},min(b.source) source
      FROM bindings b JOIN states s ON s.scope=b.scope AND s.id=b.id
      WHERE b.scope=? AND b.owner=? AND s.removed=0 GROUP BY b.id
      UNION ALL SELECT ${columns},NULL FROM states s WHERE s.scope=? AND s.kind='legacy' AND s.removed=0`)
      .all(ctx.scope, owner, ctx.scope)
      : sql(`SELECT ${columns},min(b.source) source
        FROM states s LEFT JOIN bindings b INDEXED BY by_source ON b.scope=s.scope AND b.id=s.id
        WHERE s.scope=? AND s.removed=0 GROUP BY s.id`).all(ctx.scope);
    const folders = new Map(), entries = [];
    for (const row of rows) {
      if (selected && !selected.has(row.id)) continue;
      const details = binding(ctx, row, folders);
      if (characterName && characterName !== details.characterName || modName && modName !== details.modName) continue;
      let variables = [];
      if (!metadataOnly) {
        const defaults = JSON.parse(row.defaults);
        if (row.kind === "legacy") {
          variables = (defaults.files || []).flatMap(file => Object.entries(file.variables || {}).map(([name, value]) => ({
            name: (file.relativeIniPath || "") + " / " + name, value: String(value)
          })));
        } else {
          const layers = {};
          for (const layer of sql("SELECT * FROM layers WHERE scope=? AND ns=?").all(ctx.scope, row.ns)) {
            layers[layer.layer] = JSON.parse(layer.content);
            row.modified = Math.max(row.modified, layer.modified);
          }
          variables = Object.entries(defaults).map(([name, initial]) => {
            const base = layers.shared?.[name] ?? layers.dormant?.[name] ?? initial;
            const native = layers.native?.[name];
            return { name, value: String(native ?? base), ...(native != null ? { shared: String(base) } : {}) };
          });
        }
      }
      entries.push({ id: row.id, kind: row.kind, name: path.basename(row.name), namespace: row.ns,
        title: row.source || row.name, ...details, variables, modifiedAt: row.modified || null });
    }
    return entries.sort((a,b) => a.title.localeCompare(b.title, "zh-CN"));
  }
  function overview(ctx, options) {
    if (!options.metadataOnly || options.characterName || options.ids) return read(ctx, options);
    const previous = overviews.get(ctx.scope);
    const revision = sql("PRAGMA data_version").get().data_version + "/" + sql("SELECT total_changes() n").get().n;
    if (!options.refresh && previous?.revision === revision && Date.now() - previous.time < 30000) return previous.entries;
    const entries = read(ctx, options);
    overviews.set(ctx.scope, { revision, entries, time: Date.now() });
    return entries;
  }
  async function list(gameId, options = {}) {
    const ctx = context(gameId);
    return serial(ctx, async () => {
      await ensure(ctx, options);
      return { success: true, game: { ...ctx.game, enabled: enabled(ctx.game.id), configured: !!ctx.mods },
        entries: overview(ctx, options), backups: history.list(ctx),
        archived: sql("SELECT count(*) n FROM archive WHERE owner=? OR owner='profile'").get(ctx.scope).n,
        conflicts: sql("SELECT count(*) n FROM preferences WHERE owner=? AND field LIKE 'conflict:%'").get(ctx.scope).n };
    });
  }
  async function mod(gameId, characterName, modName, refresh = false) {
    const resolved = api.resolveMod(gameId, characterName, modName);
    const modDir = resolved?.modPath;
    const result = await list(gameId, { characterName, modName, modDir, dirs: refresh && modDir ? [modDir] : [] });
    return { ...result, characterName, modName, modExists: !!modDir };
  }
  function listGames() {
    return api.getConfig().games.filter(g => !g.hidden).map(g => {
      const ctx = context(g.id);
      const imported = fs.existsSync(path.join(store.directory(), "mods.sqlite")) && store.get(ctx.scope, "imported");
      const count = imported ? sql("SELECT count(*) n FROM states WHERE scope=? AND removed=0").get(ctx.scope).n : null;
      return { ...ctx.game, enabled: enabled(g.id), count, configured: !!ctx.mods };
    });
  }
  function prepare(gameId, { dirs, publish = true } = {}) {
    const ctx = context(gameId);
    if (!ctx.root || !fs.existsSync(ctx.mods)) return;
    overviews.delete(ctx.scope);
    if (!enabled(ctx.game.id) && !store.get(ctx.scope, "imported") && !fs.existsSync(path.join(ctx.root, "qaqm/cache")) &&
        !fs.existsSync(path.join(ctx.root, "qaqm_cache")) && !dirs?.length) return;
    return serial(ctx, async () => {
      await ensure(ctx, { dirs });
      if (publish) runtime.publish(ctx, enabled(ctx.game.id));
    });
  }
  function setEnabled(gameId, value) {
    if (typeof value !== "boolean") throw Error(i18n.t("backend.persistManager.invalidEnabledValue"));
    const ctx = context(gameId);
    return serial(ctx, async () => {
      if (enabled(ctx.game.id) === value) return;
      await ensure(ctx, { sync: true });
      const config = api.getConfig();
      const previous = config.persistBridgeByGame[ctx.game.id];
      config.persistBridgeByGame[ctx.game.id] = { enabled: value };
      if (!api.saveConfig(config)) {
        config.persistBridgeByGame[ctx.game.id] = previous;
        throw Error(i18n.t("backend.persistManager.saveSettingsFailed"));
      }
      runtime.publish(ctx, value);
    });
  }
  function change(gameId, ids, restoreId) {
    const ctx = context(gameId);
    return serial(ctx, async () => {
      await ensure(ctx, { sync: true });
      let result;
      if (restoreId !== undefined) result = history.restore(ctx, restoreId);
      else {
        const query = "SELECT id,ns,defaults FROM states WHERE scope=? AND removed=0";
        const rows = ids === undefined ? sql(query).all(ctx.scope)
          : sql(query + " AND id IN (SELECT value FROM json_each(?))").all(ctx.scope, JSON.stringify(ids));
        if (ids !== undefined && (!Array.isArray(ids) || !ids.length || ids.length !== rows.length)) {
          throw Error(i18n.t("backend.persistManager.savedItemMissing"));
        }
        result = history.remove(ctx, rows);
      }
      runtime.publish(ctx, enabled(ctx.game.id));
      return result;
    });
  }
  function exportLegacy(gameId) {
    const ctx = context(gameId);
    const entries = sql("SELECT name,hash,owner FROM archive WHERE owner=? OR owner='profile'").all(ctx.scope);
    if (!entries.length) throw Error(i18n.t("backend.persistManager.savedItemMissing"));
    return require("../mods/backups.cjs").exportArchive(entries.map(item => ({
      relativePath: (item.owner === "profile" ? "persist-state-backups/" : "") + item.name,
      hash: item.hash
    })));
  }
  return { listGames, list, mod, prepare, setEnabled, exportLegacy, remove: (gameId, ids) => change(gameId, ids),
    restore: (gameId, id) => change(gameId, undefined, id) };
}
module.exports = { createPersistManager };
