"use strict";

// Use arknights-library.ps1 -MetadataOnly. No directory or resource mutations.
// The only writable database field is the hash-bound presentation rule. It is
// deliberately separate from editable metadata, bindings, source and previews.
const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");
const { parseArgs } = require("node:util");
const { context, external, packageList, snapshot, withStore } = require("./arknights-library.cjs");
const store = require("../app/src/main/mods/store.cjs");
const labels = require("../app/src/main/mods/arknights-import-labels.cjs");
const { classifySubjects } = require("../app/src/main/games/arknights/content-types.cjs");
const { characterNameMap } = require("../runtime-resources/games/arknights/character-config.json");
const operators = new Set(characterNameMap.pairs.filter(item => [item.en, ...item.aliases || []].some(s => /^char_\d+_[a-z0-9]+$/i.test(s)))
  .flatMap(item => [item.zh, item.en, ...item.aliases || []]).filter(Boolean).map(s => s.toLowerCase()));
const hash = value => store.digest(JSON.stringify(value));
const read = file => JSON.parse(fs.readFileSync(file, "utf8").replace(/^\uFEFF/, ""));
const fail = message => { throw Error(message); };
const format = "arknights-import-labels-v1";

function receipts(base = path.resolve(__dirname, "../backups")) {
  const index = new Map();
  function add(name, record) {
    if (index.has(name)) fail("重复的导入凭据 " + name);
    index.set(name, record);
  }
  for (const row of read(path.join(base, "arknights-mod-cleanup-20261114/rename-plan.json"))) {
    add(row.character + "/" + row.newName, { batch: labels.COLLECTION, hashes: row.metadataHashes });
  }
  const local = path.join(base, "arknights-import-20261114");
  const installed = new Map(fs.readFileSync(path.join(local, "apply-journal.jsonl"), "utf8")
    .split(/\r?\n/).filter(Boolean).map(line => JSON.parse(line)).filter(r => r.event === "imported").map(r => [r.id, r.path]));
  for (const row of read(path.join(local, "import-plan.json"))) {
    if (installed.get(row.id) !== row.target) continue;
    add(row.character + "/" + row.name, { ...row, batch: labels.LOCAL });
  }
  return index;
}

function confirms(record, author, pref, conversion) {
  const q = author.qaqm;
  if (record?.batch !== q.batchId) return false;
  if (record.batch === labels.COLLECTION) {
    const hashes = record.hashes;
    return hashes?.["tags.json"] === pref.tagsSource &&
      hashes[".qaqr-source.json"] === store.digest(pref["arknights-source"] || "") &&
      hashes[".qaqr-conversion.json"] === store.digest(pref.conversion || "");
  }
  if (record.pending) return !!record.raw && record.raw.file === q.sourceFile &&
    record.raw.sha256 === q.sourceSha256 && record.pendingReason === q.importIssue;
  if (!record.resources?.length || !conversion?.plans?.length || record.sectionId !== q.appearanceSectionId) return false;
  const selected = conversion.selectedIds && new Set(conversion.selectedIds);
  const plans = conversion.plans.filter(p => !selected || selected.has(p.id));
  const resources = new Map(record.resources.map(item => [item.file, item.sha256]));
  return resources.size === plans.length && plans.every(item => item.sha256 && resources.get(item.target) === item.sha256);
}

