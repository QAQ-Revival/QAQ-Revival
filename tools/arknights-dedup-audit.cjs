"use strict";

// No call to store.database(), even indirectly. The CLI opens a private
// copy of the manager DB + WAL and supplies each binding document explicitly.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const zlib = require("node:zlib");
const files = require("../app/src/main/games/arknights/files.cjs");
const selection = require("../app/src/main/games/arknights/bundle-selection.cjs");
const { logicalKey, groupResources } = require("../app/src/main/games/arknights/resource-groups.cjs");
const { digest, location } = require("../app/src/main/mods/store.cjs");
const labels = require("../app/src/main/mods/arknights-import-labels.cjs");
const { packageList, context, snapshot } = require("./arknights-library.cjs");
const { characterNameMap } = require("../runtime-resources/games/arknights/character-config.json");
const aliases = new Map();
for (const item of characterNameMap.pairs) {
  for (const name of [item.zh, item.en, ...(item.aliases || [])])
    if (name) aliases.set(name.toLowerCase(), item.zh.toLowerCase());
}
const lower = (name) => name.toLowerCase().replaceAll("\\", "/");
const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const hash = (rows) => digest(JSON.stringify(rows));
const format = "arknights-dedup-v1";
const fail = (text) => {
  throw Error(text);
};
const json = (raw) => JSON.parse(raw.toString("utf8").replace(/^\uFEFF/, ""));
const bindingField = files.BINDING_FIELD;

function groups(list, key) {
  const map = new Map();
  for (const item of list) {
    const value = key(item);
    if (!map.has(value)) map.set(value, []);
    map.get(value).push(item);
  }
  return [...map.values()];
}
const duplicates = (list, key) => groups(list, key).filter((items) => items.length > 1);
function child(root, name) {
  if (!name || /[\\:\0-\x1f]/.test(name) || name.split("/").some((p) => !p || /[. ]$/.test(p)))
    fail("非法相对路径 " + name);
  const file = path.resolve(root, name);
  if (!files.inside(file, root)) fail("路径超出范围");
  return file;
}
function stat(file) {
  const value = fs.lstatSync(file, { bigint: true });
  if (!value.isFile()) fail("文件类型异常 " + file);
  return {
    size: Number(value.size),
    stamp: [value.dev, value.ino, value.size, value.mtimeNs, value.ctimeNs].join("/"),
  };
}
function fileDigest(file, initial = stat(file)) {
  const stream = crypto.createHash("sha256");
  const buffer = Buffer.allocUnsafe(Math.min(1024 * 1024, initial.size || 1));
  const fd = fs.openSync(file, "r");
  try {
    let n;
    while ((n = fs.readSync(fd, buffer)) > 0) stream.update(buffer.subarray(0, n));
  } finally {
    fs.closeSync(fd);
  }
  if (stat(file).stamp !== initial.stamp) fail("读取期间文件已变化 " + file);
  return stream.digest("hex");
}

function tree(root) {
  const records = [];
  files.assertNoLinks(root);
  function walk(dir) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const file = path.join(dir, entry.name);
      if (entry.isSymbolicLink()) fail("拒绝迁移链接 " + file);
      if (entry.isDirectory()) walk(file);
      else {
        const info = stat(file);
        records.push({
          file: path.relative(root, file).split(path.sep).join("/"),
          size: info.size,
          sha256: fileDigest(file, info),
        });
      }
    }
  }
  walk(root);
  return records.sort((a, b) => (a.file < b.file ? -1 : a.file > b.file ? 1 : 0));
}

