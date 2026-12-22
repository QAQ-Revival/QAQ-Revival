"use strict";

// Recover the PC original even when a saved part selection itself points at
// unmodified Android resources. Preserve every real edit, including those
// deliberately left off. Run with the manager closed.
const path = require("node:path");
const fs = require("node:fs");
const { spawnSync } = require("node:child_process");
const { context, external, packageList, withStore } = require("./arknights-library.cjs");
const { profileState, readPreferences, readMod, units, project, checkedGroups,
  bindingField, child, hash, fileDigest, fail } = require("./arknights-dedup-audit.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const selection = require("../app/src/main/games/arknights/bundle-selection.cjs");
const store = require("../app/src/main/mods/store.cjs");

const selectedField = "arknights-bundles";

function inspect(ctx, db, profile) {
  const scope = profileState(ctx, { profile }), query = readPreferences(db);
  const selected = new Set(db.prepare("SELECT owner FROM preferences WHERE field=?").all(selectedField).map(r => r.owner));
  const mods = packageList(ctx).filter(m => selected.has(m.owner));
  const checks = [];
  for (const m of mods) {
    readMod(ctx, m, query, scope, new Map());
    if (!m.eligible || !m.managed || m.reasons.some(r => !["enabled","selection","user-cover"].includes(r))) continue;
    m.units = units(m, m.resources, true);
    for (const group of m.units) if (group.safe && ["base","battle"].includes(group.kind)) {
      for (const row of group.rows) checks.push({file: child(m.dir,row.file), bundle: group.ab, target: row.target});
    }
  }
  if (!checks.length) return [];
  const worker = spawnSync(process.env.QAQR_PYTHON || "python", [path.join(__dirname,"arknights-visual.py"),"stock"], {
    windowsHide:true, input: JSON.stringify(checks), encoding:"utf8", maxBuffer: 16 * 1024 * 1024
  });
  if (worker.status !== 0) fail(worker.stderr || worker.error.message);
  const stock = new Map(JSON.parse(worker.stdout));
  const rows = [];
  for (const m of mods) {
    if (!m.units) continue;
    const before = store.get(m.owner, selectedField);
    const keys = selection.normalize(JSON.parse(before));
    const selected = unit => keys.some(key => selection.covering([unitGroup(unit)], key).length);
    const unitGroup = u => ({key:u.unit,bundle:u.ab});
    if (keys.some(key => !selection.covering(m.units.map(unitGroup), key).length)) continue;
    const remove = m.units.filter(u => ["base","battle"].includes(u.kind) && u.safe &&
      u.rows.every(row => stock.get(child(m.dir,row.file))));
    const keep = m.units.filter(u => !remove.includes(u));
    if (!remove.length || !keep.length) continue;
    const active = keep.filter(selected).map(u => u.unit);
    const outgoing = remove.flatMap(u => u.rows.map(r => ({file:r.file, sha:stock.get(child(m.dir,r.file))})));
    const paths = new Set(outgoing.map(r => r.file.toLowerCase()));
    checkedGroups(m, m.resources.filter(r => !paths.has(r.file.toLowerCase())), keep);
    const after = active.length ? JSON.stringify(selection.normalize(active)) : null;
    const name = !active.length && !m.disabled ? path.dirname(m.name) + "/DISABLED_" + path.basename(m.name) : m.name;
    rows.push({ name:m.name, next:name, owner:m.owner, before, after, active: m.disabled ? [] : active,
      original:m.managed, projected:project(m.managed, paths), keys: remove.map(u => u.unit), outgoing });
  }
  return rows;
}

function move(a,b,done) {
  files.assertNoLinks(a);
  files.assertNoLinks(b);
  if (!fs.existsSync(a) || fs.existsSync(b)) fail("Unexpected file or folder: " + b);
  fs.mkdirSync(path.dirname(b),{recursive:true});
  files.renameDirectory(a,b);
  done.push([a,b]);
}

function transfer(ctx, rows, backup, undo) {
  const moved=[];
  try {
    store.transaction(() => {
      for (const r of rows) {
        const dir = child(ctx.library,r.name), next = child(ctx.library,r.next);
        if (store.owner(dir)!==r.owner || store.owner(next)!==r.owner ||
            (store.get(r.owner,selectedField) ?? null)!==(undo?r.after:r.before) ||
            store.get(r.owner,bindingField)!==(undo?r.projected:r.original)) fail("Selection or bindings changed: "+r.name);
        if (undo && dir!==next) move(next,dir,moved);
        for (const row of r.outgoing) {
          const file=child(dir,row.file), saved=child(backup,r.name+"/"+row.file);
          if (fileDigest(undo?saved:file)!==row.sha) fail("Resource changed: "+row.file);
          move(undo?saved:file,undo?file:saved,moved);
        }
        if (!undo && dir!==next) move(dir,next,moved);
        store.set(r.owner,bindingField,undo?r.original:r.projected);
        store.set(r.owner,selectedField,undo?r.before:r.after);
        const result = selection.available(undo?dir:next).bundles;
        if (!undo && hash(result.filter(g=>g.enabled).map(g=>g.key).sort())!==hash([...r.active].sort()))
          fail("A different part would become active: "+r.name);
        if (undo && !r.keys.every(k=>result.some(g=>g.key===k))) fail("Incomplete restore");
      }
    });
  } catch (error) {
    for (const [a,b] of moved.reverse()) files.renameDirectory(b,a);
    throw error;
  }
}

function main([mode, data, profile, folder]) {
  if (!["audit","apply","rollback"].includes(mode)) fail("Expected audit, apply or rollback");
  const ctx=context({data});
  const backup=external(ctx,folder);
  const receipt=path.join(backup,"selected.json");
  return withStore(ctx,db=>{
    const undo=mode==="rollback";
    let rows;
    if (undo) {
      const saved=JSON.parse(fs.readFileSync(receipt,"utf8"));
      if (saved.library!==ctx.library || saved.checksum!==hash(saved.rows)) fail("Wrong receipt");
      rows=saved.rows;
    } else {
      rows=inspect(ctx,db,profile);
      if (mode==="apply" && rows.length) {
        fs.mkdirSync(backup);
        fs.writeFileSync(receipt,JSON.stringify({library:ctx.library,rows,checksum:hash(rows)}),{flag:"wx",flush:true});
      }
    }
    if (mode!=="audit") transfer(ctx,rows,backup,undo);
    return rows.map(r=>[r.name,r.next,r.keys.length,r.active.length]);
  });
}

if (require.main===module) console.log(JSON.stringify(main(process.argv.slice(2))));
module.exports={main};
