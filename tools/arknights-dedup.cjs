"use strict";

// Explicit offline maintenance. The read-only audit has no mutation path.
// A write requires a matching audit, a closed manager and a new external
// directory on the library volume. No configuration or deployed file changes.
const { parseArgs } = require("node:util");
const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");
const { packageList, context, external, withStore } = require("./arknights-library.cjs");
const {
  audit,
  analyze,
  profileState,
  readPreferences,
  readMod,
  units,
  checkedGroups,
  project,
  tree,
  child,
  hash,
  fileDigest,
  stat,
  bindingField,
  format,
  fail,
} = require("./arknights-dedup-audit.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const store = require("../app/src/main/mods/store.cjs");
const { digest } = store;
const receiptName = "recovery.json.gz";
const owners = ["preferences", "archive", "bindings"];
const read = (file) => JSON.parse(fs.readFileSync(file, "utf8").replace(/^\uFEFF/, ""));

function location(ctx, options, name) {
  const dest = external(ctx, name);
  if (!options.profile || !path.isAbsolute(options.profile)) fail("需要配置目录");
  const profile = path.resolve(options.profile);
  const config = path.join(profile, "config.json");
  files.assertNoLinks(config);
  const game = read(config).games?.find((g) => g.id === "arknights")?.gamePath;
  if (files.inside(dest, profile) || (game && files.inside(dest, path.dirname(game))))
    fail("输出必须位于配置与游戏目录之外");
  if (
    path.basename(ctx.data).toLowerCase() === "data" &&
    fs.existsSync(path.join(path.dirname(ctx.data), "resources/app")) &&
    files.inside(dest, path.dirname(ctx.data))
  )
    fail("输出必须位于安装目录之外");
  return dest;
}
function checkPlan(ctx, plan) {
  const { checksum, ...body } = plan;
  if (body.format !== format || body.data !== ctx.data || body.library !== ctx.library || hash(body) !== checksum)
    fail("清单不匹配或校验失败");
}
function guardFile(file, item) {
  files.assertNoLinks(file);
  const current = stat(file);
  if (current.size !== item.size || fileDigest(file, current) !== item.sha256) fail("资源已变化 " + file);
}
function ownerStamp(db, owner) {
  return hash(
    owners.map((table) =>
      db
        .prepare("SELECT * FROM " + table + " WHERE owner=? ORDER BY rowid")
        .all(owner)
        .map((row) =>
          Object.entries(row)
            .filter(([name]) => name !== "owner")
            .map(([key, value]) => [key, ArrayBuffer.isView(value) ? digest(value) : value]),
        ),
    ),
  );
}
function ownerExists(db, owner) {
  return owners.some((table) => db.prepare("SELECT 1 FROM " + table + " WHERE owner=? LIMIT 1").get(owner));
}
function savedOwner(plan, change) {
  return "arknights-dedup/" + plan.checksum + "/" + digest(change.owner);
}
function bySource(plan) {
  const map = new Map();
  for (const unit of plan.chosen) {
    if (!map.has(unit.from)) map.set(unit.from, []);
    map.get(unit.from).push(unit);
  }
  return map;
}
function expectedBindings(original, change, removed) {
  if (change.type === "whole") return null;
  const next = project(original, new Set(removed.map((item) => item.file.toLowerCase())));
  if (digest(next) !== change.after) fail("保留清单与计划不符 " + change.name);
  return next;
}
function inventory(plan, dirMap, db) {
  const source = bySource(plan);
  return plan.changes.map((change) => {
    const dir = dirMap.get(change.name);
    const trimStock = change.type === "trim" && change.retained > 0 && source.get(change.name).every(u => u.stock);
    if (!dir || (!files.DISABLED.test(path.basename(dir)) && !trimStock) || change.owner !== store.owner(dir, plan.data))
      fail("待迁出目录不匹配 " + change.name);
    const before = store.get(change.owner, bindingField) ?? null;
    if ((before && digest(before)) !== change.before) fail("绑定已更改 " + change.name);
    const removed = source.get(change.name).flatMap((u) => u.remove);
    const next = expectedBindings(before, change, removed);
    if (next) {
      const { bindings } = files.readBindings(dir, { managed: next });
      if (bindings.size + removed.length !== files.readBindings(dir, { managed: before }).bindings.size)
        fail("裁剪数量不符");
      return { before };
    }
    const original = tree(dir);
    if (hash(original) !== change.treeHash) fail("整包附件发生变化 " + change.name);
    const byPath = new Map(original.map((item) => [item.file, item]));
    if (removed.some((item) => byPath.get(item.file)?.sha256 !== item.sha256)) fail("整包内容变化 " + change.name);
    if (ownerExists(db, savedOwner(plan, change))) fail("归档所有者已存在");
    return { before, tree: original, ownerHash: ownerStamp(db, change.owner) };
  });
}
// The immutable receipt holds the old documents, owner locations, original
// group memberships and the final direct destination of each removed group.
function writeReceipt(plan, records, backup) {
  const body = { plan, records };
  const bytes = Buffer.from(JSON.stringify({ ...body, checksum: hash(body) }));
  fs.mkdirSync(backup);
  fs.writeFileSync(path.join(backup, receiptName), zlib.gzipSync(bytes, { level: 1 }), { flag: "wx", flush: true });
}
function readReceipt(backup, expected) {
  const file = path.join(backup, receiptName);
  files.assertNoLinks(file);
  const { checksum, ...body } = JSON.parse(zlib.gunzipSync(fs.readFileSync(file)).toString("utf8"));
  if (
    checksum !== hash(body) ||
    body.plan.checksum !== expected.checksum ||
    body.records.length !== expected.changes.length
  )
    fail("恢复记录校验失败");
  return body.records;
}
function transfers(plan, records, backup) {
  const result = [],
    source = bySource(plan);
  for (const [i, change] of plan.changes.entries()) {
    const dir = child(plan.library, change.name);
    const saved = child(backup, "packages/" + digest(change.owner));
    if (change.type === "whole") result.push({ file: dir, saved, tree: records[i].tree });
    else
      for (const item of source.get(change.name).flatMap((u) => u.remove)) {
        result.push({ file: child(dir, item.file), saved: child(saved, item.file), item });
      }
  }
  return result;
}
function checkTransfer(op, file) {
  if (op.tree) {
    if (hash(tree(file)) !== hash(op.tree)) fail("整包或归档已更改 " + file);
  } else guardFile(file, op.item);
}
function move(from, to) {
  files.assertNoLinks(from);
  files.assertNoLinks(to);
  if (fs.existsSync(to)) fail("目标已存在 " + to);
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.renameSync(from, to);
}
function updateOwners(db, plan, records, undo) {
  const source = bySource(plan);
  for (const [i, change] of plan.changes.entries()) {
    const record = records[i];
    if (change.type === "whole") {
      const saved = savedOwner(plan, change);
      const [from, to] = undo ? [saved, change.owner] : [change.owner, saved];
      if (ownerExists(db, to) || ownerStamp(db, from) !== record.ownerHash) fail("所有者记录有变化 " + change.name);
      for (const table of owners) db.prepare("UPDATE " + table + " SET owner=? WHERE owner=?").run(to, from);
      if (ownerStamp(db, to) !== record.ownerHash) fail("无法核对归档所有者");
      continue;
    }
    const after = expectedBindings(
      record.before,
      change,
      source.get(change.name).flatMap((u) => u.remove),
    );
    const [from, to] = undo ? [after, record.before] : [record.before, after];
    if (
      db
        .prepare("UPDATE preferences SET value=? WHERE owner=? AND field=? AND value=?")
        .run(to, change.owner, bindingField, from).changes !== 1
    )
      fail("还原会覆盖较新的绑定 " + change.name);
  }
}
function verifyKeepers(plan) {
  const checked = new Set();
  for (const unit of plan.chosen) {
    if (unit.stock) continue;
    const dir = child(plan.library, unit.to);
    if (unit.keepKey !== unit.key || unit.retain.length !== unit.remove.length) fail("不等价的选择键");
    for (const [i, item] of unit.retain.entries()) {
      const source = unit.remove[i];
      if ((item.sha256 !== source.sha256 && !(item.pixels && item.pixels === source.pixels) &&
          !unit.proof?.some(match => match.index === i)) ||
          item.target.toLowerCase() !== source.target.toLowerCase())
        fail("不等价的替代资源");
      const file = child(dir, item.file);
      if (!checked.has(file)) {
        guardFile(file, item);
        checked.add(file);
      }
    }
  }
}
// Check every remaining group of every changed or retaining owner using the
// same grouping and selector as deployment, not just the number of files.
function verifyAfter(ctx, db, plan, options) {
  const profile = profileState(ctx, options);
  if (profile.signature !== plan.profileSignature) fail("用户选择或预设已变化");
  const mods = packageList(ctx),
    current = new Map(mods.map((m) => [m.name, m]));
  const changes = new Map(plan.changes.map((c) => [c.name, c]));
  const query = readPreferences(db);
  const gone = [];
  for (const ref of plan.involved) {
    const change = changes.get(ref.name),
      mod = current.get(ref.name);
    if (change?.type === "whole") {
      if (mod || !ref.disabled) fail("预期移出的包仍在库内");
      gone.push([ref.name, ref.owner, ref.disabled]);
      continue;
    }
    if (!mod || mod.owner !== ref.owner || mod.disabled !== ref.disabled) fail("启用状态或位置有变化 " + ref.name);
    readMod(ctx, mod, query, profile, new Map());
    if (
      mod.otherGuard !== ref.otherGuard ||
      mod.cover !== ref.cover ||
      (!change && mod.guard !== ref.guard) ||
      (change && digest(mod.managed) !== change.after)
    )
      fail("偏好、绑定或封面有变化 " + ref.name);
    if (ref.stable && checkedGroups(mod, mod.resources, units(mod, mod.resources, true)) !== ref.stable)
      fail("剩余分组不匹配 " + ref.name);
  }
  const folders = [...mods.map((m) => [m.name, m.owner, m.disabled]), ...gone].sort((a, b) =>
    a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0,
  );
  if (hash(folders) !== plan.inventory) fail("目录清单或启用状态发生变化");
  verifyKeepers(plan);
}

function rollbackState(ctx, db, plan, records) {
  const modes = new Set();
  for (const [i, change] of plan.changes.entries()) {
    if (change.type === "whole") {
      const original = ownerExists(db, change.owner),
        saved = ownerExists(db, savedOwner(plan, change));
      if (original && saved) fail("还原位置已有新记录");
      if (original || saved) modes.add(saved);
    } else {
      const current = store.get(change.owner, bindingField);
      if (current === records[i].before) modes.add(false);
      else if (current && digest(current) === change.after) modes.add(true);
      else fail("绑定已被修改 " + change.name);
    }
    const dir = child(ctx.library, change.name);
    const enabled = path.join(path.dirname(dir), path.basename(dir).replace(files.DISABLED, ""));
    if (enabled !== dir && fs.existsSync(enabled)) fail("待恢复包已启用或已被替换 " + change.name);
    if (change.type === "trim" && !fs.existsSync(dir)) fail("原目录已不存在 " + change.name);
  }
  if (modes.size > 1) fail("数据库状态不一致，保留归档");
  return modes.has(true);
}
function transfer(ctx, db, plan, records, backup, options, undo) {
  const ops = transfers(plan, records, backup);
  const changeDB = !undo || rollbackState(ctx, db, plan, records);
  const pending = [];
  for (const op of ops) {
    files.assertNoLinks(op.file);
    files.assertNoLinks(op.saved);
    const exists = fs.existsSync(op.file),
      saved = fs.existsSync(op.saved);
    if (exists === saved || (!undo && saved)) fail("文件缺失或回退位置已被占用 " + op.file);
    const from = saved ? op.saved : op.file,
      to = saved ? op.file : op.saved;
    if (undo) checkTransfer(op, from);
    if (undo === saved) pending.push({ op, from, to });
  }
  const done = [];
  try {
    store.transaction(() => {
      for (const pair of pending) {
        const { op, from, to } = pair;
        move(from, to);
        done.push(pair);
        checkTransfer(op, to);
      }
      if (changeDB) updateOwners(db, plan, records, undo);
      if (undo) {
        for (const [i, change] of plan.changes.entries()) {
          if ((store.get(change.owner, bindingField) ?? null) !== records[i].before) fail("恢复后绑定不匹配");
          if (change.before) files.readBindings(child(ctx.library, change.name), { managed: records[i].before });
        }
      } else verifyAfter(ctx, db, plan, options);
    });
  } catch (error) {
    const problems = [];
    for (const { from, to } of done.reverse()) {
      try {
        move(to, from);
      } catch (revertError) {
        problems.push(revertError.message);
      }
    }
    if (problems.length) fail(error.message + "，请保留归档并核对 " + problems[0]);
    throw error;
  }
  return {
    moved: done.length,
    restored: undo,
    changes: plan.changes.length,
    groups: plan.chosen.length,
    checksum: plan.checksum,
  };
}
function provePixels(plan) {
  const near = plan.chosen.flatMap(u => (u.proof || []).filter(p => !p.stock).map(p => ({
    pair: [child(child(plan.library, u.from), u.remove[p.index].file), child(child(plan.library, u.to), u.retain[p.index].file),
      p.atlas ? "atlas" : u.plate || p.mask != null, ...(p.mask != null ? [child(child(plan.library, u.from), u.remove[p.mask].file)] : [])],
    left: u.remove[p.index].sha256, right: u.retain[p.index].sha256, stats: p.stats
  })));
  const rows = plan.chosen.flatMap(u => [
    ...u.remove.map((r, i) => [child(child(plan.library, u.from), r.file), r, u.stock || u.proof?.find(p => p.index === i)?.stock]),
    ...u.retain.map(r => [child(child(plan.library, u.to), r.file), r]),
  ]).filter(([, r, stock]) => r.pixels || stock);
  if (!rows.length) return;
  const python = process.env.QAQR_PYTHON || path.resolve(__dirname, "../.cache/python312/python.exe");
  if (near.length) {
    const result = require("node:child_process").spawnSync(python, [path.join(__dirname, "arknights-similarity.py")], {
      input: JSON.stringify(near.map(r => r.pair)), encoding: "utf8", windowsHide: true, maxBuffer: 16 * 1024 * 1024
    });
    if (result.status !== 0) fail(result.stderr || "局部差异复核不通过");
    const checked = result.stdout.trim().split(/\r?\n/).filter(Boolean).map(JSON.parse);
    if (checked.length !== near.length || near.some((r, i) => checked[i][0] !== r.left || checked[i][1] !== r.right ||
      hash(checked[i][4]) !== hash(r.stats))) fail("局部差异复核不通过");
  }
  const result = require("node:child_process").spawnSync(python, [path.join(__dirname, "arknights-visual.py"), "verify"], {
    input: JSON.stringify(rows), encoding: "utf8", windowsHide: true,
  });
  if (result.status !== 0 || result.stdout.trim() !== String(rows.length))
    fail(result.stderr || result.error?.message || "像素复核不通过");
}
function maintain(options, undo) {
  const ctx = context(options);
  if (!fs.existsSync(ctx.db)) fail("未找到管理器数据库");
  const planFile = location(ctx, options, options.plan),
    backup = location(ctx, options, options.backup);
  const plan = read(planFile);
  checkPlan(ctx, plan);
  if (plan.summary.labelsPending) fail("请先完成标签清理，再重新预检");
  if (!plan.changes.length) return { changes: 0 };
  if (fs.statSync(path.dirname(backup)).dev !== fs.statSync(ctx.library).dev) fail("归档与 Mod 库必须位于同一卷");
  if (!undo && fs.existsSync(backup)) fail("必须指定全新的归档目录");
  if (!undo) provePixels(plan);
  return withStore(ctx, (db) => {
    if (!undo) {
      const fresh = analyze(ctx, db, options);
      if (fresh.checksum !== plan.checksum) fail("库、配置、预设或资源与预检不符，请重新审核");
      const dirs = new Map(packageList(ctx).map((m) => [m.name, m.dir]));
      const records = inventory(plan, dirs, db);
      writeReceipt(plan, records, backup);
    }
    return transfer(ctx, db, plan, readReceipt(backup, plan), backup, options, undo);
  });
}
const apply = (options) => maintain(options, false);
const rollback = (options) => maintain(options, true);

function sources(plan, name, key) {
  const index = new Map(plan.involved.map((m) => [m.name, m]));
  const wanted = plan.chosen.filter((item) => (item.from === name || item.to === name) && (!key || item.key === key));
  const retained = plan.changes.find((change) => change.name === name)?.retainedKeys || [];
  return {
    name,
    retained,
    transfers: wanted.map((item) => ({
      source: item.from,
      key: item.key,
      original: index.get(item.from).provenance,
      archive: "packages/" + digest(index.get(item.from).owner),
      keeper: item.to,
      keepKey: item.keepKey,
      retained: item.stock ? { original: item.stock } : index.get(item.to).provenance,
    })),
  };
}
function main(args) {
  const [mode, ...rest] = args;
  const { values } = parseArgs({
    args: rest,
    options: Object.fromEntries(
      ["data", "library", "profile", "labels", "plan", "backup", "name", "key", "pixels", "similar", "pairs"].map((k) => [k, { type: "string" }]),
    ),
  });
  if (mode === "audit") {
    if (values.pairs) location(context(values), values, values.pairs);
    const plan = audit(values);
    if (values.plan) fs.writeFileSync(location(plan, values, values.plan), JSON.stringify(plan), { flag: "wx" });
    console.log(JSON.stringify({ ...plan.summary, checksum: plan.checksum }, null, 2));
  } else if (mode === "sources") {
    if (!values.name) fail("请指定清单中的包名");
    const plan = read(values.plan);
    checkPlan(plan, plan);
    console.log(JSON.stringify(sources(plan, values.name, values.key), null, 2));
  } else if (mode === "apply" || mode === "rollback") {
    console.log(JSON.stringify((mode === "apply" ? apply : rollback)(values)));
  } else fail("请选择 audit、apply、rollback 或 sources");
}
module.exports = { audit, apply, rollback, sources };
if (require.main === module) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
