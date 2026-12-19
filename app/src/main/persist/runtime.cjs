"use strict";

const path = require("node:path");
const fs = require("node:fs");
const crypto = require("node:crypto");
const store = require("../mods/store.cjs");
const { sql } = store;
const { legacyFallbacks } = require("./migration.cjs");
const layout = require("./layout.cjs");
const i18n = require("../../shared/i18n/core.cjs");
const configs = new Map();

function version(file) {
  const st = fs.lstatSync(file, { bigint: true, throwIfNoEntry: false });
  if (!st) return "";
  if (!st.isFile()) throw Error("Invalid loader file: " + file);
  return [st.ino, st.size, st.mtimeNs, st.ctimeNs].join(":");
}
function conflict() {
  throw Error(i18n.t("backend.persistManager.conflict"));
}
function runtimeFiles(ctx) {
  if (!ctx.root) return [];
  const ini = path.join(ctx.root, "d3dx.ini");
  const stamp = version(ini);
  if (configs.get(ini)?.stamp !== stamp) {
    const configured = stamp && fs.readFileSync(ini, "utf8").match(/^[ \t]*user_config[ \t]*=[ \t]*([^;\r\n]+)/im)?.[1].trim();
    configs.set(ini, { stamp, user: configured || "d3dx_user.ini" });
  }
  const { user } = configs.get(ini);
  // Loader-supplied paths must not turn reset into a write to a Mod or arbitrary file.
  if (path.basename(user) !== user || !/\.ini$/i.test(user) || /:|^d3dx\.ini$|^efmr-user\.ini$/i.test(user)) conflict();
  const files = [{ layer: "shared", file: path.join(ctx.root, user) }];
  // EFMR saves into its own file. Only its root has one; elsewhere the native values stay as they were.
  if (ctx.game.id === "endfield" && fs.existsSync(path.join(ctx.root, "efmr.dll"))) files.push({ layer: "native", file: path.join(ctx.root, "efmr-user.ini") });
  return files;
}
function readStable(file) {
  const before = version(file);
  const bytes = before ? fs.readFileSync(file) : Buffer.alloc(0);
  if (version(file) !== before) conflict();
  const text = bytes.toString("utf8");
  if (!Buffer.from(text).equals(bytes)) conflict();
  return { before, text };
}
function replace(file, text, expected) {
  const tmp = file + "." + crypto.randomUUID() + ".tmp";
  try {
    fs.writeFileSync(tmp, text, { flag: "wx", flush: true });
    if (version(file) !== expected) conflict();
    fs.renameSync(tmp, file);
  } finally {
    if (fs.existsSync(tmp)) fs.unlinkSync(tmp);
  }
}
const assignment = /^\s*\$\\(.+)\\([a-z_]\w*)[ \t]*=[ \t]*([^;\r\n]+?)[ \t]*(?:;.*)?$/i;
function parse(text) {
  const result = new Map();
  let active = true;
  for (const raw of text.split(/\r?\n/)) {
    if (/^\s*\[/.test(raw)) active = /^\s*\[Constants\]/i.test(raw);
    if (!active) continue;
    const match = raw.match(assignment);
    if (!match) continue;
    const ns = match[1].toLowerCase();
    let group = result.get(ns);
    if (!group) result.set(ns, group = Object.create(null));
    group[match[2].toLowerCase()] = match[3].trim();
  }
  return result;
}
function saveLayer(ctx, layer, ns, values, now) {
  if (!Object.keys(values).length) return sql("DELETE FROM layers WHERE scope=? AND layer=? AND ns=?").run(ctx.scope, layer, ns);
  sql(`INSERT INTO layers VALUES (?,?,?,?,?) ON CONFLICT(scope,layer,ns) DO UPDATE SET
       content=excluded.content,modified=excluded.modified WHERE content<>excluded.content`)
    .run(ctx.scope, layer, ns, JSON.stringify(values), now);
}
function layerValues(ctx, layer, ns) {
  return JSON.parse(sql("SELECT content FROM layers WHERE scope=? AND layer=? AND ns=?").get(ctx.scope, layer, ns)?.content || "{}");
}
// 3DMigoto can discard variables of disabled Mods on the next save. Remember
// those values separately. A removed native override must instead fall through.
function sync(ctx) {
  for (const { layer, file } of runtimeFiles(ctx)) {
    const marker = "file:" + layer;
    const fingerprint = () => file + "|" + version(file);
    if (store.get(ctx.scope, marker) === fingerprint()) continue;
    const { before, text } = readStable(file);
    const groups = parse(text);
    const now = Date.now();
    store.transaction(() => {
      if (before !== version(file)) conflict();
      for (const row of sql("SELECT ns,content FROM layers WHERE scope=? AND layer=?").all(ctx.scope, layer)) {
        const next = groups.get(row.ns);
        if (next && JSON.stringify(next) === row.content) {
          groups.delete(row.ns);
          continue;
        }
        if (layer === "shared") {
          const lost = Object.entries(JSON.parse(row.content)).filter(([k]) => !next || !Object.hasOwn(next, k));
          if (lost.length) saveLayer(ctx, "dormant", row.ns, { ...layerValues(ctx, "dormant", row.ns), ...Object.fromEntries(lost) }, now);
        }
        if (!next) saveLayer(ctx, layer, row.ns, {}, now);
      }
      for (const [ns, values] of groups) {
        saveLayer(ctx, layer, ns, values, now);
        // A later play session can create a fresh save after an explicit reset.
        // Only unlock a tombstone for an actual new value of a declared field.
        for (const row of sql("SELECT id,defaults FROM states WHERE scope=? AND ns=? AND removed<>0").all(ctx.scope, ns)) {
          if (Object.keys(JSON.parse(row.defaults)).some(name => Object.hasOwn(values, name))) {
            sql("UPDATE states SET removed=0 WHERE scope=? AND id=?").run(ctx.scope, row.id);
          }
        }
      }
      store.set(ctx.scope, marker, file + "|" + before);
    });
  }
}
function publish(ctx, enabled) {
  if (!ctx.root || !fs.existsSync(ctx.mods)) return;
  if (!fs.existsSync(path.join(ctx.root, "d3dx.ini")) && !fs.existsSync(layout.getQaqmBridgeDir(ctx.root))) return;
  const dir = layout.getQaqmBridgeDir(ctx.root);
  if (fs.existsSync(dir) && fs.lstatSync(dir).isSymbolicLink()) conflict();
  layout.ensureQaqmBridgeDir(ctx.root);
  const target = path.join(dir, layout.PERSIST_ACTIVE_INCLUDE_FILE);
  const current = readStable(target);
  // Existing bridge declarations are part of the old Mod's ABI. Keep their
  // order, unknown directives and even unlinked declarations intact.
  let content = current.text;
  const seen = new Set(Array.from(content.matchAll(/^\s*include\s*=\s*([^\r\n]+)/gim), m => path.basename(m[1].trim()).toLowerCase()));
  for (const { name } of sql("SELECT name FROM states WHERE scope=? AND kind='bridge' ORDER BY name").all(ctx.scope)) {
    const base = path.basename(name);
    if (seen.has(base.toLowerCase()) || !fs.existsSync(path.join(ctx.root, name))) continue;
    const relative = path.relative(dir, path.join(ctx.root, name)).replaceAll("/", "\\");
    content += `\n[${layout.getStateBridgeIncludeSectionName(base)}]\ninclude = ${relative}\n`;
  }
  // A single supplemental include is sufficient for global persist declarations
  // that the author owns. Never emit commands for names present in user_config.
  const supplemental = path.join(dir, "qaqr_saved.ini");
  const values = [];
  if (enabled) {
    const legacy = legacyFallbacks(ctx);
    const seenVars = new Set();
    for (const row of sql(`SELECT s.ns,s.name,s.defaults,d.content,b.source FROM states s LEFT JOIN layers d ON
      d.scope=s.scope AND d.layer='dormant' AND d.ns=s.ns JOIN bindings b ON b.scope=s.scope AND b.id=s.id
      WHERE s.scope=? AND s.removed=0 AND s.kind='local'`).all(ctx.scope)) {
      const fallback = legacy.get(row.name);
      if (!row.content && !fallback) continue;
      const source = row.source.replace(/(^|\/)DISABLED_/gi, "$1");
      if (!fs.existsSync(path.join(ctx.mods, source))) continue;
      const live = layerValues(ctx, "shared", row.ns);
      const declared = JSON.parse(row.defaults);
      for (const [name, value] of Object.entries({ ...fallback, ...JSON.parse(row.content || "{}") })) {
        const key = "$\\" + row.ns + "\\" + name;
        if (!Object.hasOwn(declared, name) || Object.hasOwn(live, name) || seenVars.has(key) ||
            !value || !Number.isFinite(Number(value)) || /[\r\n;=\[\]]/.test(key)) continue;
        seenVars.add(key);
        values.push(key + " = " + value);
      }
    }
  }
  const old = readStable(supplemental);
  const next = values.length ? "[Constants]\n" + values.sort().join("\n") + "\n" : "";
  if (old.text !== next) replace(supplemental, next, old.before);
  if (next && !content.match(/^\s*include\s*=\s*qaqr_saved\.ini\s*$/im)) {
    content = layout.ensureIncludeEntry(content, "IncludeQAQRSaved", "qaqr_saved.ini");
  }
  if (!current.before || current.text !== content) replace(target, content, current.before);
}
module.exports = { runtimeFiles, version, readStable, replace, conflict, assignment, sync, publish, layerValues, saveLayer };
