"use strict";

const store = require("../mods/store.cjs");
const runtime = require("./runtime.cjs");
const { sql } = store;
const { conflict } = runtime;

// Retain only selected lines with their positions and exact line endings. A
// restore must still be applicable to both layers before writing either one.
function filter(text, targets) {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) || [];
  const kept = [], removed = [];
  let active = true;
  lines.forEach((line, index) => {
    const content = line.trimEnd();
    if (/^\s*\[/.test(content)) active = /^\s*\[Constants\]/i.test(content);
    const match = active && content.match(runtime.assignment);
    if (match && targets.get(match[1].toLowerCase())?.has(match[2].toLowerCase())) removed.push([index, line]);
    else kept.push(line);
  });
  return { after: kept.join(""), removed };
}
function restoreLines(text, removed) {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) || [];
  const result = [];
  let i = 0;
  for (const [index, line] of removed) {
    while (result.length < index && i < lines.length) result.push(lines[i++]);
    result.push(line);
  }
  return result.join("") + lines.slice(i).join("");
}
function planFiles(ctx, data, restore, recovering) {
  const targets = new Map(data.rows.filter(row => row.ns).map(row => [row.ns, new Set(Object.keys(JSON.parse(row.defaults)))]));
  const plans = [];
  if (!targets.size) return plans;
  for (const { file, layer } of runtime.runtimeFiles(ctx)) {
    const { before, text } = runtime.readStable(file);
    const old = data.files[layer];
    if (!old) {
      if (restore || recovering) conflict();
      const { after, removed } = filter(text, targets);
      data.files[layer] = { file, removed, before: store.digest(text), after: store.digest(after) };
      if (removed.length) plans.push({ file, before, next: after });
      continue;
    }
    if (file !== old.file) conflict();
    const hash = store.digest(text);
    if (recovering && hash === (restore ? old.before : old.after)) continue;
    if (hash !== (restore ? old.after : old.before)) conflict();
    if (!old.removed.length) continue;
    const next = restore ? restoreLines(text, old.removed) : filter(text, targets).after;
    if (store.digest(next) !== (restore ? old.before : old.after)) conflict();
    plans.push({ file, before, next });
  }
  return plans;
}
function apply(plans) {
  for (const plan of plans) runtime.replace(plan.file, plan.next, plan.before);
}
function recover(ctx) {
  for (const row of sql("SELECT * FROM history WHERE scope=? AND status IN ('removing','restoring')").all(ctx.scope)) {
    const data = JSON.parse(store.loadBytes(row.payload));
    const wasRemoval = row.status === "removing";
    apply(planFiles(ctx, data, wasRemoval, true));
    sql("UPDATE history SET status=? WHERE id=?").run(wasRemoval ? "cancelled" : "saved", row.id);
  }
}
function commit(ctx, id, plans, data, restoring) {
  try {
    apply(plans);
    store.transaction(() => {
      for (const row of data.rows) {
        sql("UPDATE states SET removed=? WHERE scope=? AND id=?").run(restoring ? 0 : id, ctx.scope, row.id);
        if (!row.ns) continue;
        for (const layer of ["shared", "native", "dormant"]) {
          const values = runtime.layerValues(ctx, layer, row.ns);
          for (const name of Object.keys(JSON.parse(row.defaults))) delete values[name];
          if (restoring) Object.assign(values, row[layer]);
          runtime.saveLayer(ctx, layer, row.ns, values, Date.now());
        }
      }
      sql("UPDATE history SET status=? WHERE id=?").run(restoring ? "restored" : "saved", id);
    });
  } catch (error) {
    recover(ctx);
    throw error;
  }
}
function remove(ctx, rows) {
  if (!rows.length) return { success: true, deletedCount: 0 };
  const data = { rows: [], files: {} };
  const namespaces = new Set();
  for (const { id, defaults, ns } of rows) {
    if (store.get(ctx.scope, "conflict:" + id) || (ns && namespaces.has(ns))) conflict();
    if (ns && sql("SELECT count(DISTINCT owner) n FROM bindings WHERE scope=? AND id=?").get(ctx.scope, id).n > 1) conflict();
    if (ns) namespaces.add(ns);
    const row = { id, defaults, ns };
    if (ns) {
      const names = new Set(Object.keys(JSON.parse(defaults)));
      for (const layer of ["shared", "native", "dormant"]) {
        row[layer] = Object.fromEntries(Object.entries(runtime.layerValues(ctx, layer, ns)).filter(([key]) => names.has(key)));
      }
    }
    data.rows.push(row);
  }
  const plans = planFiles(ctx, data, false, false);
  const id = store.transaction(() => {
    const hash = store.saveBytes(Buffer.from(JSON.stringify(data)));
    store.loadBytes(hash);
    return sql("INSERT INTO history(scope,created,count,status,payload) VALUES(?,?,?,'removing',?)")
      .run(ctx.scope, Date.now(), rows.length, hash).lastInsertRowid;
  });
  commit(ctx, id, plans, data, false);
  return { success: true, deletedCount: rows.length, backupId: id, restartRequired: true };
}
function restore(ctx, id) {
  const row = sql("SELECT payload FROM history WHERE id=? AND scope=? AND status='saved'").get(id, ctx.scope);
  if (!row) conflict();
  const data = JSON.parse(store.loadBytes(row.payload));
  for (const entry of data.rows) {
    const current = sql("SELECT removed,defaults FROM states WHERE scope=? AND id=?").get(ctx.scope, entry.id);
    if (current?.removed !== id || entry.defaults !== current.defaults) conflict();
  }
  const plans = planFiles(ctx, data, true, false);
  sql("UPDATE history SET status='restoring' WHERE id=?").run(id);
  commit(ctx, id, plans, data, true);
  return { success: true, restoredCount: data.rows.length, restartRequired: true };
}
function list(ctx) {
  return sql("SELECT id,created,count FROM history WHERE scope=? AND status='saved' ORDER BY id DESC").all(ctx.scope);
}
module.exports = { remove, restore, recover, list };
