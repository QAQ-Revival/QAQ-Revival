"use strict";

const path = require("node:path");
const fs = require("node:fs/promises");
const { BrowserWindow, screen } = require("electron");
const i18n = require("../../../shared/i18n/core.cjs");
const { selectionKey } = require("./resource-groups.cjs");
const files = require("./files.cjs");

const live = new Set();
const invalid = () => Error(i18n.t("arknights.errors.invalidPath"));

// A comparison can only ask for the numbered versions and items selected by
// its opener. It gets no library API, file paths or write permissions.
function openComparison(sender, request, preview, compareParts, review = null) {
  const key = selectionKey(request?.key);
  const list = request?.versions;
  if (!key || !Array.isArray(list) || (!list.length && request.quality !== true) || list.length > 128) throw invalid();
  const versions = list.map(({ characterName, modName, title }) => {
    if (typeof characterName !== "string" || typeof modName !== "string") throw invalid();
    return { title: String(title || modName).slice(0, 300), source: { kind: "mod", characterName, modName } };
  });
  const original = typeof request.characterName === "string" && request.characterName
    ? { kind: "game", partsOnly: true, characterName: request.characterName }
    : { kind: "bundle", bundle: key.split("::")[0] };
  versions.push({ title: i18n.t("arknights.parts.gameVersion"), source: original });
  const initial = request.initial ?? [0, 1];
  if (!Array.isArray(initial) || initial.length !== 2 ||
      !initial.every(i => Number.isInteger(i) && versions[i])) throw invalid();
  const quality = request.quality === true;
  if (quality) {
    const selected = versions[initial[1]];
    versions.splice(0, versions.length, ...["before", "after"].map((name, i) => ({
      source: selected.source, enhance: !!i, title: i18n.t("arknights.visual." + name) + " · " + selected.title
    })));
  }
  const title = String(request.title || "").slice(0, 300);
  const owner = BrowserWindow.fromWebContents(sender);
  if (!owner || owner.isDestroyed()) throw invalid();
  const area = screen.getDisplayMatching(owner.getBounds()).workArea;
  const width = Math.min(1460, Math.floor(area.width * .92)), height = Math.min(960, Math.floor(area.height * .9));
  const root = path.resolve(__dirname, "../../..");
  const win = new BrowserWindow({
    title, width, height, x: area.x + Math.floor((area.width - width) / 2), y: area.y + Math.floor((area.height - height) / 2),
    minWidth: Math.min(width, 680), minHeight: Math.min(height, 460), show: false, autoHideMenuBar: true,
    ...(review && { parent: owner, modal: true }),
    webPreferences: { preload: path.join(root, "preload/arknights-compare.js"), sandbox: true, contextIsolation: true, nodeIntegration: false }
  });
  live.add(win);
  const close = () => { if (!win.isDestroyed()) win.close(); };
  owner.once("closed", close);
  win.once("closed", () => { live.delete(win); owner.removeListener("closed", close); });
  win.setMenu(null);
  const web = win.webContents;
  web.setWindowOpenHandler(() => ({ action: "deny" }));
  web.on("will-navigate", event => event.preventDefault());
  function handle(name, action) {
    web.ipc.handle("ak-compare:" + name, async (event, ...args) => {
      if (event.senderFrame !== web.mainFrame) throw invalid();
      return action(...args);
    });
  }
  function version(i) {
    if (!Number.isInteger(i) || !versions[i]) throw invalid();
    return versions[i];
  }
  if (review) {
    // The import owns the decision. A normal comparison has no such handler.
    for (const item of versions) item.enhance = false;
    let keep = false;
    handle("decision", value => {
      if (typeof value !== "boolean") throw invalid();
      keep = value;
      close();
    });
    win.once("closed", () => review.answer(keep));
  }
  handle("init", () => ({ title, language: i18n.getLanguage(), quality, initial: quality ? [0, 1] : initial,
    review: review?.sizes,
    titles: versions.map((v, i) => !review && !quality && initial[0] === i ? i18n.t("arknights.parts.inUse") + " · " + v.title : v.title) }));
  handle("list", async i => {
    const v = version(i);
    const index = await preview.open(v.source, { comparison: true });
    const items = index.items.filter(item => {
      const part = index.partKeys[item.id];
      return ["image", "portrait", "spine"].includes(item.kind) && (part === key || part?.split("::")[0] === key);
    });
    v.key = index.key;
    v.items = items;
    const plates = new Set(items.map(item => item.companionOf).filter(Boolean));
    return items.map(({ name, role, kind, id, companionOf }) => ({
      name, role, kind, plate: companionOf ? "companion" : plates.has(id) ? "mainPlate" : null
    }));
  });
  handle("load", async (i, j) => {
    const v = version(i);
    if (!Number.isInteger(j) || !v.items?.[j]) throw invalid();
    const { id } = v.items[j];
    const { results } = await preview.extract({ source: v.source, key: v.key, ids: [id], enhance: v.enhance });
    const result = results[id];
    if (result.error) throw Error(result.error);
    const read = async name => {
      if (!/^(?:image\.png|page\d+\.png|model\.json|v\d+-(?:body|\d+)\.png)$/.test(name)) throw invalid();
      const file = path.join(result.directory, name);
      files.assertNoLinks(file);
      return fs.readFile(file);
    };
    if (result.model) {
      const model = JSON.parse((await read(result.model)).toString("utf8"));
      return { model, pages: await Promise.all(model.atlas.pages.map(p => read(p.image))) };
    }
    return { image: await read(result.image || result.variants?.[0]?.image) };
  });
  handle("details", (a, b) => {
    if (quality) throw invalid();
    const sources = [version(a).source, version(b).source];
    if (sources.some(s => s.kind !== "mod")) throw invalid();
    return compareParts({ key, versions: sources });
  });
  win.once("ready-to-show", () => { if (!win.isDestroyed()) win.show(); });
  return win.loadFile(path.join(root, "renderer/arknights-compare.html")).then(() => ({ success: true }), error => {
    close();
    throw error;
  });
}

function reviewImport(request, sizes, preview, compareParts) {
  const owner = require("../../desktop/windows.cjs").mainWindowRef;
  if (!owner || owner.isDestroyed()) throw invalid();
  if (owner.isMinimized()) owner.restore();
  if (!owner.isVisible()) owner.show();
  return new Promise((answer, reject) => {
    openComparison(owner.webContents, request, preview, compareParts, { sizes, answer }).catch(reject);
  });
}

module.exports = { openComparison, reviewImport };
