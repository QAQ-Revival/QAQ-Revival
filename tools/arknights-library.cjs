"use strict";

// Explicit, offline maintenance. Nothing in the manager's startup imports this tool.
// audit --data <.../data> [--library <Mods>] [--plan <new.json>]
// apply|rollback --data <.../data> [--library <Mods>] --plan <json> --backup <recovery.sqlite>
// audit only opens an isolated copy of the DB and its WAL. apply/rollback require
// an explicitly supplied plan, an external backup and a stopped manager.
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { DatabaseSync } = require("node:sqlite");
const files = require("../app/src/main/games/arknights/files.cjs");
const store = require("../app/src/main/mods/store.cjs");
const layout = require("../app/src/main/games/arknights/layout.cjs");
const { digest } = store;
const crypto = require("node:crypto");
const key = files.BINDING_FIELD;
const slash = name => name.replaceAll("\\", "/");
const relative = (root, name) => slash(path.relative(root, name));
const hash = value => digest(JSON.stringify(value));
const invalid = reason => { throw Error(reason); };
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const json = bytes => JSON.parse(bytes.toString("utf8").replace(/^\uFEFF/, ""));
const plain = value => value && typeof value === "object" && !Array.isArray(value);
const DOCUMENT = /^(?:readme(?:[._ -].*)?|[^\\/]*(?:说明|必读|须知|看两眼)[^\\/]*)\.(?:md|txt)$/i;
const RIGHTS = /版权|作者|授权|侵权|许可|禁止|严禁|不得|勿传|外传|转载|商用|盈利|倒卖|搬运|署名|制作[:：]|制作人|\bby\s+|来源|归属|著作|保留权利|copyright|licen[cs]e|redistribut|commercial|permission|all rights|credit|author|\bSPDX\b|©/i;
const SIDE = /^(?:\.qaqr-(?:resources|conversion|source|import-owned|preview)\.json|tags\.json|preview\.png)$/i;
const LOG = /^(?:\.qaqr-retired[^/]*\/repair-log|\.qaqr-provenance\/[^/]+\/origins)\.json$/i;
const PROVENANCE = /^\.qaqr-provenance\/[^/]+\/documents\/[^/]+\/(?:\.qaqr-(?:conversion|resources|source|import-owned)\.json(?:\.snapshot)?|tags\.json)$/i;