function profileState(ctx, options) {
  if (!path.isAbsolute(options.profile || "")) fail("需要 --profile 指向被检查的管理器配置目录");
  const profile = path.resolve(options.profile);
  const refs = new Map(),
    presets = [];
  const read = (file, required = false) => {
    files.assertNoLinks(file);
    if (fs.existsSync(file + ".copying")) fail("存在未完成的配置写入");
    if (!required && !fs.existsSync(file)) return null;
    return json(fs.readFileSync(file));
  };
  const config = read(path.join(profile, "config.json"), true);
  const game = config.games?.find((g) => g.id === "arknights");
  if (!game?.modFolderPath || path.resolve(game.modFolderPath).toLowerCase() !== ctx.library.toLowerCase())
    fail("配置文件中的明日方舟 Mod 库与检查目标不一致");
  const character = (name) => aliases.get(name.toLowerCase()) || name.toLowerCase();
  const identity = (c, m) => character(c) + "/" + m.replace(files.DISABLED, "").toLowerCase();
  const add = (c, m, reason) => {
    if (typeof c !== "string" || typeof m !== "string" || !c || !m) fail("存在无法核对的用户引用");
    const id = identity(c, m);
    if (!refs.has(id)) refs.set(id, new Set());
    refs.get(id).add(reason);
  };
  for (const file of [
    ...new Set([path.join(profile, "presets.json"), path.join(path.dirname(ctx.library), "presets.json")]),
  ]) {
    const data = read(file);
    if (!data) continue;
    const scope = data.presetsByGame ? data.presetsByGame.arknights : data;
    for (const p of scope?.presets || []) {
      for (const m of p.mods || []) add(m.characterName || m.character, m.modName || m.mod, "preset");
      presets.push(p);
    }
  }
  for (const [c, names] of Object.entries(config.pinnedMods || {})) {
    if (Array.isArray(names)) for (const m of names) add(c, m, "pinned");
  }
  for (const [c, items] of Object.entries(config.markedMods?.arknights || {}))
    for (const m of Object.keys(items || {})) add(c, m, "marked");
  const hidden = new Set((config.hiddenCharactersByGame?.arknights || []).map(character));
  const approvals = config.arknightsConflictApprovals?.[digest(ctx.library.toLowerCase())] || [];
  return {
    profile,
    presets: presets.length,
    approvals: approvals.length,
    signature: hash([presets, [...refs].map(([id, set]) => [id, [...set]]), [...hidden], approvals]),
    reasons(mod) {
      const [c, m] = (mod.id || mod.name).split("/");
      return [...(refs.get(identity(c, m)) || []), ...(hidden.has(character(c)) ? ["hidden"] : [])];
    },
  };
}

