"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { pathToFileURL } = require("node:url");
const files = require("./files.cjs");
const { cardPart, compareArt, homeThemeId } = require("../../../shared/arknights-art.mjs");
const i18n = require("../../../shared/i18n/core.cjs");

// The tools read the Mod and write plain JSON, PNG and audio files; the window only shows those.
// Each source's results stay in a directory named after its files' identities, so a changed Mod gets
// a new one. The newest few are kept.
// Generation 7 excludes masks owned by other resources even when the battle
// skeleton is missing. Generated library cards are independent.
const GENERATION = 7;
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
function createModPreview({ paths, resolveMod, inspectMod = modSource, ask, gameVersion, supported, characterIds, sections, enabledBundles = () => [] }) {
  const pending = new Map();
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
      const file = bundle && gamePath && fs.existsSync(gamePath) ? require("./game-bundles.cjs").gameBundle(gamePath, bundle) : null;
      if (!file) throw Error(i18n.t(gamePath && fs.existsSync(gamePath) ? "arknights.preview.errors.noBundle" : "arknights.preview.errors.noGame"));
      const stat = fs.statSync(file);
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
    const inspect = folder => inspectMod({ modPath: folder, library, gamePath, version });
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
      return ask({ ...operation, ...input, cacheKey: key }, priority);
    });
  }
  function prune(current) {
    let entries;
    try { entries = fs.readdirSync(root(), { withFileTypes: true }).filter(entry => entry.isDirectory() && CACHE_KEY.test(entry.name)); }
    catch { return; }
    if (entries.length <= KEEP) return;
    const retained = new Set([current, ...readers.values(), ...shown]);
    for (const operation of pending.keys()) retained.add(operation.split(":", 1)[0]);
    const dated = entries.filter(entry => !retained.has(entry.name)).map(entry => {
      const directory = path.join(root(), entry.name);
      try { return { directory, used: fs.statSync(path.join(directory, "index.json")).mtimeMs }; }
      catch { return { directory, used: 0 }; }
    }).sort((a, b) => a.used - b.used);
    for (const { directory } of dated.slice(0, entries.length - KEEP)) {
      try { fs.rmSync(directory, { recursive: true, force: true }); }
      catch { /* In use; a later preview removes it. */ }
    }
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
  async function open(source, { priority = "user", resolved } = {}) {
    if (!supported()) throw Error(i18n.t("arknights.preview.errors.component"));
    const { request, key, characterName, bundle: gameBundle } = resolved || await resolve(source);
    const directory = path.join(root(), key);
    files.assertOutsideGame(directory, paths().gamePath);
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
      if (fs.existsSync(indexFile)) {
        const stored = JSON.parse(fs.readFileSync(indexFile, "utf8"));
        const now = new Date();
        fs.utimesSync(indexFile, now, now);
        return stored;
      }
      const result = await askPreview(source, request, key, { action: "preview-index" }, priority);
      fs.mkdirSync(directory, { recursive: true });
      // An empty list is authoritative. Only older workers omit the field.
      const stored = { items: result.items, bundles: result.bundles, atlasFiles: result.atlasFiles || [], warnings: result.warnings };
      if (Array.isArray(result.cardItems)) stored.cardItems = result.cardItems;
      fs.writeFileSync(indexFile, JSON.stringify(stored));
      prune(key);
      return stored;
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
    // The parts list already has its own versions. Only the full game browser needs
    // replacement badges, which require reading enabled bindings across the library.
    if (source?.kind === "game" && !source.partsOnly && priority === "user") result.replacements = selection.replacements(index, enabledBundles);
    return result;
  }
  // Writes the requested items once; later requests read what is already there.
  async function extract({ source, key, ids, priority = "user", repair = false }) {
    if (typeof key !== "string" || !CACHE_KEY.test(key) || !Array.isArray(ids) || !ids.length || ids.length > 64 || ids.some(id => typeof id !== "string" || !ID.test(id))) throw Error(i18n.t("arknights.preview.errors.invalid"));
    const resolved = await resolve(source);
    if (resolved.key !== key) throw Error(i18n.t("arknights.preview.errors.changed"));
    const directory = path.join(root(), key);
    const read = id => {
      try { return JSON.parse(fs.readFileSync(path.join(directory, id, "result.json"), "utf8")); }
      catch { return null; }
    };
    const cached = repair === true ? new Map() : new Map(ids.map(id => [id, read(id)]));
    // Older workers saved missing-file errors under the otherwise valid
    // content key. Repair only those markers, leaving the other items intact.
    const expired = ids.filter(id => /^\[(?:Errno 2|WinError [23])\]/.test(cached.get(id)?.error));
    for (const id of expired) cached.delete(id);
    const missing = ids.filter(id => !cached.get(id));
    if (missing.length) {
      const written = await once(key + ":" + missing.join(","), () => {
        // The worker also trusts result.json. A failed local read can mean
        // partial eviction: invalidate only this generated item's marker.
        for (const id of repair === true ? missing : expired) {
          const marker = path.join(directory, id, "result.json");
          files.assertOutsideGame(marker, paths().gamePath);
          fs.rmSync(marker, { force: true });
        }
        return askPreview(source, resolved.request, key, { action: "preview-extract", output: directory, items: missing },
          ["user", "prefetch", "background"].includes(priority) ? priority : "user");
      });
      // Current workers return the JSON they just wrote. Older ones only leave it on disk.
      for (const id of missing) cached.set(id, written?.results?.[id] || read(id));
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
  function pruneStills(directory) {
    let entries;
    try { entries = fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory() && CACHE_KEY.test(entry.name)); }
    catch { return; }
    if (entries.length <= KEEP_STILLS) return;
    const dated = entries.map(entry => {
      const folder = path.join(directory, entry.name);
      try { return { folder, used: fs.statSync(folder).mtimeMs }; }
      catch { return { folder, used: 0 }; }
    }).sort((a, b) => a.used - b.used);
    for (const { folder } of dated.slice(0, entries.length - KEEP_STILLS)) {
      try { fs.rmSync(folder, { recursive: true, force: true }); }
      catch { /* In use; a later one removes it. */ }
    }
  }
  async function still({ source, part, prefer = "", frame, key }) {
    if (typeof part !== "string" || !part || part.length > 400 || typeof prefer !== "string" || prefer.length > 200) throw Error(i18n.t("arknights.preview.errors.invalid"));
    const stills = path.join(root(), "stills");
    const resolved = await resolve(source);
    if (key !== undefined && key !== resolved.key) throw Error(i18n.t("arknights.preview.errors.changed"));
    const directory = path.join(stills, resolved.key);
    files.assertOutsideGame(directory, paths().gamePath);
    const file = path.join(directory, crypto.createHash("sha256").update(JSON.stringify([part, prefer])).digest("hex").slice(0, 24) + ".webp");
    const url = () => pathToFileURL(file).href + "?v=" + Math.round(fs.statSync(file).mtimeMs);
    if (frame !== undefined) {
      const data = typeof frame === "string" && frame.length < 512 * 1024 && STILL.exec(frame);
      if (!data) throw Error(i18n.t("arknights.preview.errors.invalid"));
      fs.mkdirSync(directory, { recursive: true });
      fs.writeFileSync(file, Buffer.from(data[1], "base64"));
      if (stillsWritten++ % 200 === 0) pruneStills(stills);
      return { url: url() };
    }
    if (fs.existsSync(file)) {
      // The ones in use are cleared last.
      try { const now = new Date(); fs.utimesSync(directory, now, now); }
      catch { /* Only its place in that order. */ }
      return { url: url() };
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