function safeFile(root, name) {
  if (!name || /[\\:\0-\x1f]/.test(name) || name.split("/").some(part => !part || /^\.\.?$|[. ]$/.test(part))) invalid("非法相对路径");
  const file = path.join(root, name);
  if (!files.inside(file, root)) invalid("超出目标目录");
  return file;
}
function signature(file) {
  const st = fs.lstatSync(file, { bigint: true, throwIfNoEntry: false });
  if (!st) return "";
  if (!st.isFile()) invalid("数据库路径包含链接或目录");
  return [st.dev, st.ino, st.size, st.mtimeNs, st.ctimeNs].join("/");
}
function context({ data, library }) {
  if (!data || !path.isAbsolute(data) || library && !path.isAbsolute(library)) invalid("请输入 data 和 Mods 的绝对路径");
  data = path.resolve(data);
  library = path.resolve(library || path.join(data, "Arknights/Mods"));
  const db = path.join(data, "Manager/mods.sqlite");
  if (!fs.statSync(data).isDirectory()) invalid("数据目录不存在");
  files.assertNoLinks(library);
  files.assertNoLinks(db);
  if (!fs.statSync(library).isDirectory() || files.inside(db, library)) invalid("请核对 Mod 目录");
  return { data, library, db };
}
function external(ctx, file) {
  if (!file || !path.isAbsolute(file)) invalid("需要独立的绝对输出路径");
  const resolved = path.resolve(file);
  files.assertNoLinks(resolved);
  if (files.inside(resolved, ctx.data) || files.inside(resolved, ctx.library)) invalid("输出必须位于数据目录和 Mod 库之外");
  return resolved;
}
function snapshot(ctx, action) {
  const inputs = [ctx.db, ctx.db + "-wal", ctx.db + "-journal"];
  const stamp = () => inputs.map(signature);
  const before = stamp();
  if (before[2] || (!before[0] && before[1])) invalid("数据库存在待处理的日志");
  if (!before[0]) return action(null);
  const base = external(ctx, path.resolve(process.env.QAQR_USER_DATA || os.tmpdir()));
  fs.mkdirSync(base, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(base, "ark-read-"));
  const copy = path.join(tmp, "mods.sqlite");
  let db;
  try {
    // Opening the original, even read-only, may create or update a shared
    // memory file. Rebuild that index in the private copy instead.
    fs.copyFileSync(ctx.db, copy);
    if (before[1]) fs.copyFileSync(inputs[1], copy + "-wal");
    if (hash(before) !== hash(stamp())) invalid("复制期间主库或 WAL 有变化，请重试");
    db = new DatabaseSync(copy);
    db.exec("PRAGMA query_only=ON");
    if (db.prepare("PRAGMA quick_check").get().quick_check !== "ok") invalid("数据库副本未通过完整性检查");
    return action(db);
  } finally {
    db?.close();
    if (path.dirname(tmp) === base && path.basename(tmp).startsWith("ark-read-")) fs.rmSync(tmp, { recursive: true, force: true });
  }
}
function preferences(db) {
  const query = db?.prepare("SELECT field,value FROM preferences WHERE owner=? ORDER BY field");
  return owner => Object.fromEntries((query?.all(owner) || []).map(row => [row.field, row.value]));
}
function packageList(ctx) {
  const packages = [], owners = new Set(), duplicates = new Set();
  const folders = dir => fs.readdirSync(dir, { withFileTypes: true }).filter(e => {
    if (e.isSymbolicLink()) invalid("拒绝目录链接 " + e.name);
    return e.isDirectory() && !e.name.startsWith(".");
  });
  // `name` is the folder below the library, `id` how presets and lists name the Mod.
  if (layout.current(ctx.library)) {
    for (const character of layout.characterFolders(ctx.library)) for (const version of layout.versions(character.root)) {
      const name = relative(ctx.library, version.path), dir = safeFile(ctx.library, name), owner = store.owner(dir, ctx.data);
      if (owners.has(owner)) duplicates.add(owner);
      owners.add(owner);
      packages.push({ name, id: character.name + "/" + version.modName, dir, owner, disabled: !version.enabled });
    }
  } else for (const character of folders(ctx.library)) {
    for (const entry of folders(path.join(ctx.library, character.name))) {
      const name = character.name + "/" + entry.name;
      const dir = safeFile(ctx.library, name);
      const owner = store.owner(dir, ctx.data);
      if (owners.has(owner)) duplicates.add(owner);
      owners.add(owner);
      packages.push({ name, dir, owner, disabled: files.DISABLED.test(entry.name) });
    }
  }
  return packages.sort((a,b) => compare(a.name,b.name)).map(item => ({ ...item, duplicate: duplicates.has(item.owner) }));
}
function scan(dir) {
  const listing = new Map(), candidates = [], images = [], references = new Set(), kept = [];
  const names = [];
  function visit(folder, active, depth) {
    if (depth > 32) invalid("目录过深");
    const entries = fs.readdirSync(folder, { withFileTypes: true });
    listing.set(folder, entries);
    for (const entry of entries) {
      const file = path.join(folder, entry.name), name = relative(dir, file);
      if (entry.isSymbolicLink()) invalid("拒绝文件链接 " + name);
      if (entry.isDirectory()) {
        visit(file, active && !files.ignored(entry.name) && !files.DISABLED.test(entry.name), depth + 1);
        continue;
      }
      if (!entry.isFile()) invalid("非常规文件 " + name);
      names.push(name);
      const root = depth === 0;
      if (root && SIDE.test(entry.name) || active && entry.name === files.RESOURCE_MANIFEST ||
          LOG.test(name) || PROVENANCE.test(name) || DOCUMENT.test(entry.name) && (active || name.includes(".qaqr-original-docs/"))) {
        candidates.push(name);
      } else if (/^(?:\.qaq[rm]|licen[cs]e|copying|notice|desktop\.ini|preview\.)/i.test(entry.name) ||
          /\.(txt|md)$/i.test(name) || name.startsWith(".")) {
        kept.push({ name, reason: /^(?:licen[cs]e|copying|notice)/i.test(entry.name) ? "rights" : "unclassified" });
      }
      if (active && !files.ignored(entry.name) && /\.png$/i.test(name)) images.push(name);
    }
  }
  visit(dir, true, 0);
  // Only text-like resources can name a companion document or texture.
  // Match the basename conservatively even for references in another folder.
  const labels = new Set(candidates.map(name => path.posix.basename(name).toLowerCase()));
  for (const name of names) {
    if (name.startsWith(".") || !/\.(?:atlas|ini|json|txt|lua|xml|csv|ya?ml|md|skel)$/i.test(name) || SIDE.test(path.posix.basename(name))) continue;
    const file = path.join(dir, name);
    if (fs.statSync(file).size > 32 * 1024 * 1024) invalid("无法完整检查引用 " + name);
    const text = fs.readFileSync(file).toString("utf8").toLowerCase();
    for (const label of labels) if (text.includes(label)) references.add(label);
  }
  return { listing, names, candidates, images, kept, references };
}