function labelReceipt(ctx, file) {
  if (!file) return new Map();
  const { checksum, ...plan } = json(fs.readFileSync(file));
  if (
    plan.format !== "arknights-import-labels-v1" ||
    checksum !== hash(plan) ||
    plan.data !== ctx.data ||
    plan.library !== ctx.library
  )
    fail("导入资料预检凭据不匹配");
  return new Map(plan.entries.map((item) => [item.owner, item.rule]));
}
function readPreferences(db) {
  const rows = db.prepare("SELECT field, value FROM preferences WHERE owner=? AND field!='image' ORDER BY field");
  const image = db.prepare("SELECT length(value) n FROM preferences WHERE owner=? AND field='image'");
  const source = db.prepare("SELECT bytes FROM blobs WHERE hash=?");
  const legacy = db.prepare("SELECT 1 FROM archive WHERE owner=? AND name='.qaqr-preview.json' LIMIT 1");
  return (owner) => {
    const pref = Object.fromEntries(rows.all(owner).map((r) => [r.field, r.value]));
    const reasons = [];
    if (pref.metadata && Object.keys(json(pref.metadata)).length) reasons.push("metadata");
    if (pref["arknights-bundles"] != null) reasons.push("selection");
    if (
      pref.previewPicked ||
      legacy.get(owner) ||
      (pref.selection && pref.selection !== ":custom") ||
      (typeof pref.arknightsPreview !== "number" && (pref.selection === ":custom" || image.get(owner)))
    )
      reasons.push("user-cover");
    let author = {};
    if (pref.tagsSource) {
      const bytes = zlib.inflateRawSync(source.get(pref.tagsSource).bytes);
      if (digest(bytes) !== pref.tagsSource) fail("标签来源不一致 " + owner);
      author = json(bytes);
    }
    const known = new Set([
      bindingField,
      "arknights-bundles",
      "arknights-source",
      "arknights-import-owned",
      "arknights-split",
      "selection",
      "metadata",
      "mime",
      "arknightsPreview",
      "previewPicked",
      "conversion",
      "tagsSource",
      labels.FIELD,
    ]);
    if (Object.keys(pref).some((k) => !known.has(k))) reasons.push("unknown-preference");
    return { pref, author, reasons };
  };
}
function readMod(ctx, mod, query, profile, receipt) {
  const { pref, author, reasons } = query(mod.owner);
  const liveRule = pref[labels.FIELD] && json(pref[labels.FIELD]);
  const rule = liveRule || receipt.get(mod.owner);
  const verified = rule && rule.sourceHash === pref.tagsSource && labels.knownBatch(author);
  if (mod.duplicate) fail("启停目录共享所有者 " + mod.name);
  mod.reasons = [...profile.reasons(mod), ...reasons];
  if (!mod.disabled) mod.reasons.push("enabled");
  if (
    author.displayName ||
    author.sourceUrl ||
    author.hotkeyAliases ||
    (author.tags?.length && !(verified && rule.hideTags)) ||
    (author.notes && !(verified && rule.hideNotes))
  )
    mod.reasons.push("author-or-user");
  mod.pendingLabels = !liveRule && labels.knownBatch(author);
  const source = pref["arknights-source"] ? json(pref["arknights-source"]) : {};
  const provenance = {
    batch: author.qaqm?.batchId,
    groups: source.groupIds,
    archives: source.sourceArchives?.map((name) => path.win32.basename(name)),
    archiveHash: source.archiveSha256,
    sourceFile: author.qaqm?.sourceFile && path.win32.basename(author.qaqm.sourceFile),
  };
  mod.otherGuard = hash(Object.fromEntries(Object.entries(pref).filter(([k]) => k !== bindingField)));
  mod.guard = hash(pref);
  mod.sourceHash = pref.tagsSource || null;
  const listing = new Map();
  const entries = files.walk(mod.dir, { includeStats: false, directoryEntries: listing });
  const input = pref[bindingField] ?? null;
  const { bindings, manifests } = files.readBindings(mod.dir, {
    managed: input,
    directoryEntries: listing,
    capture: true,
  });
  const documents = manifests.map((doc) => json(doc.content));
  if (manifests.some((doc) => doc.physical)) mod.reasons.push("physical-manifest");
  if (listing.get(mod.dir).some((e) => /^(?:tags\.json|\.qaqr-preview\.json)$/i.test(e.name)))
    mod.reasons.push("local-metadata");
  const original = pref.conversion ? json(pref.conversion) : null;
  const old = new Map((original?.plans || []).filter((p) => p.target).map((p) => [lower(p.target), p.sha256]));
  if (original?.plans)
    provenance.inputs = [
      ...new Set(original.plans.map((r) => r.source && path.win32.basename(r.source)).filter(Boolean)),
    ].sort();
  const assets = new Map();
  for (const document of documents)
    for (const [bundle, paths] of Object.entries(document.bundleAssets || {})) {
      const k = logicalKey(bundle);
      if (!assets.has(k)) assets.set(k, new Set());
      for (const item of paths) assets.get(k).add(item);
    }
  const hints = new Map([...assets].map(([k, values]) => [k, hash([...values].sort())]));
  mod.managed = input;
  mod.resources = [];
  mod.raw = [];
  mod.loose = [];
  for (const item of entries) {
    const file = item.relative.split(path.sep).join("/");
    const binding = bindings.get(item.path.toLowerCase());
    if (files.BUNDLES.has(item.ext)) {
      const q = author.qaqm || {};
      const sha256 = fileDigest(item.path);
      // Only an exact source receipt or a rooted game-relative AB path gives
      // a raw bundle an identity. A bare basename is not a logical path.
      const known = q.sourceFile && lower(q.sourceFile) === lower(file) && q.sourceSha256 === sha256;
      const ab =
        known || /^(?:chararts|skinpack|arts|avg|audio|voice_\w+|spritepack|ui|battle|npcpack|charpack)\//i.test(file)
          ? logicalKey(file)
          : "";
      mod.raw.push({ file, bundle: ab, sha256, size: stat(item.path).size });
    } else if (!binding || !selection.LOADABLE.has(item.ext)) mod.loose.push(file);
    else mod.resources.push({ ...binding, file, stored: old.get(lower(file)), hints: hints.get(binding.bundle) || "" });
  }
  if (mod.loose.length || mod.resources.length !== bindings.size || (mod.raw.length && mod.resources.length))
    mod.reasons.push("unbound-resources");
  if (pref.selection === "preview.png" && !bindings.has(path.join(mod.dir, "preview.png").toLowerCase())) {
    const preview = path.join(mod.dir, "preview.png");
    if (fs.lstatSync(preview, { throwIfNoEntry: false })?.isFile()) mod.cover = fileDigest(preview);
  }
  mod.eligible = !mod.reasons.some((reason) => ["unbound-resources", "hidden", "physical-manifest"].includes(reason));
  mod.reference = {
    owner: mod.owner,
    name: mod.name,
    disabled: mod.disabled,
    reasons: mod.reasons,
    guard: mod.guard,
    otherGuard: mod.otherGuard,
    cover: mod.cover,
    tagsSource: mod.sourceHash,
    provenance,
  };
}

