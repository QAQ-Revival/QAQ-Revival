"use strict";

// Import once, never consume the originals. A backup describes an older program,
// not the script currently selected by the loader.
const fs = require("node:fs");
const path = require("node:path");
const store = require("../mods/store.cjs");
const ini = require("./ini.cjs");
const layout = require("./layout.cjs");
const shelves = require("../characters/shelves.cjs");
const { sql } = store;
const script = /\.(?:ini|vkini|efvk|efpart)$/i;
const sidecar = /(?:\.qaqm-persistbak|\.qaqm-inibak-\d{8}-\d{6}(?:-[\da-f]+)*|_\d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?:\.\d{3})?\.bak)$|^\.qaqr-preview\.json$|^\.qaqm-dx12-pak\.json$/i;
const canonical = value => ini.normalizePersistBridgeRelativePath(value).toLowerCase();
const key = name => "bridge:" + name.toLowerCase();
function children(dir) {
  try {
    if (fs.lstatSync(dir).isSymbolicLink()) throw Error("Linked state directory: " + dir);
    return fs.readdirSync(dir, { withFileTypes: true });
  } catch (error) {
    if (error.code === "ENOENT") return [];
    throw error;
  }
}
function walk(dir, visit) {
  for (const item of children(dir)) {
    const file = path.join(dir, item.name);
    if (item.isDirectory()) walk(file, visit);
    else if (item.isFile()) visit(file, item.name);
  }
}
function defaults(content) {
  return Object.fromEntries(ini.parseLocalPersistDeclarations(content).map(d => [d.normalizedName, d.defaultValue]));
}
function insert(ctx, id, kind, name, ns, values, time) {
  sql(`INSERT INTO states(scope,id,kind,name,ns,defaults,modified) VALUES(?,?,?,?,?,?,?)
       ON CONFLICT(scope,id) DO UPDATE SET defaults=excluded.defaults,modified=excluded.modified
       WHERE states.defaults<>excluded.defaults AND states.kind='local'`)
    .run(ctx.scope, id, kind, name, ns, JSON.stringify(values), Math.round(time));
}
function importBridges(ctx) {
  const seen = new Map(), namespaces = new Map();
  const dirs = [layout.getPersistBridgeStateDir(ctx.root), path.join(ctx.root, "qaqm_cache"), ctx.root];
  for (const dir of dirs) {
    for (const item of children(dir)) {
      if (!item.isFile() || !layout.PERSIST_BRIDGE_STATE_FILE_REGEX.test(item.name)) continue;
      const pathName = path.join(dir, item.name);
      const bytes = fs.readFileSync(pathName);
      const id = key(item.name);
      const rel = path.relative(ctx.root, pathName);
      const hash = store.archive(ctx.scope, rel, bytes);
      if (seen.has(id)) {
        if (seen.get(id) !== hash) store.set(ctx.scope, "conflict:" + id, rel);
        continue; // Current cache has priority. Retain both versions for recovery.
      }
      seen.set(id, hash);
      const content = bytes.toString("utf8");
      const ns = ini.parseIniNamespace(content)?.toLowerCase();
      if (!ns || !ns.startsWith("qaqm\\persist\\")) {
        store.set(ctx.scope, "conflict:" + id, rel);
        continue;
      }
      if (namespaces.has(ns)) {
        store.set(ctx.scope, "conflict:" + id, rel);
        store.set(ctx.scope, "conflict:" + namespaces.get(ns), rel);
        continue;
      }
      namespaces.set(ns, id);
      insert(ctx, id, "bridge", rel, ns, defaults(content), fs.statSync(pathName).mtimeMs);
    }
  }
}
function importLegacy(ctx) {
  const file = path.join(ctx.profile, "mod-persist-state.json");
  if (fs.existsSync(file) || fs.existsSync(file + ".copying")) {
    const source = require("../core/json-store.cjs").readJsonFileSync(file);
    store.archive(ctx.scope, "legacy/mod-persist-state.json", fs.existsSync(file + ".copying") ? Buffer.from(JSON.stringify(source)) : fs.readFileSync(file));
    for (const scope of ctx.legacyScopes) {
      for (const [name, record] of Object.entries(source?.scopes?.[scope] || {})) {
        insert(ctx, "legacy:" + JSON.stringify([scope, name]), "legacy", name, "", record,
          Date.parse(record.updatedAt || record.savedAt || record.lastRestoredAt) || 0);
      }
    }
  }
  const previous = path.join(ctx.profile, "persist-state-backups");
  if (!store.get("profile", "backups")) {
    walk(previous, file => store.archive("profile", path.relative(previous, file), fs.readFileSync(file)));
    store.set("profile", "backups", 1);
  }
}
function indexDirectory(ctx, dir) {
  if (!dir || !fs.existsSync(dir)) return;
  const root = ctx.mods, sorted = shelves.isShelved(root);
  const mapped = new Set(), locals = new Map();
  // A menu can refer to hundreds of other scripts. Prefer the owning declaration
  // or hosting comment over an indirect reference when grouping by Mod.
  const refs = new Map();
  const bind = sql("INSERT OR IGNORE INTO bindings VALUES(?,?,?,?)");
  const seen = new Set();
  walk(dir, (file, name) => {
    if (!script.test(name) && !sidecar.test(name) && !/^tags\.json$/i.test(name)) return;
    const parts = path.relative(root, file).split(path.sep);
    const depth = shelves.modDepth(root, parts, sorted);
    if (parts.length <= depth || parts[0] === "..") return;
    const relative = parts.join("/");
    const folder = path.join(root, ...parts.slice(0, depth));
    const owner = store.owner(folder);
    if (!seen.has(owner)) {
      seen.add(owner);
      sql("DELETE FROM bindings WHERE scope=? AND owner=?").run(ctx.scope, owner);
    }
    const bytes = fs.readFileSync(file);
    if (!script.test(name)) {
      const hash = store.archive(owner, parts.slice(depth).join("/"), bytes);
      if (parts.length === depth + 1 && /^tags\.json$/i.test(name)) store.set(owner, "tagsSource", hash);
      if (parts.length === depth + 1 && /^\.qaqr-preview\.json$/i.test(name)) {
        try {
          const choice = JSON.parse(bytes);
          if (choice.version === 1 && typeof choice.image === "string" && store.get(owner, "selection") == null) store.set(owner, "selection", choice.image);
        } catch { /* A malformed original remains in the archive. */ }
      }
      return;
    }
    const content = bytes.toString("utf8");
    // Bridges were named after the path a script had before there were tabs. That still tells whose they are.
    const primaries = new Set([file, ...(sorted ? [path.join(root, ...parts.slice(depth - 2))] : [])]
      .map(place => key(ini.buildPersistBridgeDescriptor(root, place).stateFileName)));
    const declared = defaults(content);
    const register = id => {
      bind.run(ctx.scope, owner, id, relative);
      mapped.add(id);
    };
    for (const primary of primaries) if (sql("SELECT 1 FROM states WHERE scope=? AND id=?").get(ctx.scope, primary)) register(primary);
    for (const match of content.matchAll(/^[ \t]*;[ \t]*Persisted state is hosted by[ \t]+(qaqm_state_[\w.-]+\.ini)/gim)) register(key(match[1]));
    for (const match of content.matchAll(/\$\\QAQM\\Persist\\Bridge_([\da-f]+)\\/gi)) {
      const id = key("qaqm_state_" + match[1] + ".ini");
      if (!refs.has(id)) refs.set(id, { owner, relative });
    }
    if (!Object.keys(declared).length) return;
    const logical = canonical(relative).replace(/\.(?:efvk|vkini)$/, ".ini");
    const ns = (ini.parseIniNamespace(content) || path.basename(root) + "\\" + logical).toLowerCase();
    const id = "local:" + ns;
    const group = locals.get(id) || { logical, ns, values: {}, time: 0 };
    // A native entry can declare fields absent from its DX11 counterpart.
    // Merge the schema across variants without importing a script body.
    group.values = /\.ini$/i.test(name) ? { ...group.values, ...declared } : { ...declared, ...group.values };
    group.time = Math.max(group.time, fs.statSync(file).mtimeMs);
    locals.set(id, group);
    register(id);
  });
  for (const [id, group] of locals) insert(ctx, id, "local", group.logical, group.ns, group.values, group.time);
  for (const [id, ref] of refs) if (!mapped.has(id) && !sql("SELECT 1 FROM bindings WHERE scope=? AND id=?").get(ctx.scope, id)) {
    bind.run(ctx.scope, ref.owner, id, ref.relative);
  }
}
// Old JSON records are path based. A value can fill a gap only when the
// installed script declares that name and the old relative path is unambiguous.
function legacyFallbacks(ctx) {
  const values = new Map();
  for (const record of sql("SELECT name,defaults FROM states WHERE scope=? AND kind='legacy' AND removed=0").all(ctx.scope)) {
    for (const file of JSON.parse(record.defaults).files || []) {
      if (!file.relativeIniPath || !file.variables) continue;
      const relative = canonical(record.name + "/" + file.relativeIniPath);
      if (!values.has(relative)) values.set(relative, {});
      const variables = values.get(relative);
      for (const [name, value] of Object.entries(file.variables)) {
        const field = name.replace(/^\$/, "").toLowerCase();
        if (!/^[a-z_]\w*$/.test(field) || !Number.isFinite(Number(value))) continue;
        if (Object.hasOwn(variables, field) && variables[field] !== String(value)) {
          variables[field] = null;
          store.set(ctx.scope, "conflict:legacy-" + relative, field);
        } else variables[field] = String(value);
      }
    }
  }
  return values;
}
function migrate(ctx) {
  if (store.get(ctx.scope, "imported")) return false;
  return store.transaction(() => {
    if (store.get(ctx.scope, "imported")) return false;
    importLegacy(ctx);
    if (ctx.mods && fs.existsSync(ctx.mods)) {
      importBridges(ctx);
      indexDirectory(ctx, ctx.mods);
      store.set(ctx.scope, "imported", 1);
    }
    return true;
  });
}
module.exports = { legacyFallbacks, migrate, indexDirectory, sidecar, walk, canonical };
