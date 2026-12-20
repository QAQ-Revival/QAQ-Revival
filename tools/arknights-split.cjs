"use strict";

// Offline, same-volume migration. Prepare never changes the library. The
// originals, including hidden files, are archived intact at publication.
const fs = require("node:fs");
const path = require("node:path");
const { parseArgs } = require("node:util");
const { context, external, snapshot, withStore, packageList } = require("./arknights-library.cjs");
const { child, hash, tree, profileState } = require("./arknights-dedup-audit.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const selection = require("../app/src/main/games/arknights/bundle-selection.cjs");
const split = require("../app/src/main/games/arknights/split.cjs");
const store = require("../app/src/main/mods/store.cjs");

function check(ok, message) {
  if (!ok) throw Error(message);
}
const stamp = list => hash(list.map(m => [m.owner, m.name]));
const tables = ["preferences", "archive"];
function preferences(db, owner) {
  return Object.fromEntries(db.prepare("SELECT field,value FROM preferences WHERE owner=? ORDER BY field")
    .all(owner).map(r => [r.field, r.value]));
}
function ownerHash(db, owner, childItem = false) {
  // The first library sweep adds a new thumbnail after publication. It is
  // disposable. A manual cover (including a paste) must still block rollback.
  const ignored = new Set();
  if (childItem) {
    const mark = store.get(owner, "arknightsPreview");
    if (typeof mark === "number" && store.get(owner, "selection") === ":custom" && !store.get(owner, "previewPicked")) {
      for (const key of ["selection", "image", "mime", "arknightsPreview"]) ignored.add(key);
    } else if (typeof mark === "string" && mark.startsWith("kept:")) ignored.add("arknightsPreview");
  }
  return hash(tables.map(table => db.prepare("SELECT * FROM " + table + " WHERE owner=? ORDER BY rowid").all(owner)
    .filter(row => !ignored.has(row.field))
    .map(row => Object.entries(row).filter(([key]) => key !== "owner")
      .map(([key, value]) => [key, ArrayBuffer.isView(value) ? store.digest(value) : value]))));
}
function locations(options) {
  const ctx = context(options);
  const dir = external(ctx, options.backup);
  const config = JSON.parse(fs.readFileSync(path.join(options.profile, "config.json"), "utf8").replace(/^\uFEFF/, ""));
  const game = config.games.find(g => g.id === "arknights");
  check(!files.inside(dir, options.profile) && (!game?.gamePath || !files.inside(dir, path.dirname(game.gamePath))) &&
    !files.inside(dir, path.dirname(ctx.data)) && fs.statSync(path.dirname(dir)).dev === fs.statSync(ctx.library).dev,
  "请在同一卷的安装目录、游戏和配置目录以外指定备份");
  return { ...ctx, dir, plan: path.join(dir, "plan.json") };
}
function fileMap(rows) {
  return rows.map(r => [r.file.toLowerCase(), r.size, r.sha256]).sort(([a],[b]) => a.localeCompare(b));
}
function checkContents(dir, expected) {
  check(hash(fileMap(tree(dir))) === hash(fileMap(expected)), "文件内容已变化 " + dir);
}
function write(file, body) {
  fs.writeFileSync(file, JSON.stringify({ ...body, checksum: hash(body) }), { flag: "wx", flush: true });
}
function read(ctx) {
  files.assertNoLinks(ctx.plan);
  const { checksum, ...plan } = JSON.parse(fs.readFileSync(ctx.plan, "utf8"));
  check(hash(plan) === checksum && plan.library === ctx.library && plan.dir === ctx.dir && plan.data === ctx.data, "复核拆分清单");
  return plan;
}
function prepare(options) {
  const ctx = locations(options);
  check(!fs.existsSync(ctx.dir), "请使用全新的备份目录");
  fs.mkdirSync(ctx.dir);
  fs.mkdirSync(path.join(ctx.dir, "staged"));
  fs.mkdirSync(path.join(ctx.dir, "originals"));
  const profile = profileState(ctx, options);
  const mods = packageList(ctx);
  check(!mods.some(m => m.duplicate), "存在重复包名");
  const reserved = new Map(), changes = [];
  for (const m of mods) {
    const parent = path.dirname(m.dir);
    if (!reserved.has(parent)) reserved.set(parent, new Set());
    reserved.get(parent).add(split.cleanName(path.basename(m.dir)).toLowerCase());
  }
  const summary = { before: mods.length, enabled: mods.filter(m => !m.disabled).length, split: 0, splitEnabled: 0,
    items: 0, enabledItems: 0, resources: 0, raw: 0, covers: 0, bytes: 0, selections: 0 };
  snapshot(ctx, db => {
    const get = db.prepare("SELECT value FROM preferences WHERE owner=? AND field=?");
    for (const m of mods) {
      const managed = get.get(m.owner, files.BINDING_FIELD)?.value ?? null;
      const parts = split.partition(m.dir, managed);
      if (!parts.length) continue;
      const refs = profile.reasons(m).filter(reason => reason !== "hidden");
      check(!refs.length && !profile.approvals, "需先处理外部引用 " + m.name + " " + refs.join(","));
      const p = preferences(db, m.owner);
      const keys = selection.normalize(JSON.parse(p["arknights-bundles"] || "null"));
      const source = split.cleanName(path.basename(m.dir));
      const display = source.replace(/（本地导入(?:·([^）]+))?）$/u, (_, variant) => variant ? "（" + variant + "）" : "");
      const children = split.planParts(m.dir, parts, {
        source: display, keys, reserved: reserved.get(path.dirname(m.dir)),
        occupied: dir => split.occupied(db, store.owner(dir, ctx.data)),
      });
      const inventory = tree(m.dir);
      const byName = new Map(inventory.map(item => [item.file.toLowerCase(), item]));
      const saved = "arknights-split/" + store.digest(ctx.dir + "/" + m.owner);
      check(!split.occupied(db, saved), "已有同名归档");
      const change = { name: m.name, owner: m.owner, source, saved, inventory, original: ownerHash(db, m.owner), parts: [] };
      const cover = p.selection && p.selection !== ":custom" ? byName.get(p.selection.toLowerCase()) : null;
      if (cover) summary.covers++;
      if (keys) summary.selections++;
      const docs = inventory.filter(row => /^(?:readme|licen[cs]e|copying)(?:\.|$)/i.test(row.file));
      if (cover && files.ignored(cover.file)) docs.push(cover);
      const seen = new Set();
      for (const part of children) {
        const name = m.name.split("/")[0] + "/" + part.folder;
        const to = child(ctx.library, name);
        const target = store.owner(to, ctx.data);
        const id = store.digest(target);
        const location = child(ctx.dir, "staged/" + id);
        const list = part.entries.map(entry => {
          const key = entry.file.toLowerCase();
          check(byName.has(key) && !seen.has(key), "重复或缺失资源 " + key);
          seen.add(key);
          return byName.get(key);
        });
        const expected = list.concat(docs);
        split.materialize(m.dir, location, part, docs.map(d => d.file));
        checkContents(location, expected);
        change.parts.push({ ...part, name, owner: target, expected, id });
        summary.items++;
        if (!files.DISABLED.test(part.folder)) summary.enabledItems++;
        if (part.raw) summary.raw++;
        summary.resources += list.length;
        summary.bytes += list.reduce((n, item) => n + item.size, 0);
      }
      changes.push(change);
      summary.split++;
      if (!m.disabled) summary.splitEnabled++;
    }
  });
  summary.after = summary.before - summary.split + summary.items;
  summary.activeAfter = summary.enabled - summary.splitEnabled + summary.enabledItems;
  const plan = { data: ctx.data, library: ctx.library, dir: ctx.dir, profile: profile.signature, before: stamp(mods), changes, summary };
  write(ctx.plan, plan);
  return { ...summary, checksum: hash(plan) };
}

function move(from, to, moved) {
  files.assertNoLinks(from);
  files.assertNoLinks(to);
  check(fs.statSync(from).isDirectory() && !fs.existsSync(to), "目录发生变化 " + to);
  fs.renameSync(from, to);
  moved.push([from, to]);
}
function verifyPart(ctx, db, part) {
  const dir = child(ctx.library, part.name);
  check(store.owner(dir, ctx.data) === part.owner, "所有者发生变化");
  check(store.get(part.owner, files.BINDING_FIELD) === part.managed, "绑定发生变化 " + part.name);
  const report = files.inspect(dir);
  if (part.raw) check(report.bundles.length === 1 && !report.resources.length, "原始 AB 不唯一");
  else {
    check(!report.bundles.length && report.identities.length === part.entries.length &&
      report.identities.every(row => row.bundle === part.bundle), "拆分后资源不符 " + part.name);
    check(JSON.stringify(selection.getSelection(dir)) === JSON.stringify(part.keys), "启用项发生变化");
    if (!files.DISABLED.test(part.folder)) files.assertLoadable(dir);
  }
}
function transfer(options, undo) {
  const ctx = locations(options), plan = read(ctx);
  check(options.checksum === hash(plan), "请核对原始清单摘要");
  const receipt = path.join(ctx.dir, "published.json");
  const saved = undo ? JSON.parse(fs.readFileSync(receipt, "utf8")) : null;
  if (undo) check(saved.checksum === hash({ owners: saved.owners, after: saved.after }), "恢复清单不匹配");
  else check(!fs.existsSync(receipt), "已执行过此清单");
  const moved = [];
  return withStore(ctx, db => {
    const profile = profileState(ctx, options);
    check(profile.signature === plan.profile && stamp(packageList(ctx)) === (undo ? saved.after : plan.before), "配置、目录或开关已变化");
    const owners = {};
    try {
      store.transaction(() => {
        for (const change of plan.changes) {
          const source = child(ctx.library, change.name);
          const archive = child(ctx.dir, "originals/" + store.digest(change.owner));
          check(store.owner(source, ctx.data) === change.owner && ownerHash(db, undo ? change.saved : change.owner) === change.original,
            "原包记录已变化 " + change.name);
          checkContents(undo ? archive : source, change.inventory);
          const prefs = preferences(db, undo ? change.saved : change.owner);
          if (!undo) {
            move(source, archive, moved);
            split.archiveOwner(db, change.owner, change.saved);
          }
          for (const part of change.parts) {
            const dir = child(ctx.library, part.name);
            const staged = child(ctx.dir, "staged/" + part.id);
            check(store.owner(dir, ctx.data) === part.owner && path.dirname(dir) === path.dirname(source), "目标路径不匹配");
            checkContents(undo ? dir : staged, part.expected);
            if (undo) {
              check(ownerHash(db, part.owner, true) === saved.owners[part.owner], "拆分项资料已编辑 " + part.name);
              move(dir, staged, moved);
              for (const table of tables) db.prepare("DELETE FROM " + table + " WHERE owner=?").run(part.owner);
            } else {
              check(!split.occupied(db, part.owner), "目标已占用 " + part.name);
              move(staged, dir, moved);
              split.writePart(part.owner, part, prefs, { source: change.source, saved: change.saved });
              db.prepare("INSERT INTO archive SELECT ?,name,hash,created FROM archive WHERE owner=? AND name='tags.json'").run(part.owner, change.saved);
              verifyPart(ctx, db, part);
              owners[part.owner] = ownerHash(db, part.owner, true);
            }
          }
          if (undo) {
            move(archive, source, moved);
            split.archiveOwner(db, change.saved, change.owner);
          }
        }
        const mods = packageList(ctx);
        check(profileState(ctx, options).signature === plan.profile && !mods.some(m => m.duplicate), "配置或名称已变化");
        if (undo) check(stamp(mods) === plan.before, "回退后目录不匹配");
        else {
          check(mods.length === plan.summary.after && mods.filter(m => !m.disabled).length === plan.summary.activeAfter, "迁移后数量异常");
          write(receipt, { owners, after: stamp(mods) });
        }
      });
    } catch (error) {
      for (const [from, to] of moved.reverse()) fs.renameSync(to, from);
      throw error;
    }
    return { restored: undo, moved: moved.length, ...plan.summary };
  });
}

module.exports = { prepare, apply: options => transfer(options, false), rollback: options => transfer(options, true) };
if (require.main === module) {
  const [mode, ...args] = process.argv.slice(2);
  const { values } = parseArgs({ args, options: Object.fromEntries(["data", "library", "profile", "backup", "checksum"].map(name => [name, { type: "string" }])) });
  check(Object.hasOwn(module.exports, mode), "请选择 prepare、apply 或 rollback");
  console.log(JSON.stringify(module.exports[mode](values)));
}