function resourcesOf(value) {
  if (!value) return [];
  const data = JSON.parse(value);
  if (data.schemaVersion === 1) return data.resources;
  if (data.schemaVersion !== 2) fail("未知的绑定版本");
  return data.documents.flatMap(doc => {
    const parent = path.posix.dirname(doc.relative);
    return JSON.parse(doc.content).resources.map(item => ({ ...item, file: path.posix.join(parent, item.file) }));
  });
}
function category(resources, character, author) {
  // Count a package once even when it replaces many game bundles.
  const list = resources.map(r => ({ resource: r.target, bundle: r.bundle, relative: r.file }));
  const loose = author.qaqm?.sourceFile;
  if (!list.length && loose) list.push({ resource: loose, relative: loose });
  const groups = new Set(classifySubjects(list, operators.has(character.toLowerCase())).map(s => s.category));
  return groups.size > 1 ? "mixed" : [...groups][0] || "other";
}
function inspect(ctx, db, proof) {
  if (!db) fail("未找到管理器数据库");
  const packs = packageList(ctx);
  const get = db.prepare(`SELECT field,value FROM preferences WHERE owner=? AND field IN
    ('metadata','tagsSource','conversion','arknights-source','arknights-import-owned','arknights-bindings',?)`);
  const archived = db.prepare(`SELECT b.bytes FROM archive a JOIN blobs b ON b.hash=a.hash
    WHERE a.owner=? AND a.name='tags.json' AND a.hash=?`);
  const occupied = new Map(), entries = [], skipped = {}, groups = {}, samples = [];
  const stats = { packages: packs.length, disabled: 0, affected: 0, tagLists: 0, tags: 0, notes: 0, titles: 0, titleCollisions: 0 };
  const skip = reason => { skipped[reason] = (skipped[reason] || 0) + 1; };
  const aliases = db.prepare("SELECT value FROM preferences WHERE owner=? AND field='metadata'");
  for (const pack of packs) {
    if (pack.disabled) stats.disabled++;
    const character = path.dirname(pack.dir);
    if (!occupied.has(character)) occupied.set(character, new Set());
    const names = occupied.get(character);
    names.add(labels.folderName(pack.dir).toLowerCase());
    const user = JSON.parse(aliases.get(pack.owner)?.value || "{}");
    const alias = user.displayName;
    if (typeof alias === "string") names.add(alias.toLowerCase());
  }
  for (const pack of packs) {
    if (pack.duplicate) fail("存在重复的 Mod 所有者 " + pack.name);
    if (fs.lstatSync(path.join(pack.dir, "tags.json"), { throwIfNoEntry: false })) { skip("physicalMetadata"); continue; }
    const pref = Object.fromEntries(get.all(pack.owner, labels.FIELD).map(row => [row.field, row.value]));
    if (pref[labels.FIELD] != null) { skip("alreadyManaged"); continue; }
    const name = labels.folderName(pack.dir), character = path.basename(path.dirname(pack.dir));
    const record = proof.get(character + "/" + name);
    if (!record || !pref.tagsSource) { skip("noReceipt"); continue; }
    const row = archived.get(pack.owner, pref.tagsSource);
    if (!row) { skip("noArchive"); continue; }
    const raw = zlib.inflateRawSync(row.bytes);
    if (store.digest(raw) !== pref.tagsSource) fail("标签归档校验失败 " + pack.name);
    const author = JSON.parse(raw);
    const conversion = JSON.parse(pref.conversion || "null");
    if (!labels.knownBatch(author) || !confirms(record, author, pref, conversion)) { skip("unconfirmed"); continue; }
    const metadata = JSON.parse(pref.metadata || "{}");
    const resources = resourcesOf(pref["arknights-bindings"]);
    const rule = labels.decide({
      author, metadata, name, originalName: record.name, pending: !!record.pending, sourceHash: pref.tagsSource,
      source: JSON.parse(pref["arknights-source"] || "null"), ownership: JSON.parse(pref["arknights-import-owned"] || "null"),
      conversion, resources
    });
    if (!rule) { skip("manualOrUnconfirmed"); continue; }
    const names = occupied.get(path.dirname(pack.dir));
    if (rule.displayName && names.has(rule.displayName.toLowerCase())) {
      stats.titleCollisions++;
      delete rule.displayName;
      rule.collision = true;
      if (!rule.hideTags && !rule.hideNotes) { skip("collision"); continue; }
    }
    if (rule.displayName) names.add(rule.displayName.toLowerCase());
    const group = category(resources, character, author);
    groups[group] = (groups[group] || 0) + 1;
    stats.affected++;
    if (rule.hideTags) { stats.tagLists++; stats.tags += author.tags.length; }
    if (rule.hideNotes) stats.notes++;
    if (rule.displayName) stats.titles++;
    const title = rule.displayName || name;
    if (samples.length < 8 && (name.includes("图集 74") || !samples.some(s => s.group === group && s.batch === record.batch))) {
      samples.push({ group, batch: record.batch, before: name, after: title, hiddenTags: rule.hideTags ? author.tags.length : 0,
        hiddenNote: !!rule.hideNotes });
    }
    entries.push({ owner: pack.owner, folder: pack.name, batch: record.batch, group, rule,
      guard: hash([pref.tagsSource, pref.metadata, pref.conversion, pref["arknights-source"], pref["arknights-import-owned"], pref["arknights-bindings"]]) });
  }
  const plan = { format, data: ctx.data, library: ctx.library, inventory: hash(packs.map(m => [m.owner, m.name, m.disabled])),
    stats, groups, skipped, samples, entries };
  return { ...plan, checksum: hash(plan) };
}
function audit(options) {
  const ctx = context(options);
  const proof = receipts(options.receipts);
  return snapshot(ctx, db => inspect(ctx, db, proof));
}

