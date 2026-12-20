"use strict";

const fs = require("node:fs");
const { pathToFileURL } = require("node:url");
const { cardPart, compareArt, imageStories, isNameCard } = require("../../../shared/arknights-art.mjs");
const gallery = require("../../mods/preview-gallery.cjs");
const store = require("../../mods/store.cjs");
const files = require("./files.cjs");

// Use only bindings verified against the current Mod. The caller selects
// a logical bundle from the catalogue, never a file path supplied by the UI.
function coverFile(directory, bundle, storyId, images) {
  const card = isNameCard(bundle);
  if (!card && (!storyId || !images)) return null;
  const owner = store.owner(directory);
  const choice = store.get(owner, "selection");
  if (choice === gallery.CUSTOM ? typeof store.get(owner, "arknightsPreview") !== "number" :
      store.get(owner, "previewPicked") || gallery.hasLegacyChoice(directory, choice)) return null;
  const directoryEntries = new Map();
  const entries = files.walk(directory, { directoryEntries, includeStats: false });
  const { bindings } = files.readBindings(directory, { directoryEntries });
  const candidates = [];
  for (const file of entries) {
    if (file.ext !== ".png") continue;
    const binding = bindings.get(file.path.toLowerCase());
    if (binding?.bundle !== bundle) continue;
    const item = { kind: "image", name: binding.target, bundle, path: file.path };
    if (card ? cardPart(item) === "cardExtras" : !imageStories(images, item.name).includes(storyId)) continue;
    candidates.push(item);
  }
  return candidates.sort(compareArt)[0]?.path || null;
}

// Cache small thumbnails only. Never decode full albums on the main thread
// or write a chapter's choice into the Mod's global cover.
const thumbs = new Map();
const workers = [Promise.resolve(), Promise.resolve()];
function thumbnail(file) {
  const stat = fs.statSync(file);
  const key = [file, stat.mtimeMs, stat.ctimeMs, stat.size].join("|");
  if (thumbs.has(key)) return thumbs.get(key);
  const pending = workers.shift().then(async () => {
    files.assertNoLinks(file);
    try {
      const image = await require("electron").nativeImage.createThumbnailFromPath(file, { width: 240, height: 240 });
      if (!image.isEmpty()) return image.toDataURL();
    } catch { /* Some systems have no PNG thumbnail provider. */ }
    return pathToFileURL(file).href + "?v=" + stat.mtimeMs;
  });
  workers.push(pending.catch(() => thumbs.delete(key)));
  thumbs.set(key, pending);
  if (thumbs.size > 128) thumbs.delete(thumbs.keys().next().value);
  return pending;
}

module.exports = { coverFile, thumbnail };