function validateProvenance(meta) {
  const src = meta[".qaqr-source.json"], marker = meta[".qaqr-import-owned.json"];
  const conversion = meta[".qaqr-conversion.json"];
  if (src && (src.schemaVersion !== 1 || !Array.isArray(src.groupIds))) invalid("来源记录格式不明");
  if (marker && (!marker.groupId || !src || !src.groupIds.includes(marker.groupId) ||
      marker.batch !== src.batch)) invalid("来源与导入所有权不一致");
  if (conversion && (!Array.isArray(conversion.plans) || !(conversion.schemaVersion === 1 || (conversion.success === true && Array.isArray(conversion.selectedIds) && conversion.baselineFingerprint)))) invalid("转换记录格式不明");
  if (src && conversion?.groupId && !src.groupIds.includes(conversion.groupId)) invalid("来源与转换组不一致");
}
function bindingHash(mod, plan) {
  return hash({
    files: plan.manifests.map(item => [slash(item.relative), digest(item.content)]),
    bindings: [...plan.bindings].map(([file, value]) => [relative(mod.dir, file), value])
  });
}
function analyze(mod, prefs, prove = false) {
  const { listing, candidates, images, references, kept, names } = scan(mod.dir);
  const binding = files.planBindings(mod.dir, { managed: prefs[key] ?? null, directoryEntries: listing });
  const meta = {}, changes = {}, items = [];
  let proof;
  const ignore = (name, reason) => kept.push({ name, reason });
  const read = name => fs.readFileSync(safeFile(mod.dir, name));
  const assign = (field, value) => {
    if (Object.hasOwn(prefs, field) && prefs[field] !== value && field !== key) invalid("已有记录冲突 " + field);
    if (prefs[field] !== value) changes[field] = value;
  };
  for (const name of candidates) {
    if (name.includes("/") || !SIDE.test(name) || !name.endsWith(".json") || name === files.RESOURCE_MANIFEST) continue;
    if (!plain(meta[name] = json(read(name)))) invalid("附加文件格式不明 " + name);
  }
  validateProvenance(meta);
  const selection = prefs.selection || meta[".qaqr-preview.json"]?.image;
  const selected = new Set([prefs.selection, meta[".qaqr-preview.json"]?.image].filter(Boolean).map(id => id.toLowerCase().replaceAll("\\","/")));
  const bindings = new Set([...binding.bindings].map(([file]) => file.toLowerCase()));
  if (binding.physical.length) assign(key, binding.value);
  for (const name of candidates.sort(compare)) {
    const file = safeFile(mod.dir, name);
    const base = path.posix.basename(name).toLowerCase();
    const physical = binding.physical.find(item => item.relative === path.normalize(name));
    if (physical && (bindings.has(file.toLowerCase()) || references.has(base))) invalid("清单同时是资源 " + name);
    if (bindings.has(file.toLowerCase()) || references.has(base) || selected.has(name.toLowerCase())) {
      ignore(name, "referenced");
      continue;
    }
    const stat = fs.statSync(file);
    if (stat.size > 32 * 1024 * 1024) { ignore(name, "size"); continue; }
    const bytes = read(name);
    const sha256 = digest(bytes);
    let kind;
    if (physical) {
      if (!Buffer.from(physical.content).equals(bytes)) invalid("清单编码或版本已改变 " + name);
      kind = "bindings";
    } else if (LOG.test(name)) {
      if (!Array.isArray(json(bytes))) { ignore(name, "unknown-history"); continue; }
      kind = "history";
    } else if (PROVENANCE.test(name)) {
      kind = "history";
    } else if (name === "tags.json") {
      if (!bytes.equals(Buffer.from(bytes.toString("utf8"))) || bytes.toString("utf8").startsWith("\uFEFF")) {
        ignore(name, "encoding");
        continue;
      }
      assign("tagsSource", sha256);
      kind = "tags";
    } else if (name === ".qaqr-preview.json") {
      const legacy = meta[name];
      if (legacy.version !== 1 || typeof legacy.image !== "string" || !names.includes(legacy.image)) {
        ignore(name, "unknown-selection");
        continue;
      }
      if (!prefs.selection) assign("selection", legacy.image);
      kind = "selection";
    } else if (name === ".qaqr-conversion.json") {
      if (prefs.conversion && hash(json(prefs.conversion)) !== hash(meta[name])) invalid("转换记录冲突");
      if (!prefs.conversion) assign("conversion", bytes.toString("utf8"));
      kind = "conversion";
    } else if (name === ".qaqr-source.json" || name === ".qaqr-import-owned.json") {
      // The full source and ownership documents remain queryable under
      // the package owner as well as byte-for-byte in archive.
      const source = name === ".qaqr-source.json";
      const field = source ? "arknights-source" : "arknights-import-owned";
      if (prefs[field] && hash(json(prefs[field])) !== hash(meta[name])) invalid("来源或所有权记录冲突");
      if (!prefs[field]) assign(field, bytes.toString("utf8"));
      kind = source ? "source" : "ownership";
    } else if (name === "preview.png") {
      // A name or an ownership marker alone cannot prove a user picture is disposable.
      const duplicate = images.find(other => fs.statSync(path.join(mod.dir, other)).size === stat.size && digest(read(other)) === sha256);
      if (!duplicate) {
        const generated = meta[".qaqr-source.json"]?.previewSha256 === sha256 ||
          meta[".qaqr-conversion.json"]?.previewSha256 === sha256;
        if (generated && selection === ":custom" && prefs.image?.length && typeof prefs.arknightsPreview === "number") {
          items.push({ name, kind: "generated-preview", sha256, size: stat.size });
          continue;
        }
        const replaced = selection === ":custom" && !!prefs.image?.length && typeof prefs.arknightsPreview === "number";
        if (prove && replaced && !prefs.previewPicked && meta[".qaqr-import-owned.json"]?.batch === "20261025" &&
            !meta[".qaqr-preview.json"] && bytes.length >= 24 && bytes.subarray(1,4).toString() === "PNG" &&
            Math.max(bytes.readUInt32BE(16), bytes.readUInt32BE(20)) === 900) {
          const sources = images.filter(n => bindings.has(path.join(mod.dir, n).toLowerCase()) && !/\[alpha\]|_alpha\.png/i.test(n));
          sources.sort((a,b) => Number(/dyn_illust/i.test(b)) - Number(/dyn_illust/i.test(a)));
          proof = { dir: mod.dir, sha256, sources };
        }
        kept.push({ name, reason: "unique-preview", sha256, size: stat.size, generated, replaced });
        continue;
      }
      kind = "duplicate-preview";
      items.push({ name, kind, sha256, size: stat.size, duplicate });
      continue;
    } else if (DOCUMENT.test(base)) {
      let text;
      try { text = new TextDecoder("utf8", { fatal: true }).decode(bytes); }
      catch { ignore(name, "encoding"); continue; }
      if (RIGHTS.test(text)) { ignore(name, "rights"); continue; }
      if (text.includes("\0") || /^\s*[\[<{]/.test(text) || /(?:\.atlas|\.skel|\.png|\.ab)\b/i.test(text) ||
          (!name.includes(".qaqr-original-docs/") && files.RESOURCES.has(path.extname(base)) && !files.ignored(base))) {
        ignore(name, "possible-resource");
        continue;
      }
      kind = "documentation";
    } else { ignore(name, "unknown"); continue; }
    items.push({ name, kind, sha256, size: stat.size });
  }
  // An imported tags document is a fallback. User metadata, source links,
  // custom images and thumbnail selections are never overwritten.
  const entry = {
    name: mod.name, owner: mod.owner, disabled: mod.disabled,
    bindingCount: binding.bindings.size, bindings: bindingHash(mod, binding),
    preferences: hash(Object.entries(prefs).map(([k,v]) => [k,ArrayBuffer.isView(v) ? digest(v) : v])), changes: Object.fromEntries(Object.entries(changes).map(([k,v]) => [k,digest(v)])),
    items, kept: kept.sort((a,b) => compare(a.name,b.name))
  };
  return { entry, changes, proof };
}
function summarize(packages, conflicts) {
  const counts = {}, kept = {};
  let bytes = 0, bindings = 0, disabled = 0;
  for (const entry of packages) {
    if (entry.disabled) disabled++;
    bindings += entry.bindingCount;
    for (const item of entry.items) {
      counts[item.kind] = (counts[item.kind] || 0) + 1;
      bytes += item.size;
    }
    for (const item of entry.kept) kept[item.reason] = (kept[item.reason] || 0) + 1;
  }
  return { packages: packages.length, disabled, bindings, counts, bytes, kept, conflicts: conflicts.length };
}
function provePreviews(cases) {
  if (!cases.length) return;
  const python = process.env.QAQR_PYTHON || path.resolve(__dirname, "../.cache/python312/python.exe");
  const packages = path.resolve(__dirname, "../native/arknights-tools/.cache/packages");
  const result = require("node:child_process").spawnSync(python, ["-B", "-X", "utf8", path.join(__dirname, "arknights-library-pixels.py")], {
    windowsHide: true, encoding: "utf8", env: { ...process.env, PYTHONPATH: packages },
    input: JSON.stringify(cases.map(c => c.proof)), maxBuffer: 8 * 1024 * 1024
  });
  if (result.error || result.status !== 0) invalid(result.error?.message || result.stderr || "预览图校验失败");
  const verified = JSON.parse(result.stdout);
  if (verified.length !== cases.length) invalid("预览图验证结果不完整");
  for (const [i, source] of verified.entries()) {
    if (!source) continue;
    const { entry, proof } = cases[i];
    if (!proof.sources.includes(source.name)) invalid("图片来源不在资源内");
    const index = entry.kept.findIndex(record => record.name === "preview.png");
    const [old] = entry.kept.splice(index, 1);
    entry.items.push({ name: old.name, kind: "verified-thumbnail", size: old.size, sha256: old.sha256, source });
  }
}
function audit(options) {
  const ctx = context(options);
  return snapshot(ctx, db => {
    const current = preferences(db);
    const packages = [], conflicts = [], cases = [];
    for (const mod of packageList(ctx)) {
      try {
        if (mod.duplicate) invalid("启停目录或名称共享同一个所有者");
        const original = store.location(mod.dir, ctx.data);
        if (original !== mod.owner && Object.keys(current(original)).length) invalid("停用目录有独立的旧记录");
        const { entry, proof } = analyze(mod, current(mod.owner), true);
        if (proof) cases.push({ entry, proof });
        packages.push(entry);
      } catch (error) { conflicts.push({ name: mod.name, reason: error.message }); }
    }
    provePreviews(cases);
    const plan = { schema: 1, data: ctx.data, library: ctx.library, summary: summarize(packages, conflicts), packages, conflicts };
    return { ...plan, checksum: hash(plan) };
  });
}
function main(args) {
  const [mode, ...rest] = args;
  const options = {};
  for (let i=0; i<rest.length; i+=2) {
    if (!/^--(?:data|library|plan|backup)$/.test(rest[i]) || !rest[i+1]) invalid("参数不完整");
    options[rest[i].slice(2)] = rest[i+1];
  }
  if (mode === "audit") {
    const result = audit(options);
    if (options.plan) fs.writeFileSync(external(result, options.plan), JSON.stringify(result), { flag: "wx" });
    console.log(JSON.stringify({ ...result.summary, checksum: result.checksum, examples: result.conflicts.slice(0,5) }));
    return;
  }
  if (!["apply","rollback"].includes(mode)) invalid("请选择 audit、apply 或 rollback");
  console.log(JSON.stringify((mode === "apply" ? apply : rollback)(options)));
}

function validatePlan(ctx, plan) {
  const { checksum, ...body } = plan;
  if (plan.schema !== 1 || plan.data !== ctx.data || plan.library !== ctx.library || hash(body) !== checksum) invalid("预检清单校验失败或路径不一致");
  if (plan.conflicts.length) invalid("预检仍有冲突，不能执行迁移");
  const mods = packageList(ctx);
  if (plan.packages.length !== mods.length) invalid("包数量变化");
  mods.forEach((mod, i) => {
    const entry = plan.packages[i];
    if (mod.duplicate || entry.owner !== mod.owner || entry.name !== mod.name || entry.disabled !== mod.disabled) invalid("包名、所有者或启用状态变化 " + mod.name);
  });
  return mods;
}
function withStore(ctx, action) {
  if (store.connectedRoot()) invalid("当前进程的管理器数据库连接尚未关闭");
  if (["-wal", "-shm", "-journal"].some(suffix => fs.existsSync(ctx.db + suffix))) {
    invalid("检测到数据库日志或共享连接。请正常退出管理器，不要删除 WAL 文件");
  }
  const previous = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = ctx.data;
  try {
    const db = store.database();
    db.exec("PRAGMA busy_timeout=1000; PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT");
    return action(db);
  } finally {
    store.close();
    if (previous === undefined) delete process.env.QAQR_DATA_DIR;
    else process.env.QAQR_DATA_DIR = previous;
  }
}
function input(mod, item) {
  const file = safeFile(mod.dir, item.name);
  files.assertNoLinks(file);
  const st = fs.lstatSync(file);
  if (!st.isFile() || st.size !== item.size) invalid("文件状态变化 " + file);
  const bytes = fs.readFileSync(file);
  if (digest(bytes) !== item.sha256) invalid("内容变化 " + file);
  return bytes;
}
function backupBytes(backup) {
  const statement = backup.prepare("SELECT content FROM objects WHERE sha=?");
  return item => {
    const raw = statement.get(item.sha256)?.content;
    if (!raw || raw.byteLength !== item.size || digest(raw) !== item.sha256) invalid("备份校验失败 " + item.name);
    return raw;
  };
}
function makeBackup(file, db, plan, mods) {
  // Refuse to reuse an old backup or to overwrite a user's file.
  fs.closeSync(fs.openSync(file, "wx"));
  const backup = new DatabaseSync(file);
  try {
    backup.exec(`PRAGMA synchronous=FULL;
      CREATE TABLE objects(sha TEXT PRIMARY KEY, content BLOB NOT NULL);
      CREATE TABLE metadata(owner TEXT PRIMARY KEY, previous TEXT NOT NULL, changes TEXT NOT NULL);
      CREATE TABLE recovery(plan TEXT NOT NULL, checksum TEXT NOT NULL);
      BEGIN IMMEDIATE`);
    const add = backup.prepare("INSERT OR IGNORE INTO objects VALUES(?,?)");
    const meta = backup.prepare("INSERT INTO metadata VALUES(?,?,?)");
    const current = preferences(db);
    const sum = crypto.createHash("sha256").update(plan.checksum);
    const cases = [], checked = [];
    for (const mod of mods) {
      const prefs = current(mod.owner);
      const { entry, changes, proof } = analyze(mod, prefs, true);
      checked.push(entry);
      if (proof) cases.push({ entry, proof });
      const previous = Object.fromEntries(Object.keys(changes).map(field => [field, prefs[field] ?? null]));
      const before = JSON.stringify(previous), next = JSON.stringify(changes);
      sum.update(hash([mod.owner, before, next]));
      meta.run(mod.owner, before, next);
    }
    provePreviews(cases);
    for (const [i, entry] of checked.entries()) {
      if (hash(entry) !== hash(plan.packages[i])) invalid("预检后内容或偏好变化 " + entry.name);
      for (const item of entry.items) add.run(item.sha256, input(mods[i], item));
    }
    backup.prepare("INSERT INTO recovery VALUES(?,?)").run(JSON.stringify(plan), sum.digest("hex"));
    backup.exec("COMMIT");
  } finally { backup.close(); }
}
function checkedBackup(file, plan, action) {
  const backup = new DatabaseSync(file, { readOnly: true });
  try {
    backup.exec("PRAGMA query_only=ON; BEGIN");
    const info = backup.prepare("SELECT * FROM recovery").get();
    if (!info || info.plan !== JSON.stringify(plan)) invalid("恢复库与预检清单不匹配");
    const sum = crypto.createHash("sha256").update(plan.checksum);
    const raw = backupBytes(backup);
    const select = backup.prepare("SELECT * FROM metadata WHERE owner=?");
    for (const entry of plan.packages) {
      const meta = select.get(entry.owner);
      if (!meta) invalid("恢复库缺少所有者");
      sum.update(hash([entry.owner, meta.previous, meta.changes]));
      for (const item of entry.items) raw(item);
    }
    if (sum.digest("hex") !== info.checksum) invalid("备份数据库字段校验失败");
    return action({ raw, metadata: owner => {
      const row = select.get(owner);
      return { previous: JSON.parse(row.previous), changes: JSON.parse(row.changes) };
    } });
  } finally { backup.close(); }
}
function verify(ctx, plan) {
  const mods = validatePlan(ctx, plan);
  let bindings = 0;
  for (const [i, mod] of mods.entries()) {
    const listing = new Map();
    files.walk(mod.dir, { directoryEntries: listing, includeStats: false });
    const result = files.readBindings(mod.dir, { directoryEntries: listing, capture: true });
    if (bindingHash(mod, result) !== plan.packages[i].bindings) invalid("绑定变化 " + mod.name);
    bindings += result.bindings.size;
  }
  if (bindings !== plan.summary.bindings) invalid("绑定总数变化");
  return { packages: mods.length, disabled: plan.summary.disabled, enabled: mods.length - plan.summary.disabled, bindings };
}
function persist(plan, recovery) {
  store.transaction(() => {
    for (const entry of plan.packages) {
      const { previous, changes } = recovery.metadata(entry.owner);
      for (const [field, value] of Object.entries(previous)) {
        if ((store.get(entry.owner, field) ?? null) !== value) invalid("偏好已改变 " + entry.name);
      }
      for (const item of entry.items) {
        if (item.name === "preview.png") continue; // pixels already live in the independent recovery database
        const sha = store.archive(entry.owner, item.name, recovery.raw(item));
        if (sha !== item.sha256 || digest(store.loadBytes(sha)) !== sha) invalid("归档校验失败 " + entry.name);
      }
      for (const [field, value] of Object.entries(changes)) {
        store.set(entry.owner, field, value);
        if (store.get(entry.owner, field) !== value) invalid("数据库回读失败 " + entry.name);
      }
    }
  });
}
function removeVerified(mod, entry) {
  if (!entry.items.length) return 0;
  const listing = new Map();
  files.walk(mod.dir, { directoryEntries: listing, includeStats: false });
  const after = files.readBindings(mod.dir, { directoryEntries: listing, capture: true, virtualOnly: true });
  if (bindingHash(mod, after) !== entry.bindings) invalid("迁出前绑定不等价 " + mod.name);
  const dirs = new Set();
  for (const item of entry.items) {
    const file = safeFile(mod.dir, item.name);
    if (item.duplicate) input(mod, { ...item, name: item.duplicate });
    if (item.source) {
      const source = safeFile(mod.dir, item.source.name);
      files.assertNoLinks(source);
      if (digest(fs.readFileSync(source)) !== item.source.sha256) invalid("预览替代资源有变化 " + source);
    }
    input(mod, item);
    fs.unlinkSync(file);
    if (/^\.qaqr-(?:provenance|retired[^/]*|original-docs)\//i.test(item.name)) {
      for (let dir = path.dirname(file); dir !== mod.dir && files.inside(dir, mod.dir); dir = path.dirname(dir)) dirs.add(dir);
    }
  }
  for (const dir of [...dirs].sort((a,b) => b.length - a.length)) {
    files.assertNoLinks(dir);
    if (!fs.readdirSync(dir).length) fs.rmdirSync(dir);
  }
  return entry.items.length;
}

function restore(ctx, plan, recovery) {
  const mods = validatePlan(ctx, plan);
  const missing = [];
  // Preflight the entire batch. An externally edited file or database field
  // blocks the restore before any other package is touched.
  for (const [i, mod] of mods.entries()) {
    const entry = plan.packages[i];
    const { previous, changes } = recovery.metadata(entry.owner);
    for (const field of Object.keys(changes)) {
      const current = store.get(entry.owner, field) ?? null;
      if (current !== changes[field] && current !== previous[field]) invalid("回退会覆盖较新的数据库记录 " + entry.name);
    }
    for (const item of entry.items) {
      const pathName = safeFile(mod.dir, item.name);
      files.assertNoLinks(pathName);
      if (fs.existsSync(pathName)) input(mod, item);
      else missing.push([mod, item, pathName]);
    }
  }
  for (const [mod, item, file] of missing) {
    const bytes = recovery.raw(item);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes, { flag: "wx", flush: true });
    input(mod, item);
  }
  const verified = store.transaction(() => {
    for (const entry of plan.packages) {
      const { previous } = recovery.metadata(entry.owner);
      for (const [field, value] of Object.entries(previous)) store.set(entry.owner, field, value);
    }
    return verify(ctx, plan);
  });
  // Keep archive and its blobs for older snapshots and later recovery.
  return { ...verified, restored: missing.length };
}
function maintenance(options, undo) {
  const ctx = context(options);
  const planFile = external(ctx, options.plan);
  const backup = external(ctx, options.backup);
  if (backup === planFile) invalid("恢复库不能使用清单路径");
  const plan = json(fs.readFileSync(planFile));
  const mods = validatePlan(ctx, plan);
  if (!undo && fs.existsSync(backup)) invalid("请使用新的恢复库路径");
  if (undo && !fs.existsSync(backup)) invalid("恢复库不存在");
  return withStore(ctx, db => {
    if (!undo) makeBackup(backup, db, plan, mods);
    return checkedBackup(backup, plan, recovery => {
      if (undo) return restore(ctx, plan, recovery);
      persist(plan, recovery);
      let removed = 0;
      try {
        for (const [i, mod] of mods.entries()) removed += removeVerified(mod, plan.packages[i]);
        return { ...verify(ctx, plan), removed, checksum: plan.checksum };
      } catch (error) {
        try { restore(ctx, plan, recovery); }
        catch (rollbackError) { invalid(error.message + "，请使用恢复库核对。" + rollbackError.message); }
        throw error;
      }
    });
  });
}
function apply(options) { return maintenance(options, false); }
function rollback(options) { return maintenance(options, true); }
module.exports = { audit, apply, rollback, context, external, packageList, snapshot, withStore };
if (require.main === module) {
  try { main(process.argv.slice(2)); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