// The AB comparison is also reported separately. Only the current loader's
// independent groups are eligible for edits. Never split a fallback AB.
function units(mod, resources, fine) {
  const sets = fine
    ? groupResources(resources)
    : groups(resources, (r) => r.bundle).map((rows) => ({
        key: rows[0].bundle,
        bundle: rows[0].bundle,
        kind: "bundle",
        resources: rows,
      }));
  return sets.map((g) => {
    const rows = [...g.resources].sort((a, b) => compare(lower(a.target), lower(b.target)));
    const names = rows.map((r) => [lower(r.target), path.extname(r.file).toLowerCase()]);
    const key = hash([g.bundle, g.key, names]);
    const safe = !!g.bundle && new Set(rows.map((r) => files.resourceKey(r.target))).size === rows.length;
    return {
      mod,
      rows,
      key,
      unit: g.key,
      kind: g.kind,
      ab: g.bundle,
      safe,
      hints: hash(rows.map((r) => [r.hints, r.appearanceAliases || []])),
    };
  });
}
function equate(all, stats) {
  const byName = duplicates(all, (u) => u.key);
  for (const group of byName)
    for (const u of group) {
      for (const row of u.rows) row.info ||= stat(child(u.mod.dir, row.file));
      u.size = hash([u.key, u.rows.map((row) => row.info.size)]);
      u.cached = u.rows.every((row) => row.stored) ? hash([u.size, u.rows.map((row) => row.stored)]) : null;
    }
  const bySize = duplicates(byName.flat(), (u) => u.size);
  // Cached conversion digests are hints. Also verify equal-size candidates
  // whose old hashes disagree: an external edit may have changed either copy.
  const likely = duplicates(
    bySize.flat().filter((u) => u.cached),
    (u) => u.cached,
  );
  const queue = new Set([...likely.flat(), ...bySize.flat()]);
  for (const u of queue) {
    for (const row of u.rows)
      if (!row.sha256) {
        row.sha256 = fileDigest(child(u.mod.dir, row.file), row.info);
        stats.filesRead++;
        stats.bytesRead += row.info.size;
        if (row.stored && row.sha256 !== row.stored) stats.staleDigests++;
      }
    u.signature = hash([u.size, u.rows.map((row) => row.sha256)]);
  }
  const equal = duplicates([...queue], (u) => u.signature);
  const exact = equal.flatMap((g) => duplicates(g, (u) => u.hints));
  const repeated = new Set(exact.flat());
  const participants = new Set([...repeated].map((u) => u.mod));
  const whole = duplicates(
    [...participants].filter(
      (m) => !m.loose.length && !m.raw.length && m.comparing.every((unit) => repeated.has(unit)),
    ),
    (m) => hash(m.comparing.map((u) => [u.signature, u.hints].join("/")).sort()),
  );
  return {
    exact,
    counts: {
      units: all.length,
      sameTargets: byName.length,
      sameSizes: bySize.length,
      sameStored: likely.length,
      verified: queue.size,
      contentGroups: equal.length,
      hintConflicts: equal.filter((g) => new Set(g.map((u) => u.hints)).size > 1).length,
      groups: exact.length,
      excess: exact.flat().length - exact.length,
      owners: participants.size,
      identicalPackages: whole.length,
      identicalPackageExcess: whole.flat().length - whole.length,
      multiUnitOwners: [...participants].filter((m) => m.comparing.length > 1).length,
    },
    whole: whole.map((g) => g.map((m) => m.name)),
  };
}
function checkedGroups(mod, resources, remaining) {
  const after = units(mod, resources, true);
  const key = (u) => hash([u.unit, u.key, u.hints, u.rows.map((r) => r.file)]);
  if (hash(after.map(key).sort()) !== hash(remaining.map(key).sort())) fail("裁剪改变了独有分组 " + mod.name);
  const entries = resources.map((r) => ({ path: child(mod.dir, r.file), ext: path.extname(r.file).toLowerCase() }));
  for (const u of after) {
    const group = groupResources(entries.map((file, i) => ({ ...resources[i], file }))).find((g) => g.key === u.unit);
    const selected = (group?.resources || []).map((r) => r.file);
    const expected = new Set(u.rows.map((r) => child(mod.dir, r.file)));
    if (selected.length !== expected.size || !selected.every((item) => expected.has(item.path)))
      fail("不能单独启用 " + mod.name);
  }
  return hash(after.map(key).sort());
}
function project(raw, paths) {
  const trim = (document, folder) => {
    const rows = document.resources.filter((r) => !paths.has(lower(path.posix.join(folder, r.file))));
    if (rows.length === document.resources.length) return document;
    if (!rows.length) return null;
    const retained = new Set(rows.map((r) => logicalKey(r.bundle)));
    const next = { ...document, resources: rows };
    if (document.bundleAssets)
      next.bundleAssets = Object.fromEntries(
        Object.entries(document.bundleAssets).filter(([ab]) => retained.has(logicalKey(ab))),
      );
    return next;
  };
  const value = json(raw);
  if (value.schemaVersion === 1) return JSON.stringify(trim(value, ""));
  if (value.schemaVersion !== 2) fail("未知的绑定版本");
  const documents = [];
  for (const item of value.documents) {
    const before = json(item.content);
    const after = trim(before, path.posix.dirname(item.relative));
    if (!after) continue;
    const content = JSON.stringify(after);
    documents.push(before === after ? item : { ...item, content, mtimeMs: digest(content), ctimeMs: 0 });
  }
  if (!documents.length) fail("裁剪结果没有剩余清单");
  return JSON.stringify({ ...value, documents });
}
function listedFile(row) {
  return { file: row.file, target: row.target, sha256: row.sha256, size: row.info.size,
    ...(row.pixels ? { pixels: row.pixels } : {}) };
}
function equivalent(g) {
  return g.map((u) => ({ name: u.mod.name, unit: u.unit, reasons: u.mod.reasons }));
}
function choose(equal) {
  const excluded = [],
    chosen = [],
    source = new Set(),
    keep = new Set();
  // Prefer already active and user-owned copies, then the smallest standalone
  // package. An inactive folder with user state is never a removal candidate.
  // A hand-picked root preview can stay on its original owner if the owner
  // keeps an independent group. Never remove the directory in that case.
  const candidatesForRemoval = new Set(equal.flat());
  const canTrim = (m) =>
    m.cover &&
    m.reasons.length === 1 &&
    m.reasons[0] === "user-cover" &&
    m.units.some((u) => !candidatesForRemoval.has(u));
  const protectedMod = (m) => m.reasons.length && !canTrim(m);
  const rank = (u) => (!u.mod.disabled ? 0 : protectedMod(u.mod) ? 1 : canTrim(u.mod) ? 2 : 3);
  for (const group of equal) {
    const candidates = group
      .filter((u) => u.safe && u.mod.eligible)
      .sort(
        (a, b) => rank(a) - rank(b) || a.mod.units.length - b.mod.units.length || compare(a.mod.owner, b.mod.owner),
      );
    const winner = candidates[0];
    const losers = candidates.filter((u) => u !== winner && !protectedMod(u.mod));
    if (!losers.length || losers.length !== group.length - 1)
      excluded.push(equivalent(group.filter((u) => !losers.includes(u))));
    if (!losers.length) continue;
    keep.add(winner);
    for (const unit of losers) {
      if (unit.mod === winner.mod) fail("同一目录包含重复的选择标识");
      source.add(unit);
      chosen.push({
        from: unit.mod.name,
        to: winner.mod.name,
        key: unit.unit,
        keepKey: winner.unit,
        kind: unit.kind,
        signature: unit.signature,
        remove: unit.rows.map(listedFile),
        retain: winner.rows.map(listedFile),
      });
    }
  }
  for (const u of source) if (keep.has(u)) fail("没有最终保留副本");
  return { excluded, chosen, source, keep };
}
function rawGroups(mods) {
  const raw = mods.flatMap((m) => m.raw.map((r) => ({ name: m.name, ...r })));
  const equal = duplicates(raw, (r) => r.sha256);
  const same = equal.flatMap((g) =>
    duplicates(
      g.filter((r) => r.bundle),
      (r) => r.bundle,
    ),
  );
  return {
    raw,
    same,
    unproven: equal.filter((g) => g.some((r) => !r.bundle) || new Set(g.map((r) => r.bundle)).size > 1),
  };
}
function count(items) {
  return Object.fromEntries(groups(items, (x) => x).map((g) => [g[0], g.length]));
}
// The scan is a candidate index, never authority to change a file. Recheck
// the file hashes here and decode every proposed transfer again before apply.
function pixelIndex(indexFile) {
  const scans = new Map();
  for (const line of fs.readFileSync(indexFile, "utf8").split(/\r?\n/)) {
    if (!line) continue;
    const [file, sha, pixels] = JSON.parse(line);
    if (/^[a-f0-9]{64}$/.test(sha)) scans.set(lower(file), { sha, pixels });
  }
  return scans;
}
// A match is strictly between two complete groups. Do not union chains:
// a low-detail intermediary could be similar to two distinct edits.
function androidStock() {
  const stock = fs.readFileSync(path.join(__dirname, "../native/arknights-tools/python/android_stock.bin"));
  const keys = new Set();
  for (let i = 0; i + 16 <= stock.length; i += 16) keys.add(stock.toString("hex", i, i + 16));
  return (ab, row, pixels) => keys.has(digest([ab, files.resourceKey(row.target), pixels].join("\0")).slice(0, 32));
}
function nearChoices(mods, options) {
  const stock = androidStock();
  const scans = pixelIndex(options.pixels);
  const sets = duplicates(mods.flatMap(m => m.units).filter(u => u.safe && u.mod.eligible && u.kind !== "raw"),
    u => u.key + ":" + u.hints);
  const tasks = new Map(), evidence = new Map();
  const pairKey = (a, b, plate, mask = "") => [a, b].sort().join(":") + ":" + plate + ":" + mask;
  if (options.similar) {
    for (const line of fs.readFileSync(options.similar, "utf8").split(/\r?\n/)) {
      if (!line.trim()) continue;
      const [a, b, , , stats, plate = false, mask] = JSON.parse(line.trim());
      evidence.set(pairKey(a, b, plate, mask), stats);
    }
  }
  const result = { source: new Set(), keep: new Set(), chosen: [], excluded: [] };
  const protectedUnit = u => u.mod.reasons.length > 0;
  for (const set of sets) {
    const candidates = set.filter(u => u.rows.every(r => {
      const hint = scans.get(lower(child(u.mod.dir, r.file)));
      if (!hint) return false;
      r.pixels = hint.pixels;
      r.hashHint = hint.sha;
      return true;
    }));
    const plate = set[0].kind === "illustration" && set[0].rows.every(r => /^(?:sp_)?illust_char_.*\.png$/i.test(r.target) && !/alpha|alphe/i.test(r.target));
    const model = ["battle", "base"].includes(set[0].kind) &&
      set[0].rows.some(r => /\.skel$/i.test(r.target)) && set[0].rows.some(r => /\.atlas$/i.test(r.target)) &&
      set[0].rows.every(r => /^(?:front|back|build)_.*\.(?:png|skel|atlas)$/i.test(r.target) && !/alpha|alphe/i.test(r.target));
    const area = r => {
      const size = /^(\d+)x(\d+):/.exec(r.pixels);
      return size ? +size[1] * +size[2] : 0;
    };
    for (const u of candidates) {
      u.area = u.rows.reduce((n, r) => n + area(r), 0);
      // Prefer the known original over a recompression of the same view.
      u.stockPages = model ? u.rows.filter(r => area(r) && stock(u.ab, r, r.pixels)).length : 0;
    }
    candidates.sort((a,b) => Number(a.mod.disabled) - Number(b.mod.disabled) ||
      Number(protectedUnit(b)) - Number(protectedUnit(a)) || b.area - a.area ||
      b.stockPages - a.stockPages || compare(a.mod.owner, b.mod.owner));
    for (const [i, keep] of candidates.entries()) {
      if (result.source.has(keep)) continue;
      for (const drop of candidates.slice(i + 1)) {
        if (protectedUnit(drop) || result.source.has(drop) || result.keep.has(drop) || keep.mod === drop.mod) continue;
        // Check every animation and layout before accepting a noisy texture.
        if (model && drop.rows.some((r, j) => !/\.png$/i.test(r.target) && r.hashHint !== keep.rows[j].hashHint)) continue;
        const proof = [];
        let ok = true;
        for (const [j, r] of drop.rows.entries()) {
          const other = keep.rows[j];
          if (r.pixels === other.pixels) continue;
          if (!area(r) || !area(other) || area(r) > area(other)) { ok = false; break; }
          // Only the redundant stock companion can yield to a customised
          // one. Its corresponding full plate must independently match.
          if (plate && /\db\.png$/i.test(r.target) && drop.rows.some(row =>
              lower(row.target) === lower(r.target).replace(/b\.png$/, ".png")) && stock(drop.ab, r, r.pixels)) {
            proof.push({ index: j, stock: drop.ab });
            continue;
          }
          // Some old paintings have a redundant alpha map beside the final
          // RGBA. Use the mask only for its exact owner and when both agree.
          const maskName = files.resourceKey(r.target).replace(/\.png$/, "[alpha].png");
          const mask = drop.kind === "illustration" && /^illust_/i.test(r.target) ?
            drop.rows.findIndex(row => files.resourceKey(row.target).split("__texture_").at(-1) === maskName) : -1;
          const paired = mask >= 0 && drop.rows[mask].hashHint === keep.rows[mask].hashHint;
          const mode = model ? "atlas" : plate || paired;
          const k = pairKey(r.hashHint, other.hashHint, mode, paired ? drop.rows[mask].hashHint : "");
          if (options.pairs) tasks.set(k, [child(drop.mod.dir, r.file), child(keep.mod.dir, other.file), mode,
            ...(paired ? [child(drop.mod.dir, drop.rows[mask].file)] : [])]);
          if (!evidence.has(k)) ok = false;
          else proof.push({ index: j, stats: evidence.get(k), ...(model ? { atlas: true } : {}), ...(paired ? { mask } : {}) });
        }
        if (!ok || options.pairs) continue;
        // A different companion makes the plates non-interchangeable unless
        // the full image is identical or there is only faint scattered noise.
        if (proof.some(p => p.stock) && proof.some(p => !p.stock &&
            (p.stats[0] > .4 || p.stats[4] > 3 || p.stats[5] > 2 || p.stats[6] > 8 || p.stats[7] > 20))) continue;
        for (const unit of [drop, keep]) for (const row of unit.rows) {
          const file = child(unit.mod.dir, row.file);
          row.info ||= stat(file);
          row.sha256 ||= fileDigest(file, row.info);
          if (row.sha256 !== row.hashHint) fail("候选资源已改变 " + file);
        }
        result.keep.add(keep);
        result.source.add(drop);
        result.chosen.push({ from: drop.mod.name, to: keep.mod.name, key: drop.unit, keepKey: keep.unit,
          kind: drop.kind, signature: hash(drop.rows.map(r => r.pixels)), plate, proof,
          remove: drop.rows.map(listedFile), retain: keep.rows.map(listedFile) });
      }
    }
  }
  if (options.pairs) fs.writeFileSync(options.pairs, JSON.stringify([...tasks.values()]), {flag: "wx"});
  return result;
}
function pixelChoices(mods, indexFile, exact) {
  const scans = pixelIndex(indexFile);
  const stock = androidStock();
  const units = mods.flatMap(m => m.units);
  for (const u of units) {
    if (!u.safe || !u.mod.eligible) continue;
    const entries = u.rows.map(row => scans.get(lower(child(u.mod.dir, row.file))));
    if (entries.some(e => !e)) continue;
    u.stock = u.rows.every((r, i) => stock(u.ab, r, entries[i].pixels));
    u.decoded = hash([u.key, u.hints, entries.map(e => e.pixels)]);
  }
  const groups = duplicates(units.filter(u => u.decoded && !u.stock), u => u.decoded);
  const candidates = new Set(groups.flat());
  for (const u of units) {
    if (!u.stock && !candidates.has(u)) continue;
    for (const r of u.rows) {
      const file = child(u.mod.dir, r.file);
      const hint = scans.get(lower(file));
      r.info ||= stat(file);
      r.sha256 ||= fileDigest(file, r.info);
      if (r.sha256 !== hint.sha) fail("资源在扫描后更改 " + file);
      r.pixels = hint.pixels;
    }
    u.signature = u.decoded;
  }
  const result = choose([...groups, ...exact.filter(g => g.every(u => !u.stock && !candidates.has(u)))]);
  const active = new Set(units.filter(u => !u.mod.disabled && !u.stock).map(u => u.unit));
  for (const m of mods) {
    const stock = m.units.filter(u => u.stock && !result.keep.has(u) && !result.source.has(u));
    if (!stock.length || !m.eligible || m.reasons.some(r => !["enabled", "user-cover"].includes(r))) continue;
    // Preserve switches, preset references, and the currently effective choice.
    // An active or personalised Mod must keep at least one real change.
    if (m.reasons.length && m.units.every(u => u.stock || result.source.has(u))) continue;
    for (const u of stock) {
      if (!m.disabled && active.has(u.unit)) continue;
      result.source.add(u);
      result.chosen.push({ from: m.name, to: null, key: u.unit, kind: u.kind, stock: u.ab,
        signature: u.signature, remove: u.rows.map(listedFile), retain: [] });
    }
  }
  return result;
}
function analyze(ctx, db, options) {
  if (!db) fail("没有可核对的管理器数据库");
  const profile = profileState(ctx, options),
    receipt = labelReceipt(ctx, options.labels);
  const mods = packageList(ctx),
    query = readPreferences(db);
  const stats = { filesRead: 0, bytesRead: 0, staleDigests: 0 };
  for (const mod of mods) {
    readMod(ctx, mod, query, profile, receipt);
    mod.comparing = units(mod, mod.resources, false);
  }
  const ab = equate(
    mods.flatMap((m) => m.comparing),
    stats,
  );
  for (const mod of mods) mod.units = mod.comparing = units(mod, mod.resources, true);
  const fine = equate(
    mods.flatMap((m) => m.units),
    stats,
  );
  const raw = rawGroups(mods);
  // Only a single original with an unambiguous game-relative path can
  // stand on its own. No loose or mixed-content Mod is cut up this way.
  const originals = mods.filter((m) => !m.resources.length && m.raw.length === 1 && m.raw[0].bundle && !m.loose.length);
  for (const mod of originals) {
    const r = mod.raw[0];
    mod.units = [
      {
        mod,
        unit: r.bundle,
        ab: r.bundle,
        kind: "raw",
        safe: true,
        signature: hash([r.bundle, r.sha256]),
        rows: [{ ...r, target: r.bundle, info: { size: r.size } }],
      },
    ];
  }
  const rawEqual = duplicates(
    originals.flatMap((m) => m.units),
    (u) => u.signature,
  );
  const exact = [...fine.exact, ...rawEqual];
  const { chosen, source, keep, excluded } = options.similar || options.pairs ? nearChoices(mods, options)
    : options.pixels ? pixelChoices(mods, options.pixels, exact) : choose(exact);
  const changes = [];
  for (const mod of mods) {
    const removed = mod.units.filter((u) => source.has(u));
    const remaining = mod.units.filter((u) => !source.has(u));
    if (mod.resources.length && (removed.length || remaining.some((u) => keep.has(u)))) {
      const survivors = new Set(remaining.flatMap((u) => u.rows));
      const resources = mod.resources.filter((r) => survivors.has(r));
      mod.stable = checkedGroups(mod, resources, remaining);
    }
    if (!removed.length) continue;
    const paths = new Set(removed.flatMap((u) => u.rows.map((r) => lower(r.file))));
    const next = remaining.length ? project(mod.managed, paths) : null;
    const inventory = next ? null : tree(mod.dir);
    const attachments = inventory?.filter((item) => !paths.has(lower(item.file)));
    changes.push({
      name: mod.name,
      owner: mod.owner,
      type: next ? "trim" : "whole",
      before: mod.managed && digest(mod.managed),
      ...(inventory ? { treeHash: hash(inventory), attachments } : {}),
      after: next && digest(next),
      retained: remaining.length,
      stable: mod.stable || null,
      units: removed.map((u) => u.unit),
      retainedKeys: remaining.map((u) => u.unit),
    });
  }
  const scope = new Set(chosen.flatMap((g) => [g.from, g.to]));
  const knownOwners = new Set(mods.map((m) => m.owner));
  const detached = db
    .prepare("SELECT DISTINCT owner FROM preferences WHERE owner GLOB ? ORDER BY owner")
    .all(location(ctx.library, ctx.data) + "/*")
    .map((r) => r.owner)
    .filter((o) => !knownOwners.has(o));
  const attachments = changes.flatMap((c) => c.attachments || []);
  const summary = {
    mods: mods.length,
    detached: detached.length,
    disabled: mods.filter((m) => m.disabled).length,
    bindings: mods.reduce((n, m) => n + m.resources.length, 0),
    noBindings: mods.filter((m) => !m.resources.length).length,
    rawFiles: raw.raw.length,
    rawMatches: raw.same.length,
    rawOtherOrigins: raw.unproven.length,
    noKey: raw.raw.filter((r) => !r.bundle).length,
    ab: ab.counts,
    fine: fine.counts,
    ...stats,
    protected: count(mods.flatMap((m) => m.reasons)),
    presets: profile.presets,
    approvals: profile.approvals,
    labelsPending: mods.filter((m) => m.pendingLabels).length,
    actions: count(changes.map((c) => c.type)),
    remove: chosen.length,
    ...(options.pixels ? { stock: chosen.filter(g => g.stock).length } : {}),
    byKind: count(chosen.map((g) => g.kind)),
    removeFiles: chosen.reduce((n, g) => n + g.remove.length, 0),
    bytes: chosen.flatMap((g) => g.remove).reduce((n, r) => n + r.size, 0),
    attachments: attachments.length,
    attachmentBytes: attachments.reduce((n, f) => n + f.size, 0),
    protectedCoversRetained: mods.filter((m) => m.cover && m.units.some((u) => source.has(u))).length,
    keptDuplicates: excluded.length,
  };
  const plan = {
    format,
    data: ctx.data,
    library: ctx.library,
    detached,
    profileSignature: profile.signature,
    inventory: hash(mods.map((m) => [m.name, m.owner, m.disabled])),
    summary,
    raw,
    wholeMatches: fine.whole,
    protectedDuplicates: excluded,
    involved: mods.filter((m) => scope.has(m.name)).map((m) => ({ ...m.reference, stable: m.stable })),
    changes,
    chosen,
  };
  return { ...plan, checksum: hash(plan) };
}
function audit(options) {
  const ctx = context(options);
  return snapshot(ctx, (db) => analyze(ctx, db, options));
}
module.exports = {
  audit,
  analyze,
  tree,
  profileState,
  readPreferences,
  readMod,
  units,
  checkedGroups,
  project,
  child,
  hash,
  fileDigest,
  stat,
  bindingField,
  format,
  fail,
};
