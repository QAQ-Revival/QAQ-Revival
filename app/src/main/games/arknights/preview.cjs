"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { pathToFileURL } = require("node:url");
const files = require("./files.cjs");
const { cardPart, compareArt } = require("../../../shared/arknights-art.mjs");
const i18n = require("../../../shared/i18n/core.cjs");

// The tools read the Mod and write plain JSON, PNG and audio files; the window only shows those.
// Each source's results stay in a directory named after its files' identities, so a changed Mod gets
// a new one. The newest few are kept.
// Generation 7 excludes masks owned by other resources even when the battle
// skeleton is missing. Generated library cards are independent.
const GENERATION = 7;
const KEEP = 24;
const CACHE_KEY = /^[0-9a-f]{24}$/;
const ID = /^[0-9a-f]{16}$/;
const TOKEN = /^[0-9a-f]{32}$/;
const normalize = value => String(value || "").toLowerCase().replace(/[#@]/g, "_");
// A single-form Mod doesn't need the worker to unpack the game's profession
// table. Its resource ids still identify Amiya's form, even without a game path.
const AMIYA_FORMS = { char_002_amiya: "caster", char_1001_amiya2: "warrior", char_1037_amiya3: "medic" };

// A preview reads one of four sources: a Mod of the library ({ kind: "mod", characterName, modName }),
// an operator's own resources in the game ({ kind: "game", characterName }), one of the game's own
// bundles by its logical path ({ kind: "bundle", bundle }), or one bundle file the user picked in a
// system dialog ({ kind: "file", token }); the window never names a path itself.
// `supported` tells whether the installed tools can read previews (content-preview-v1); `ask(payload,
// priority)` sends a request to the long-lived preview worker.
// `enabledBundles()` lists the enabled Mods with the game bundles their bindings replace.
function createModPreview({ paths, resolveMod, ask, gameVersion, supported, characterIds, sections, enabledBundles = () => [] }) {
  const pending = new Map();
  const picked = new Map();
  // The detail panel (also expanded), game and file dialogs keep their URLs
  // across tab changes. Each has one current source. The card renderer is
  // serial and can still be decoding its last result after extract returns.
  const readers = new Map();
  const root = () => path.join(paths().root, "Preview");
  const digest = value => crypto.createHash("sha256").update(JSON.stringify([GENERATION, ...value])).digest("hex").slice(0, 24);
  // What the worker reads, and the key of its results.
  function resolve(source) {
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
      return { request: { source: file, gamePath }, key: digest(["bundle", bundle, stat.size, stat.mtimeMs, gamePath.toLowerCase(), version]), characterName: "", bundle };
    }
    if (source?.kind === "file") {
      const file = TOKEN.test(source.token) && picked.get(source.token);
      if (!file) throw Error(i18n.t("arknights.preview.errors.invalid"));
      const stat = fs.statSync(file);
      return { request: { source: file, gamePath }, key: digest(["file", file.toLowerCase(), stat.size, stat.mtimeMs, gamePath.toLowerCase(), version]), characterName: "" };
    }
    const modPath = resolveMod(source?.characterName, source?.modName);
    const relative = path.relative(library, modPath).split(path.sep).map(part => part.replace(files.DISABLED, "")).join("/");
    // One directory listing serves both the cache key and the worker's binding list.
    const directoryEntries = new Map();
    const resources = files.walk(modPath, { directoryEntries });
    const { manifests, bindings } = files.readBindings(modPath, { directoryEntries });
    const entries = [...resources, ...manifests].map(file => [file.relative, file.size, file.mtimeMs, file.ctimeMs]).sort((a, b) => a[0].localeCompare(b[0]));
    const request = { source: modPath, gamePath, bindings: [...bindings].map(([file, binding]) => ({ file: path.relative(modPath, file).split(path.sep).join("/"), bundle: binding.bundle, target: binding.target })) };
    return { request, key: digest([relative.toLowerCase(), gamePath.toLowerCase(), version, entries]), characterName: source?.characterName };
  }
  function prune(current) {
    let entries;
    try { entries = fs.readdirSync(root(), { withFileTypes: true }).filter(entry => entry.isDirectory() && CACHE_KEY.test(entry.name)); }
    catch { return; }
    if (entries.length <= KEEP) return;
    const retained = new Set([current, ...readers.values()]);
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
  async function open(source, { priority = "user" } = {}) {
    if (!supported()) throw Error(i18n.t("arknights.preview.errors.component"));
    const { request, key, characterName, bundle: gameBundle } = resolve(source);
    const directory = path.join(root(), key);
    files.assertOutsideGame(directory, paths().gamePath);
    // Set before awaiting the worker: a slower earlier open must not replace
    // the current selection. Hover prefetch never displaces a visible source.
    if (priority === "user") readers.set(["game", "file", "bundle"].includes(source.kind) ? source.kind : "mod", key);
    if (priority === "background") readers.set("card", key);
    const indexFile = path.join(directory, "index.json");
    const index = await once(key, async () => {
      if (fs.existsSync(indexFile)) {
        const stored = JSON.parse(fs.readFileSync(indexFile, "utf8"));
        const now = new Date();
        fs.utimesSync(indexFile, now, now);
        return stored;
      }
      const result = await ask({ action: "preview-index", ...request, cacheKey: key }, priority);
      fs.mkdirSync(directory, { recursive: true });
      // An empty list is authoritative. Only older workers omit the field.
      const stored = { items: result.items, bundles: result.bundles, atlasFiles: result.atlasFiles || [], warnings: result.warnings };
      if (Array.isArray(result.cardItems)) stored.cardItems = result.cardItems;
      fs.writeFileSync(indexFile, JSON.stringify(stored));
      prune(key);
      return stored;
    });
    const result = { success: true, key, ...index, items: priority === "background" ? index.items : annotate(index.items, characterName) };
    // A file read on its own is listed under its file name. The page looks its pictures up by bundle.
    if (gameBundle) result.items = result.items.map(item => ({ ...item, bundle: gameBundle }));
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
    for (const item of index.items) {
      // The game keeps much of its artwork as sprites: an outfit's picture, the elite 2 picture, the
      // pictures of an album. They are parts like any other; a bundle's raw textures and text are not.
      // A bundle read on its own also lists its sounds as clips.
      if (item.bundleObject && item.type !== "Sprite" && !(gameBundle && item.kind === "audio")) continue;
      const bundle = gameBundle || selection.logicalKey(source?.kind === "game" ? item.source : item.bundle);
      if (bundle) result.partKeys[item.id] = selection.previewKey(item, bundle);
    }
    // Only the visible game's active bindings, down to outfit and role where known.
    if (source?.kind === "game") result.replacements = selection.replacements(index, enabledBundles);
    return result;
  }
  // Writes the requested items once; later requests read what is already there.
  async function extract({ source, key, ids, priority = "user", repair = false }) {
    if (typeof key !== "string" || !CACHE_KEY.test(key) || !Array.isArray(ids) || !ids.length || ids.length > 64 || ids.some(id => typeof id !== "string" || !ID.test(id))) throw Error(i18n.t("arknights.preview.errors.invalid"));
    const resolved = resolve(source);
    if (resolved.key !== key) throw Error(i18n.t("arknights.preview.errors.changed"));
    const directory = path.join(root(), key);
    const read = id => {
      try { return JSON.parse(fs.readFileSync(path.join(directory, id, "result.json"), "utf8")); }
      catch { return null; }
    };
    const cached = repair === true ? new Map() : new Map(ids.map(id => [id, read(id)]));
    const missing = ids.filter(id => !cached.get(id));
    if (missing.length) {
      const written = await once(key + ":" + missing.join(","), () => {
        // The worker also trusts result.json. A failed local read can mean
        // partial eviction: invalidate only this generated item's marker.
        if (repair === true) {
          for (const id of missing) {
            const marker = path.join(directory, id, "result.json");
            files.assertOutsideGame(marker, paths().gamePath);
            fs.rmSync(marker, { force: true });
          }
        }
        return ask({ action: "preview-extract", ...resolved.request, cacheKey: key, output: directory, items: missing }, ["user", "prefetch", "background"].includes(priority) ? priority : "user");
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
  return { open, extract, remember, warm };
}

module.exports = { createModPreview };