function checkPlan(ctx, plan, undo) {
  const { checksum, ...body } = plan;
  if (body.format !== format || body.data !== ctx.data || body.library !== ctx.library ||
      hash(body) !== checksum || body.entries.length !== body.stats.affected) fail("预检清单与所选数据库不匹配");
  // Rollback only removes exact matching rule rows. Toggling a Mod or adding
  // another one afterward must not prevent restoring the previous presentation.
  if (undo) return;
  const packs = packageList(ctx);
  if (hash(packs.map(m => [m.owner, m.name, m.disabled])) !== body.inventory) fail("预检后包名、位置或启用状态已改变");
}
function maintain(options, undo) {
  const ctx = context(options);
  if (!fs.existsSync(ctx.db)) fail("未找到管理器数据库");
  const plan = read(external(ctx, options.plan)), backup = external(ctx, options.backup);
  checkPlan(ctx, plan, undo);
  if (!plan.entries.length) return { changed: 0 };
  // These are new rows only. The original tags document, its archive pointer
  // and any user overrides remain in place, even after a successful migration.
  const recovery = { format, plan: plan.checksum, field: labels.FIELD,
    rows: plan.entries.map(row => [row.owner, null, JSON.stringify(row.rule)]) };
  if (undo && !fs.existsSync(backup)) fail("恢复记录不存在");
  if (!undo && fs.existsSync(backup)) fail("恢复记录已存在，请换用新路径");
  return withStore(ctx, db => store.transaction(() => {
    if (!undo) {
      const current = inspect(ctx, db, receipts(options.receipts));
      if (current.checksum !== plan.checksum) fail("导入凭据、绑定或用户修改已变化，请重新预检");
      fs.writeFileSync(backup, JSON.stringify({ ...recovery, checksum: hash(recovery) }), { flag: "wx", flush: true });
    }
    const { checksum, ...saved } = read(backup);
    if (checksum !== hash(saved) || checksum !== hash(recovery)) fail("恢复记录校验失败");
    const rows = saved.rows;
    const before = db.prepare("SELECT total_changes() AS n").get().n;
    const insert = db.prepare("INSERT INTO preferences(owner,field,value) VALUES (?,?,?)");
    const remove = db.prepare("DELETE FROM preferences WHERE owner=? AND field=? AND value=?");
    for (const [owner, , value] of rows) {
      const result = (undo ? remove : insert).run(owner, labels.FIELD, value);
      if (result.changes !== 1) fail("存在更新的显示设置，已取消整批操作 " + owner);
    }
    if (db.prepare("SELECT total_changes() AS n").get().n - before !== rows.length) fail("出现预期外的写入");
    for (const [owner, , value] of rows) {
      if (store.get(owner, labels.FIELD) !== (undo ? undefined : value)) fail("显示设置回读失败 " + owner);
    }
    checkPlan(ctx, plan, undo);
    return { changed: rows.length, field: labels.FIELD, checksum: plan.checksum, restored: undo };
  }));
}
const apply = options => maintain(options, false);
const rollback = options => maintain(options, true);
module.exports = { audit, apply, rollback };

if (require.main === module) {
  try {
    const [mode, ...args] = process.argv.slice(2);
    const { values } = parseArgs({ args, options: Object.fromEntries(["data","library","plan","backup","receipts"].map(k => [k, { type: "string" }])) });
    if (mode === "audit") {
      const report = audit(values);
      if (values.plan) fs.writeFileSync(external(report, values.plan), JSON.stringify(report), { flag: "wx" });
      const { stats, groups, skipped, samples, checksum } = report;
      console.log(JSON.stringify({ stats, groups, skipped, samples, checksum }, null, 2));
    } else if (mode === "apply" || mode === "rollback") {
      console.log(JSON.stringify((mode === "apply" ? apply : rollback)(values)));
    } else fail("请选择 audit、apply 或 rollback");
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
