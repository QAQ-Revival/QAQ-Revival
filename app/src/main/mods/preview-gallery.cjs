"use strict";

const fs = require("node:fs");
const path = require("node:path");
const store = require("./store.cjs");
const CUSTOM = ":custom";
const IMAGE = /\.(png|jpe?g|webp|gif|bmp)$/i;
const STATE_FILE = ".qaqr-preview.json";

function imagePath(root, id) {
  if (typeof id !== "string" || !IMAGE.test(id) || /[\\:\x00-\x1f]/.test(id)) return null;
  const parts = id.split("/");
  if (parts.some(part => !part || part.startsWith(".") || /[. ]$/.test(part))) return null;
  try {
    let file = root;
    if (fs.lstatSync(root).isSymbolicLink()) return null;
    for (const part of parts) {
      file = path.join(file, part);
      if (fs.lstatSync(file).isSymbolicLink()) return null;
    }
    return fs.statSync(file).isFile() ? file : null;
  } catch { return null; }
}
function dataUrl(mime, bytes) {
  return "data:image/" + mime + ";base64," + Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
}
function customUrl(root) {
  const owner = store.owner(root);
  const mime = store.get(owner, "mime");
  if (!mime) return null;
  const bytes = store.get(owner, "image");
  return bytes && dataUrl(mime, bytes);
}
// Large overlay lists only carry opaque URLs. The protocol handler can read
// one previously listed image, never an arbitrary path from the renderer.
const cards = new Map();
function cardUrl(root) {
  const owner = store.owner(root);
  if (store.get(owner, "selection") !== CUSTOM) {
    const file = findPreviewImageFile(root);
    return file ? require("node:url").pathToFileURL(file).href : null;
  }
  const token = store.digest(owner);
  cards.delete(token);
  cards.set(token, owner);
  if (cards.size > 8192) cards.delete(cards.keys().next().value);
  return require("../characters/image-cache.cjs").COVER_SCHEME + "://mod/" + token;
}
function readCard(token) {
  const owner = cards.get(token);
  if (!owner || store.get(owner, "selection") !== CUSTOM) return null;
  const mime = store.get(owner, "mime");
  if (!/^(png|jpeg|webp|gif|bmp)$/.test(mime)) return null;
  const bytes = store.get(owner, "image");
  return bytes?.length ? { bytes, mime: "image/" + mime } : null;
}
function customImage(root, bytes, ext, { arknightsPreview = null } = {}) {
  if (!IMAGE.test(ext) || !bytes.length) throw Error("Unsupported image");
  const key = store.owner(root);
  const mime = ext.slice(1).toLowerCase().replace(/^jpg$/, "jpeg");
  store.transaction(() => {
    store.set(key, "image", bytes);
    store.set(key, "mime", mime);
    store.set(key, "selection", CUSTOM);
    // A paste or upload supersedes a generated card, even during a background refresh.
    store.set(key, "arknightsPreview", arknightsPreview);
    store.set(key, "previewPicked", null);
  });
  return dataUrl(mime, bytes);
}
function selectedImage(root, options) {
  const choice = store.get(store.owner(root), "selection");
  if (choice) return choice === CUSTOM ? customUrl(root) : imagePath(root, choice);
  return legacyImage(root, options);
}
function legacyImage(root, options) {
  const legacy = options?.stateFile || path.join(root, STATE_FILE);
  try {
    if (!fs.lstatSync(legacy, { throwIfNoEntry: false })?.isFile()) return null;
    const state = JSON.parse(fs.readFileSync(legacy, "utf8"));
    return state.version === 1 ? imagePath(root, state.image) : null;
  } catch { return null; }
}
function hasLegacyChoice(root, selection) {
  if (legacyImage(root)) return true;
  // Import archives the original choice and removes the staging sidecar.
  return !!selection && !!store.sql("SELECT 1 FROM archive WHERE owner=? AND name=? LIMIT 1").get(store.owner(root), STATE_FILE);
}
// Conversion can rename or omit a selected file. Save its pixels with the new Mod, leaving
// the source and the new resource tree alone. Generated frames belong to their own contents.
function copySelectedImage(root, destination) {
  const key = store.owner(root);
  if (store.get(key, "selection") === CUSTOM) {
    if (typeof store.get(key, "arknightsPreview") === "number") return;
    const mime = store.get(key, "mime"), bytes = store.get(key, "image");
    if (mime && bytes?.length) customImage(destination, bytes, "." + mime);
    return;
  }
  const file = selectedImage(root);
  if (file) customImage(destination, fs.readFileSync(file), path.extname(file));
}
function entries(root) {
  try {
    return fs.readdirSync(root, { withFileTypes: true }).filter(entry => !entry.name.startsWith(".") && !entry.isSymbolicLink()).sort((a, b) =>
      Number(/^preview\./i.test(b.name)) - Number(/^preview\./i.test(a.name)) || a.name.localeCompare(b.name, "zh-CN", { numeric: true })
    );
  } catch { return []; }
}
// Library thumbnails only read the remembered choice or root images. Recursive
// enumeration is reserved for the one Mod whose detail panel is being opened.
function findPreviewImageFile(root, options) {
  if (!root) return null;
  return selectedImage(root, options) || entries(root).filter(entry => entry.isFile() && IMAGE.test(entry.name)).map(entry => imagePath(root, entry.name)).find(Boolean) || null;
}
async function listImages(root, options) {
  const images = [];
  const queue = [root];
  while (queue.length) {
    const dir = queue.shift();
    let children;
    try {
      if ((await fs.promises.lstat(dir)).isSymbolicLink()) continue;
      children = await fs.promises.readdir(dir, { withFileTypes: true });
    } catch { continue; }
    children.sort((a, b) => Number(/^preview\./i.test(b.name)) - Number(/^preview\./i.test(a.name)) || a.name.localeCompare(b.name, "zh-CN", { numeric: true }));
    for (const child of children) {
      if (child.name.startsWith(".") || child.isSymbolicLink()) continue;
      const file = path.join(dir, child.name);
      if (child.isDirectory()) {
        if (!/^(?:logs|dump|node_modules|shadercache)$/i.test(child.name)) queue.push(file);
      } else if (child.isFile() && IMAGE.test(child.name)) images.push({ id: path.relative(root, file).split(path.sep).join("/"), path: file });
    }
  }
  const custom = customUrl(root);
  if (custom) images.unshift({ id: CUSTOM, path: custom });
  const selected = selectedImage(root, options);
  return { images, selectedImageId: images.find(image => image.path === selected)?.id || images[0]?.id || null };
}
function selectImage(root, id) {
  const file = id === CUSTOM ? customUrl(root) : imagePath(root, id);
  if (!file) throw Error("Preview image is missing or outside the Mod folder");
  const key = store.owner(root);
  store.transaction(() => {
    store.set(key, "selection", id);
    store.set(key, "arknightsPreview", null);
    // Older Arknights imports also wrote selection when guessing a resource.
    store.set(key, "previewPicked", 1);
  });
  return file;
}

module.exports = { STATE_FILE, CUSTOM, customImage, copySelectedImage, hasLegacyChoice, imagePath, findPreviewImageFile, listImages, selectImage, cardUrl, readCard };
