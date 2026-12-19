"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");

// Library cards of Mods with a Spine model show a frame of it instead of the atlas page an import
// picked. The frame is the Mod's custom preview in the manager's store, marked with VERSION, so a
// later version renders again; earlier managers only see a custom preview. Previews the Mod brings
// or the user chose stay: only a missing preview, an atlas page or an effect texture is replaced.
// A Mod looked at and left alone is marked "kept" and not read again, whatever VERSION becomes; a new
// VERSION redraws only the frames an earlier one drew (version 1 took every page as premultiplied).
const VERSION = 2;
const MARK = "arknightsPreview";
const KEPT = "kept";
// Version 1 wrote "kept:1".
const isKept = mark => typeof mark === "string" && mark.startsWith(KEPT);
// The model a card shows: the dynamic illustration, else a battle chibi, else any other model.
const ORDER = ["dynamic", "front", "build", "back", "other"];

function pickModel(items) {
  const models = items.filter(item => item.kind === "spine" && ORDER.includes(item.role));
  return models.sort((a, b) => ORDER.indexOf(a.role) - ORDER.indexOf(b.role))[0] || null;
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
  let window = null;
  // Whether the card's picture is one this may replace. `index` is the tools' listing of the Mod: its
  // atlas pages and effect textures, and whether the picture at its root is one of them.
  function replaceable(modPath, index) {
    const atlasFiles = index.atlasFiles || [];
    const owner = store.owner(modPath);
    const mark = store.get(owner, MARK);
    if (mark === VERSION || isKept(mark)) return false;
    const selection = store.get(owner, "selection");
    if (selection === gallery.CUSTOM) return typeof mark === "number";
    if (selection) return atlasFiles.includes(selection);
    const shown = gallery.findPreviewImageFile(modPath);
    if (!shown) return true;
    if (index.previewIsAtlas === true && /^preview\./i.test(path.basename(shown))) return true;
    return atlasFiles.some(relative => sameFile(shown, path.join(modPath, ...relative.split("/"))));
  }
  async function render(result) {
    if (!window || window.isDestroyed()) {
      const { BrowserWindow } = require("electron");
      window = new BrowserWindow({ show: false, width: 960, height: 960, webPreferences: { webSecurity: false, contextIsolation: true, sandbox: true, backgroundThrottling: false } });
      await window.loadFile(rendererPage());
    }
    const dataUrl = await window.webContents.executeJavaScript(`window.renderThumbnail(${JSON.stringify({ model: new URL(result.model, result.base).href, base: result.base })})`);
    return Buffer.from(dataUrl.slice(dataUrl.indexOf(",") + 1), "base64");
  }
  async function refresh(mod) {
    const source = { kind: "mod", characterName: mod.characterName, modName: mod.modName };
    const index = await preview.open(source, { priority: "background", checkPreview: true });
    const model = pickModel(index.items);
    if (!model || !replaceable(mod.path, index)) {
      // Nothing to draw or not ours to replace: the next start does not read this Mod again.
      if (typeof store.get(store.owner(mod.path), MARK) !== "number") store.set(store.owner(mod.path), MARK, KEPT);
      return false;
    }
    const result = (await preview.extract({ source, key: index.key, ids: [model.id], priority: "background" })).results[model.id];
    if (!result?.model) return false;
    const bytes = await render(result);
    const url = gallery.customImage(mod.path, bytes, ".png");
    store.set(store.owner(mod.path), MARK, VERSION);
    notify(mod.characterName, mod.modName, url);
    return true;
  }
  async function drain(label) {
    if (running) return running;
    running = jobs.track({ kind: "arknights-previews", title: "downloads.jobs.kinds.arknightsPreviews" }, async job => {
      let canceled = false, done = 0;
      job.onCancel(() => { canceled = true; });
      try {
        while (queue.length) {
          if (canceled) throw Object.assign(Error("canceled"), { canceled: true });
          // Builds and toggles go first; this waits until they are done.
          while (busy()) await new Promise(resolve => setTimeout(resolve, 2000));
          const mod = queue.shift();
          job.progress({ phase: "downloads.jobs.phases.thumbnail", done, total: done + queue.length + 1 });
          try { await refresh(mod); }
          catch (error) { job.log(`${mod.characterName}/${mod.modName}: ${error.message}`); }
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
  // Every Mod whose card may still show an atlas page, in the background. Mods without a Spine
  // file, and those whose card shows a picture of the user's or the Mod's own, are not read.
  const pending = mod => {
    const owner = store.owner(mod.path), mark = store.get(owner, MARK), selection = store.get(owner, "selection");
    return !(mark === VERSION || isKept(mark) || (selection === gallery.CUSTOM && typeof mark !== "number"));
  };
  function sweep() {
    for (const mod of listMods()) if (pending(mod) && !queue.some(entry => entry.path === mod.path)) queue.push(mod);
    return queue.length ? drain("sweep") : Promise.resolve();
  }
  // The operator the user is looking at goes first, so its cards do not wait for the whole library.
  function prioritize(characterName) {
    const mods = listMods(characterName).filter(pending);
    for (const mod of mods.reverse()) {
      const at = queue.findIndex(entry => entry.path === mod.path);
      if (at >= 0) queue.splice(at, 1);
      queue.unshift(mod);
    }
    return queue.length ? drain("sweep") : Promise.resolve();
  }
  // A Mod that was just imported.
  function add(mod) {
    if (!queue.some(entry => entry.path === mod.path)) queue.push(mod);
    drain("import");
  }
  return { sweep, add, prioritize, replaceable };
}

module.exports = { VERSION, MARK, pickModel, createThumbnails };
