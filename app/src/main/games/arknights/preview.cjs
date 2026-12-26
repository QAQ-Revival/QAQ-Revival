"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { pathToFileURL } = require("node:url");
const files = require("./files.cjs");
const { looseBinding, logicalKey } = require("./resource-groups.cjs");
const { buildPreview, mapItems, memberLabels } = require("./effective-preview.cjs");
const { permits, normalize: defaultQuality } = require("./quality.cjs");
const { cardPart, compareArt, homeThemeId } = require("../../../shared/arknights-art.mjs");
const i18n = require("../../../shared/i18n/core.cjs");

// The tools read the Mod and write plain JSON, PNG and audio files; the window only shows those.
// Each source's results stay in a directory named after its files' identities, so a changed Mod gets
// a new one. The newest few are kept.
// Generation 10 corrects coverage on independently compressed Spine pages.
const GENERATION = 13;
// A part's page has a source in every row and in every version of the open part.
const KEEP = 64;
const KEEP_STILLS = 1500;
const CACHE_KEY = /^[0-9a-f]{24}$/;
const ID = /^[0-9a-f]{16}$/;
const TOKEN = /^[0-9a-f]{32}$/;
const normalize = value => String(value || "").toLowerCase().replace(/[#@]/g, "_");
// A single-form Mod doesn't need the worker to unpack the game's profession
// table. Its resource ids still identify Amiya's form, even without a game path.
const AMIYA_FORMS = { char_002_amiya: "caster", char_1001_amiya2: "warrior", char_1037_amiya3: "medic" };

const digest = value => crypto.createHash("sha256").update(JSON.stringify([GENERATION, ...value])).digest("hex").slice(0, 24);

// Run the per-file stat and binding reads in the preview thread, including
// when a row only needs to know which saved thumbnail belongs to a Mod.
function modSource({ modPath, library, gamePath, version }) {
  const relative = path.relative(library, modPath).split(path.sep).map(part => part.replace(files.DISABLED, "")).join("/");
  // One directory listing serves both the cache key and the worker's binding list.
  const directoryEntries = new Map();
  const resources = files.walk(modPath, { directoryEntries });
  const { manifests, bindings } = files.readBindings(modPath, { directoryEntries });
  for (const file of resources) {
    if (bindings.has(file.path.toLowerCase())) continue;
    const inferred = looseBinding(file.name);
    if (inferred) bindings.set(file.path.toLowerCase(), inferred);
  }
  const entries = [...resources, ...manifests].map(file => [file.relative, file.size, file.mtimeMs, file.ctimeMs]).sort((a, b) => a[0].localeCompare(b[0]));
  const request = { source: modPath, gamePath, bindings: [...bindings].map(([file, binding]) => ({ file: path.relative(modPath, file).split(path.sep).join("/"), bundle: binding.bundle, target: binding.target })) };
  // Rebuild old picture lists and stills only for sources with separate masks.
  const isMask = name => /(?:\[alph[ae]\]|_alpha)\.png$/i.test(name);
  if (resources.some(file => isMask(file.name)) || request.bindings.some(item => isMask(item.target))) entries.push(["split-alpha-v2"]);
  return { request, key: digest([relative.toLowerCase(), gamePath.toLowerCase(), version, entries]) };
}

// A preview reads one of four sources: a Mod of the library ({ kind: "mod", characterName, modName }),
// an operator's own resources in the game ({ kind: "game", characterName }), one of the game's own
// bundles by its logical path ({ kind: "bundle", bundle }), or one bundle file the user picked in a
// system dialog ({ kind: "file", token }); the window never names a path itself.
// `supported` tells whether the installed tools can read previews (content-preview-v1); `ask(payload,
// priority)` sends a request to the long-lived preview worker.
// `enabledBundles()` lists the enabled Mods with the game bundles their bindings replace.
function createModPreview({ paths, resolveMod, inspectMod = modSource, inspectBundle = require("./game-bundles.cjs").bundleInfo,
  ask, gameVersion, supported, characterIds, sections, enabledBundles = () => [], quality = defaultQuality,
  runWorker, resourceNames, originalHD = () => false }) {
  const pending = new Map();
  const effective = new Map();
  const picked = new Map();
  // The detail panel (also expanded), game and file dialogs keep their URLs
  // across tab changes. Each has one current source. The card renderer is
  // serial and can still be decoding its last result after extract returns.
  const readers = new Map();
  // The versions of one part are on screen together, each from its own source: the ones the
  // user opened last are kept as well.
  const shown = [];
  const root = () => path.join(paths().root, "Preview");
  // What the worker reads, and the key of its results.
  async function resolve(source) {
    const { gamePath, library } = paths();
    const version = gamePath ? gameVersion(gamePath) : "";
    if (source?.kind === "game") {
      const ids = characterIds(source.characterName);
      if (!ids.length || !gamePath || !fs.existsSync(gamePath)) throw Error(i18n.t("arknights.preview.errors.noGame"));
      return { request: { gameCharacters: ids, gamePath }, key: digest(["game", ids, gamePath.toLowerCase(), version]), characterName: source.characterName };
    }
    if (source?.kind === "bundle") {
      // Named by its logical path only. The file is the one the game's own list gives for it.
      const bundle = require("./resource-groups.cjs").logicalKey(source.bundle);
      const stat = bundle && gamePath && await once("bundle:" + gamePath + "|" + bundle, async () => inspectBundle({ gamePath, bundle }));
      if (!stat) throw Error(i18n.t(gamePath && fs.existsSync(gamePath) ? "arknights.preview.errors.noBundle" : "arknights.preview.errors.noGame"));
      const file = stat.file;
      const themeId = homeThemeId(bundle);
      const effects = /^(?:skinpack|chararts)\/token_/.test(bundle);
      return { request: { source: file, gamePath, themeId, ...(effects && { linkedEffects: true }) },
        key: digest([effects ? "token-effects-v1" : themeId ? "theme-gallery" : "bundle", bundle, stat.size, stat.mtimeMs, gamePath.toLowerCase(), version]), characterName: "", bundle };
    }
    if (source?.kind === "file") {
      const file = TOKEN.test(source.token) && picked.get(source.token);
      if (!file) throw Error(i18n.t("arknights.preview.errors.invalid"));
      const stat = fs.statSync(file);
      return { request: { source: file, gamePath }, key: digest(["file", file.toLowerCase(), stat.size, stat.mtimeMs, gamePath.toLowerCase(), version]), characterName: "" };
    }
    const modPath = resolveMod(source?.characterName, source?.modName);
    const inspect = folder => once("scan:" + JSON.stringify([folder, library, gamePath, version]),
      async () => inspectMod({ modPath: folder, library, gamePath, version }));
    const snapshot = await followRename(source, modPath, inspect);
    return { ...snapshot, characterName: source?.characterName };
  }
  // The directory can move while either the file scan or extraction is queued.
  // Retry once only if the same Mod now resolves to a different directory.
  async function followRename(source, folder, read) {
    try { return await read(folder); }
    catch (error) {
      if (source?.kind !== "mod" || fs.existsSync(folder)) throw error;
      const current = resolveMod(source.characterName, source.modName);
      if (current === folder) throw error;
      return read(current);
    }
  }
  function askPreview(source, request, key, operation, priority) {
    return followRename(source, request.source, async folder => {
      let input = request;
      if (folder !== request.source) {
        const current = await resolve(source);
        if (current.key !== key) throw Error(i18n.t("arknights.preview.errors.changed"));
        input = current.request;
      }
      return ask({ ...operation, ...input, cacheKey: operation.enhance === false ? key + "-raw" : key }, priority);
    });
  }
  // Read the ages of existing cache folders only once. Touch the in-memory
  // order on access; the disk timestamp only needs to survive a restart.
  const recent = new Map();
  const removing = new Map();
  // Cache only the immutable descriptions, never decoded images or a Mod
  // directory. resolve() still validates the live files before every hit.
  const indexes = new Map();
  let indexBytes = 0;
  function forgetIndex(folder) {
    indexBytes -= indexes.get(folder)?.bytes || 0;
    indexes.delete(folder);
  }
  async function indexStamp(file) {
    const stat = await fs.promises.stat(file, { bigint: true }).catch(() => null);
    return stat && [stat.ino, stat.size, stat.mtimeNs, stat.ctimeNs].join(":");
  }
  function keepIndex(folder, data, bytes, stamp) {
    forgetIndex(folder);
    if (!stamp) return data;
    indexBytes += bytes;
    indexes.set(folder, { data, bytes, stamp });
    while (indexes.size > KEEP || indexBytes > 12 * 1024 * 1024) forgetIndex(indexes.keys().next().value);
    return data;
  }
  let initial, cacheRoot;
  function touch(directory, key) {
    if (cacheRoot !== directory) {
      cacheRoot = directory;
      recent.clear();
      initial = undefined;
    }
    const previous = recent.get(key);
    recent.set(key, Date.now());
    return previous;
  }
  async function prune(directory, current) {
    touch(directory, current);
    initial ||= (async () => {
      const entries = await fs.promises.readdir(directory, { withFileTypes: true });
      await Promise.all(entries.filter(entry => entry.isDirectory() && CACHE_KEY.test(entry.name)).map(async entry => {
        const used = await fs.promises.stat(path.join(directory, entry.name, "index.json")).catch(() => null);
        if (cacheRoot === directory && !recent.has(entry.name)) recent.set(entry.name, used?.mtimeMs || 0);
      }));
    })().catch(() => { initial = undefined; });
    await initial;
    if (directory !== cacheRoot || recent.size <= KEEP) return;
    const retained = new Set([current, ...readers.values(), ...shown]);
    for (const operation of pending.keys()) retained.add(operation.split(":", 1)[0]);
    const oldest = [...recent].filter(([key]) => !retained.has(key)).sort((a, b) => a[1] - b[1]);
    const jobs = oldest.slice(0, recent.size - KEEP).map(([key, used]) => {
      const folder = path.join(directory, key);
      recent.delete(key);
      forgetIndex(folder);
      const done = fs.promises.rm(folder, { recursive: true, force: true })
        .catch(() => { if (cacheRoot === directory && !recent.has(key)) recent.set(key, used); })
        .finally(() => removing.delete(folder));
      removing.set(folder, done);
      return done;
    });
    await Promise.all(jobs);
  }
  function once(key, work) {
    if (!pending.has(key)) pending.set(key, work().finally(() => pending.delete(key)));
    return pending.get(key);
  }
  // The outfit each model and picture belongs to, by the operator's skin aliases: the window shows
  // "动态 · 方遒卷" rather than dyn_illust_char_2023_ling_nian#12.
  function annotate(items, characterName) {
    if (!characterName) return items;
    const skins = new Map();
    for (const section of sections(characterName)) {
      for (const alias of section.aliases || []) {
        const id = normalize(alias);
        if (!skins.has(id)) skins.set(id, section.nameZh || section.name);
      }
    }
    const ids = characterIds(characterName).map(normalize);
    return items.map(item => {
      // The clip name (CN_001 etc.) repeats in every voice pack. The bundle
      // stem identifies both the form and any outfit-specific recording.
      const bundle = item.bundle || item.source || "";
      const voice = item.kind === "audio" && /(?:^|\/)voice[^/]*\//i.test(bundle);
      const subject = normalize(item.subject || (voice ? path.posix.basename(bundle).replace(/(?:\.[a-f0-9]{6})?\.ab$/i, "") : ""));
      if (!subject) return item;
      const owner = subject.match(/^char_\d+_[a-z0-9]+/)?.[0];
      const form = item.form || AMIYA_FORMS[owner];
      if (form && !item.form) item = { ...item, form };
      const skin = skins.get(subject);
      if (skin) return { ...item, skin };
      if (voice) return item;
      // The operator's own art: char_002_amiya, its elite art char_002_amiya_2 or _1+; each of its forms
      // (char_1001_amiya2) counts as the operator.
      const own = form && owner ? [...ids, owner] : ids;
      return own.some(id => subject === id || (subject.startsWith(id + "_") && /^_\d\+?$/.test(subject.slice(id.length)))) ? { ...item, skin: "", base: true } : item;
    });
  }
  async function open(source, { priority = "user", resolved, comparison = false } = {}) {
    if (!supported()) throw Error(i18n.t("arknights.preview.errors.component"));
    const { request, key, characterName, bundle: gameBundle } = resolved || await resolve(source);
    const directory = path.join(root(), key);
    // Set before awaiting the worker: a slower earlier open must not replace
    // the current selection. Hover prefetch never displaces a visible source.
    if (priority === "user") {
      readers.set(["game", "file", "bundle"].includes(source.kind) ? source.kind : "mod", key);
      if (shown.includes(key)) shown.splice(shown.indexOf(key), 1);
      if (shown.push(key) > 16) shown.shift();
    }
    if (priority === "background") readers.set("card", key);
    const indexFile = path.join(directory, "index.json");
    const index = await once(key, async () => {
      if (removing.has(directory)) await removing.get(directory);
      const cached = indexes.get(directory);
      // Cache maintenance or recovery can replace the on-disk listing
      // without changing the source key. Do not mask the repaired index.
      if (cached && cached.stamp === await indexStamp(indexFile)) {
        touch(path.dirname(directory), key);
        return keepIndex(directory, cached.data, cached.bytes, cached.stamp);
      }
      if (cached) forgetIndex(directory);
      files.assertOutsideGame(directory, paths().gamePath);
      const data = await fs.promises.readFile(indexFile, "utf8").catch(error => {
        if (error.code !== "ENOENT") throw error;
        return null;
      });
      if (data) {
        const previous = touch(path.dirname(directory), key);
        if (!previous || Date.now() - previous > 30000) {
          const now = new Date();
          await fs.promises.utimes(indexFile, now, now).catch(() => {});
        }
        return keepIndex(directory, JSON.parse(data), data.length * 2, await indexStamp(indexFile));
      }
      const result = await askPreview(source, request, key, { action: "preview-index" }, priority);
      await fs.promises.mkdir(directory, { recursive: true });
      // An empty list is authoritative. Only older workers omit the field.
      const stored = { items: result.items, bundles: result.bundles, atlasFiles: result.atlasFiles || [], warnings: result.warnings };
      if (Array.isArray(result.cardItems)) stored.cardItems = result.cardItems;
      if (Array.isArray(result.companions)) stored.companions = result.companions;
      const text = JSON.stringify(stored);
      await fs.promises.writeFile(indexFile, text);
      await prune(path.dirname(directory), key);
      return keepIndex(directory, stored, text.length * 2, await indexStamp(indexFile));
    });
    const result = { success: true, key, ...index, items: priority === "user" ? annotate(index.items, characterName) : index.items };
    // A file read on its own is listed under its file name. The page looks its pictures up by bundle.
    if (gameBundle) {
      // Some standalone original bundles only have Texture2D objects. Offer
      // those when there is no sprite, model or other normal preview.
      const rawOnly = !index.items.some(item => !item.bundleObject || item.type === "Sprite" || item.kind === "audio");
      result.items = result.items.map(item => {
        const texture = rawOnly && item.type === "Texture2D" && !/(?:\[alph[ae]\]|_alpha)(?:\.png)?$/i.test(item.name);
        return { ...item, bundle: gameBundle, ...(texture && { bundleObject: false, textureOnly: true }) };
      });
    }
    if (request.themeId) result.cardItems = result.items.filter(item => item.category === "themePreview").map(item => item.id);
    // Older indexes ranked the camera mask ahead of the name card itself, and a card of the
    // game opens on its main picture like a Mod's.
    if ((source.kind === "mod" || gameBundle) && result.items.some(cardPart)) {
      const covers = result.items.filter(item => cardPart(item) && cardPart(item) !== "cardExtras");
      result.cardItems = covers.sort(compareArt).map(item => item.id);
    }
    // Which part of the game each item is: the same keys the switches use, so
    // a page can show one part of a Mod beside the same part of the game.
    const selection = require("./bundle-selection.cjs");
    result.partKeys = {};
    for (const item of result.items) {
      // The game keeps much of its artwork as sprites: an outfit's picture, the elite 2 picture, the
      // pictures of an album. They are parts like any other; a bundle's raw textures and text are not.
      // A bundle read on its own also lists its sounds as clips.
      if (item.bundleObject && item.type !== "Sprite" && !(gameBundle && item.kind === "audio")) continue;
      const bundle = gameBundle || selection.logicalKey(source?.kind === "game" ? item.source : item.bundle);
      if (bundle) result.partKeys[item.id] = selection.previewKey(item, bundle);
    }
    if (comparison && index.companions) {
      result.items = result.items.concat(index.companions);
      for (const item of index.companions) result.partKeys[item.id] = result.partKeys[item.companionOf];
    }
    delete result.companions;
    if (resourceNames && priority === "user" && result.items.some(item =>
      item.kind === "spine" && /^(?:front_|back_|build_)?(?:token|trap|enemy)_/i.test(item.subject || item.name))) {
      result.items = memberLabels(result.items, await resourceNames());
    }
    // The parts list already has its own versions. Only the full game browser needs
    // replacement badges, which require reading enabled bindings across the library.
    if (source.effective && (source.kind === "game" || gameBundle)) {
      const bundles = gameBundle ? [gameBundle] : index.bundles.map(selection.logicalKey);
      const mods = enabledBundles(new Set(bundles));
      const items = gameBundle ? result.items.map(item => ({ ...item, source: gameBundle })) : result.items;
      result.replacements = selection.replacements({ items, bundles }, () => mods);
      const policy = quality(), hd = originalHD();
      const revisions = await Promise.all(mods.map(async ({ entry }) => {
        const scanned = await inspectMod({ modPath: entry.path, library: paths().library, gamePath: request.gamePath, version: key });
        return [entry.name, scanned.key];
      }));
      result.key = digest(["effective-v1", key, revisions, policy, hd]);
      effective.delete(result.key);
      effective.set(result.key, { key, items, mods, policy, hd });
      if (effective.size > 48) effective.delete(effective.keys().next().value);
    } else if (source?.kind === "game" && !source.partsOnly && priority === "user") result.replacements = selection.replacements(index, enabledBundles);
    return result;
  }

  async function extractEffective({ source, key, ids, priority, repair }, resolved) {
    const snapshot = effective.get(key);
    if (!snapshot || resolved.key !== snapshot.key) throw Error(i18n.t("arknights.preview.errors.changed"));
    const { items, mods, policy, hd } = snapshot;
    const wanted = new Map(), results = {};
    for (const id of ids) {
      const item = items.find(row => row.id === id);
      if (!item) throw Error(i18n.t("arknights.preview.errors.invalid"));
      const bundle = logicalKey(item.source);
      if (!wanted.has(bundle)) wanted.set(bundle, []);
      wanted.get(bundle).push(id);
    }
    for (const [bundle, group] of wanted) {
      const entries = mods.filter(mod => mod.bundles.includes(bundle)).map(mod => mod.entry);
      if (!entries.length) {
        const raw = await extract({ source: { ...source, effective: false }, key: resolved.key, ids: group, priority, repair,
          enhance: hd && /^(chararts|skinpack)\/char_/.test(bundle) ? undefined : false });
        Object.assign(results, raw.results);
        continue;
      }
      const stamp = digest(["merged", key, bundle]);
      if (removing.has(path.join(root(), stamp))) await removing.get(path.join(root(), stamp));
      const merged = await once(stamp + ":build", () => buildPreview({ paths, runWorker,
        directory: path.join(root(), stamp, "bundle"), bundle, entries, quality: policy, originalHD: hd }));
      const input = { key: stamp, characterName: "", bundle, request: { source: merged, gamePath: resolved.request.gamePath,
        themeId: homeThemeId(bundle), linkedEffects: /^(skinpack|chararts)\/token_/.test(bundle) } };
      const standalone = { kind: "bundle", bundle };
      const output = await open(standalone, { resolved: input, priority: "prefetch" });
      const lookup = mapItems(items.filter(item => logicalKey(item.source) === bundle), output.items);
      const mapped = group.map(id => lookup.get(id));
      if (mapped.some(id => !id)) throw Error(i18n.t("arknights.preview.errors.missing"));
      // The builder already applied the user's HD setting.
      const loaded = await extractGroup({ source: standalone, key: stamp, ids: mapped, resolved: input, priority, repair, enabled: false });
      group.forEach((id, i) => { results[id] = loaded.results[mapped[i]]; });
    }
    return { success: true, results };
  }
  // Writes the requested items once; later requests read what is already there.
  async function extract({ source, key, ids, priority = "user", repair = false, enhance }) {
    if (typeof key !== "string" || !CACHE_KEY.test(key) || !Array.isArray(ids) || !ids.length || ids.length > 64 || ids.some(id => typeof id !== "string" || !ID.test(id))) throw Error(i18n.t("arknights.preview.errors.invalid"));
    const resolved = await resolve(source);
    if (source.effective && (source.kind === "game" || resolved.bundle))
      return extractEffective({ source, key, ids, priority, repair }, resolved);
    if (resolved.key !== key) throw Error(i18n.t("arknights.preview.errors.changed"));
    if (typeof enhance === "boolean") return extractItems(enhance, ids);
    const policy = quality();
    if (!policy.enabled || (!policy.disabledOperators.length && !policy.disabledParts.length))
      return extractItems(policy.enabled, ids);
    const { partKeys } = await open(source, { priority: "prefetch", resolved, comparison: true });
    const raw = [], hd = [];
    for (const id of ids) (permits(policy, partKeys[id] || resolved.bundle) ? hd : raw).push(id);
    const results = {};
    if (raw.length) Object.assign(results, (await extractItems(false, raw)).results);
    if (hd.length) Object.assign(results, (await extractItems(true, hd)).results);
    return { success: true, results };

    function extractItems(enabled, items) {
      return extractGroup({ source, key, ids: items, priority, repair, resolved, enabled });
    }
  }
  async function extractGroup({ source, key, ids, priority, repair, resolved, enabled }) {
    const folder = path.join(root(), key);
    const directory = enabled ? folder : path.join(folder, "raw");
    files.assertOutsideGame(directory, paths().gamePath);
    if (removing.has(folder)) await removing.get(folder);
    const read = async id => {
      try { return JSON.parse(await fs.promises.readFile(path.join(directory, id, "result.json"), "utf8")); }
      catch { return null; }
    };
    // Cards and details can ask for the same items in different orders.
    // Keep the caller's order in results, and share a single worker request.
    const requested = ids.length > 1 ? [...new Set(ids)].sort() : ids;
    const cached = repair === true ? new Map() : new Map(await Promise.all(requested.map(async id => [id, await read(id)])));
    // Older workers saved missing-file errors under the otherwise valid
    // content key. Repair only those markers, leaving the other items intact.
    const expired = requested.filter(id => {
      const entry = cached.get(id);
      return /^\[(?:Errno 2|WinError [23])\]/.test(entry?.error) || (entry?.model && !entry.modelVersion);
    });
    for (const id of expired) cached.delete(id);
    const missing = requested.filter(id => !cached.get(id));
    if (missing.length) {
      const written = await once(key + (enabled ? ":hd:" : ":raw:") + missing.join(","), () => {
        // The worker also trusts result.json. A failed local read can mean
        // partial eviction: invalidate only this generated item's marker.
        for (const id of repair === true ? missing : expired) {
          const marker = path.join(directory, id, "result.json");
          files.assertOutsideGame(marker, paths().gamePath);
          fs.rmSync(marker, { force: true });
        }
        return askPreview(source, resolved.request, key, { action: "preview-extract", enhance: enabled, output: directory, items: missing },
          ["user", "prefetch", "background"].includes(priority) ? priority : "user");
      });
      // Current workers return the JSON they just wrote. Older ones only leave it on disk.
      for (const id of missing) cached.set(id, written?.results?.[id] || await read(id));
    }
    const results = {};
    for (const id of ids) {
      const result = cached.get(id) || { error: i18n.t("arknights.preview.errors.missing") };
      results[id] = { ...result, base: pathToFileURL(path.join(directory, id) + path.sep).href, directory: path.join(directory, id) };
    }
    return { success: true, results };
  }
  // The small picture a list row shows of a part. The window draws it once from the part's files.
  // It is kept apart from those files, which are large and cleared soon, under the key of what
  // it was drawn from: a list that is opened again reads small files and asks the tools nothing.
  const STILL = /^data:image\/webp;base64,([A-Za-z0-9+/]+=*)$/;
  let stillsWritten = 0;
  let pruningStills;
  async function pruneStills(directory) {
    const entries = (await fs.promises.readdir(directory, { withFileTypes: true }))
      .filter(entry => entry.isDirectory() && CACHE_KEY.test(entry.name));
    if (entries.length <= KEEP_STILLS) return;
    const dated = [];
    // Keep the I/O queue available to visible previews.
    for (let start = 0; start < entries.length; start += 12) {
      await Promise.all(entries.slice(start, start + 12).map(async entry => {
        const folder = path.join(directory, entry.name);
        const stat = await fs.promises.stat(folder).catch(() => null);
        if (stat) dated.push({ folder, used: stat.mtimeMs });
      }));
    }
    dated.sort((a, b) => a.used - b.used);
    for (const { folder, used } of dated.slice(0, entries.length - KEEP_STILLS)) {
      if ((await fs.promises.stat(folder).catch(() => null))?.mtimeMs === used)
        await fs.promises.rm(folder, { recursive: true, force: true }).catch(() => {});
    }
  }
  async function still({ source, part, prefer = "", frame, key }) {
    if (typeof part !== "string" || !part || part.length > 400 || typeof prefer !== "string" || prefer.length > 200) throw Error(i18n.t("arknights.preview.errors.invalid"));
    const stills = path.join(root(), "stills");
    const resolved = await resolve(source);
    if (key !== undefined && key !== resolved.key) throw Error(i18n.t("arknights.preview.errors.changed"));
    const directory = path.join(stills, resolved.key);
    files.assertOutsideGame(directory, paths().gamePath);
    const enhanced = permits(quality(), part);
    if (frame !== undefined && typeof source?.enhanced === "boolean" && source.enhanced !== enhanced)
      throw Error(i18n.t("arknights.preview.errors.changed"));
    const file = path.join(directory, crypto.createHash("sha256").update(JSON.stringify([part, prefer, enhanced])).digest("hex").slice(0, 24) + ".webp");
    const url = stat => pathToFileURL(file).href + "?v=" + Math.round(stat.mtimeMs);
    if (frame !== undefined) {
      const data = typeof frame === "string" && frame.length < 512 * 1024 && STILL.exec(frame);
      if (!data) throw Error(i18n.t("arknights.preview.errors.invalid"));
      await fs.promises.mkdir(directory, { recursive: true });
      await fs.promises.writeFile(file, Buffer.from(data[1], "base64"));
      if (stillsWritten++ % 200 === 0 && !pruningStills) pruningStills = pruneStills(stills).catch(() => {}).finally(() => { pruningStills = null; });
      return { url: url(await fs.promises.stat(file)) };
    }
    const stat = await fs.promises.stat(file).catch(() => null);
    if (stat) {
      const now = new Date();
      fs.promises.utimes(directory, now, now).catch(() => {});
      return { url: url(stat) };
    }
    // Not drawn yet. The window gets the listing to draw it from, behind what the user looks at.
    return { index: await open(source, { priority: "prefetch", resolved }) };
  }

  // A bundle the user chose in the system's file dialog; the window gets a token for it.
  function remember(file) {
    const token = crypto.randomBytes(16).toString("hex");
    if (picked.size >= 16) picked.delete(picked.keys().next().value);
    picked.set(token, file);
    return token;
  }
  // Starts the worker and has it read what every listing of the game needs (manifest, forms).
  function warm() {
    if (!supported()) return Promise.resolve();
    const { gamePath } = paths();
    return ask({ action: "preview-warm", gamePath: gamePath && fs.existsSync(gamePath) ? gamePath : "" }, "prefetch").catch(() => {});
  }
  return { open, extract, still, remember, warm };
}

module.exports = { createModPreview, modSource };
