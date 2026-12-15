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
function customUrl(root) {
  const owner = store.owner(root);
  const mime = store.get(owner, "mime");
  if (!mime) return null;
  const bytes = store.get(owner, "image");
  return bytes && "data:image/" + mime + ";base64," + Buffer.from(bytes).toString("base64");
}
function customImage(root, bytes, ext) {
  if (!IMAGE.test(ext) || !bytes.length) throw Error("Unsupported image");
  const key = store.owner(root);
  store.transaction(() => {
    store.set(key, "image", bytes);
    store.set(key, "mime", ext.slice(1).toLowerCase().replace(/^jpg$/, "jpeg"));
    store.set(key, "selection", CUSTOM);
  });
  return customUrl(root);
}
function selectedImage(root, options) {
  const choice = store.get(store.owner(root), "selection");
  if (choice) return choice === CUSTOM ? customUrl(root) : imagePath(root, choice);
  const legacy = options?.stateFile || path.join(root, STATE_FILE);
  if (!fs.existsSync(legacy)) return null;
  try {
    const state = JSON.parse(fs.readFileSync(legacy, "utf8"));
    return state.version === 1 ? imagePath(root, state.image) : null;
  } catch { return null; }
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
  store.set(store.owner(root), "selection", id);
  return file;
}

module.exports = { STATE_FILE, CUSTOM, customImage, imagePath, findPreviewImageFile, listImages, selectImage };
