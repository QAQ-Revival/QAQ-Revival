"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { pathToFileURL } = require("node:url");

// Version 5 combines legacy illustration masks with their colour pictures.
// Author covers and the user's own choices remain independent.
const VERSION = 5;
const MARK = "arknightsPreview";
const KEPT = "kept:" + VERSION;
const ORDER = ["dynamic", "front", "build", "other", "back"];
const LONG_SIDE = 960;
const EAGER_LIMIT = 8;

function pickModel(items) {
  const models = items.filter(item => item.kind === "spine" && ORDER.includes(item.role));
  return models.sort((a, b) => ORDER.indexOf(a.role) - ORDER.indexOf(b.role))[0] || null;
}
function candidates(index) {
  if (Array.isArray(index.cardItems)) {
    const byId = new Map(index.items.map(item => [item.id, item]));
    return index.cardItems.map(id => byId.get(id)).filter(item => item && ["spine", "image", "portrait"].includes(item.kind));
  }
  // Older preview workers have no ranked list. Prefer the dynamic model, artwork and
  // assembled portraits over chibis. Never use a loose alpha channel or an atlas page.
  const model = pickModel(index.items);
  const images = index.items.filter(item => item.kind === "portrait" || (item.kind === "image" &&
    !index.atlasFiles?.includes(item.source) && !/(?:\[alph[ae]\]|_alpha|__page\d+)(?:\.png)?$/i.test(item.name) &&
    (["illustration", "storyPortrait", "cg", "background"].includes(item.category) || (!model && (!item.category || item.category === "other")))));
  if (!model) return images;
  return model.role === "dynamic" ? [model, ...images] : [...images, model];
}
function sameFile(a, b) {
  try {
    if (fs.statSync(a).size !== fs.statSync(b).size) return false;
    const hash = file => crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
    return hash(a) === hash(b);
  } catch { return false; }
}

function createThumbnails({ store, gallery, preview, listMods, busy, notify, jobs, rendererPage }) {
  const queue = [];
  let running = null;
  let current = null;
  let window = null;
  // Only cheap database checks during library enumeration. Files are opened one Mod at a time.
  function pending(modPath, imported = false) {
    const owner = store.owner(modPath);
    const mark = store.get(owner, MARK);
    if (!imported && (mark === VERSION || mark === KEPT)) return false;
    if (!imported && (mark === 4 || mark === "kept:4")) {
      const bindings = store.get(owner, "arknights-bindings");
      if (bindings && !/__texture_char_[^"\\]+(?:\[alph[ae]\]|_alpha)\.png/i.test(bindings)) return false;
    }
    const selection = store.get(owner, "selection");
    if (selection === gallery.CUSTOM) return typeof mark === "number";
    return !selection || !store.get(owner, "previewPicked");
  }
  function replaceable(modPath, index, imported = false) {
    if (!pending(modPath, imported)) return false;
    const owner = store.owner(modPath);
    const selection = store.get(owner, "selection");
    if (selection === gallery.CUSTOM) return true;
    if (selection && gallery.imagePath && !gallery.imagePath(modPath, selection)) return true;
    if (gallery.hasLegacyChoice?.(modPath, selection)) return false;
    const atlasFiles = index.atlasFiles || [];
    if (selection) return atlasFiles.includes(selection) || /(?:\[alph[ae]\]|_alpha)\.png$/i.test(selection);
    // A ranked index supersedes any implicit root image. No root image comparison or decoding.
    if (Array.isArray(index.cardItems)) return true;
    // Legacy workers may only know about an atlas. Keep their existing author-cover fallback.
    const shown = gallery.findPreviewImageFile(modPath);
    if (!shown) return true;
    if (store.get(owner, MARK) === "kept") return false;
    if (!/^preview\./i.test(path.basename(shown))) return true;
    if (index.previewIsAtlas === true) return true;
    return atlasFiles.some(relative => sameFile(shown, path.join(modPath, ...relative.split("/"))));
  }
  async function render(script) {
    if (!window || window.isDestroyed()) {
      const { BrowserWindow } = require("electron");
      window = new BrowserWindow({ show: false, width: LONG_SIDE, height: LONG_SIDE, webPreferences: { webSecurity: false, contextIsolation: true, sandbox: true, backgroundThrottling: false } });
      await window.loadFile(rendererPage());
    }
    const dataUrl = await window.webContents.executeJavaScript(script);
    return Buffer.from(dataUrl.slice(dataUrl.indexOf(",") + 1), "base64");
  }
  async function picture(item, result) {
    if (!result || result.error) return null;
    if (item.kind === "spine") {
      if (!result.model) return null;
      const args = { model: new URL(result.model, result.base).href, base: result.base };
      return render(`window.renderThumbnail(${JSON.stringify(args)})`);
    }
    const art = item.kind === "portrait" ? result.variants?.[0] : result;
    const file = art?.image && gallery.imagePath(result.directory, art.image);
    if (!file) return null;
    if (Math.max(art.width || 0, art.height || 0) <= LONG_SIDE) return fs.promises.readFile(file);
    // Only a card-sized PNG crosses IPC and enters SQLite. The full picture stays in the
    // preview cache. Use a separate canvas because the Spine canvas has a WebGL context.
    return render(`(async () => {
      const image = new Image();
      image.src = ${JSON.stringify(pathToFileURL(file).href)};
      await image.decode();
      const canvas = document.createElement("canvas");
      const scale = ${LONG_SIDE} / Math.max(image.naturalWidth, image.naturalHeight);
      canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
      canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
      const context = canvas.getContext("2d");
      context.imageSmoothingQuality = "high";
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL("image/png");
    })()`);
  }
  async function refresh(mod) {
    if (!pending(mod.path, mod.imported)) return;
    const source = { kind: "mod", characterName: mod.characterName, modName: mod.modName };
    const index = await preview.open(source, { priority: "background" });
    const items = candidates(index);
    if (!items.length || !replaceable(mod.path, index, mod.imported)) {
      if (pending(mod.path, mod.imported)) {
        const owner = store.owner(mod.path);
        store.set(owner, MARK, typeof store.get(owner, MARK) === "number" ? VERSION : KEPT);
      }
      return;
    }
    let failure;
    for (const item of items) {
      let bytes;
      try {
        const { results } = await preview.extract({ source, key: index.key, ids: [item.id], priority: "background" });
        bytes = await picture(item, results[item.id]);
      } catch (error) { failure = error; }
      // The user may have picked or pasted a picture while extraction or rendering was running.
      if (!pending(mod.path, mod.imported)) return;
      if (!bytes?.length) continue;
      const url = gallery.customImage(mod.path, bytes, ".png", { arknightsPreview: VERSION });
      notify(mod.characterName, mod.modName, url);
      return;
    }
    // A failed extraction is retryable. Don't save it as an empty listing.
    if (failure) throw failure;
  }
  async function drain(label) {
    if (running) return running;
    running = jobs.track({ kind: "arknights-previews", title: "downloads.jobs.kinds.arknightsPreviews" }, async job => {
      let canceled = false, done = 0;
      job.onCancel(() => { canceled = true; });
      try {
        while (queue.length) {
          // Builds and toggles go first; this waits until they are done.
          while (!canceled && busy()) await new Promise(resolve => setTimeout(resolve, 2000));
          if (canceled) {
            queue.length = 0;
            throw Object.assign(Error("canceled"), { canceled: true });
          }
          const mod = queue.shift();
          job.progress({ phase: "downloads.jobs.phases.thumbnail", done, total: done + queue.length + 1 });
          current = mod;
          try { await refresh(mod); }
          catch (error) { job.log(`${mod.characterName}/${mod.modName}: ${error.message}`); }
          finally { current = null; }
          done++;
        }
      } finally {
        if (window && !window.isDestroyed()) window.destroy();
        window = null;
      }
      return label;
    }).catch(() => {}).finally(() => { running = null; if (queue.length) drain(label); });
    return running;
  }
  function sweep() {
    const queued = new Set(queue.map(mod => mod.path));
    for (const mod of listMods()) if (!queued.has(mod.path) && pending(mod.path)) queue.push(mod);
    return queue.length ? drain("sweep") : Promise.resolve();
  }
  // The operator the user is looking at goes first, so its cards do not wait for the whole library.
  function prioritize(characterName) {
    const candidates = listMods(characterName);
    // Large groups request individual cards from the viewport instead.
    if (candidates.length > EAGER_LIMIT) return Promise.resolve();
    const mods = candidates.filter(mod => pending(mod.path));
    for (const mod of mods.reverse()) {
      const at = queue.findIndex(entry => entry.path === mod.path);
      queue.unshift(at >= 0 ? queue.splice(at, 1)[0] : mod);
    }
    return queue.length ? drain("sweep") : Promise.resolve();
  }
  // A fresh import can reuse a deleted Mod's name. Re-evaluate the content, keeping user choices.
  function add(mod) {
    if (pending(mod.path, true)) {
      const at = queue.findIndex(entry => entry.path === mod.path);
      if (at >= 0) queue.splice(at, 1);
      queue.unshift({ ...mod, imported: true });
    }
    if (queue.length) return drain("import");
  }
  // Visible cards may share a cover across many stories. Limit speculative
  // work after fast scrolling, without throwing away explicit imports.
  function visible(mod) {
    if (mod.path === current?.path || !pending(mod.path)) return running;
    const index = queue.findIndex(item => item.path === mod.path);
    queue.unshift(index < 0 ? { ...mod, visible: true } : queue.splice(index, 1)[0]);
    let seen = 0;
    for (let i = 0; i < queue.length; i++) {
      if (queue[i].visible && ++seen > 64) queue.splice(i--, 1);
    }
    return drain("visible");
  }
  return { sweep, add, prioritize, visible, replaceable };
}

module.exports = { VERSION, MARK, EAGER_LIMIT, pickModel, createThumbnails };
