"use strict";

const { t } = require("../../../../shared/i18n/core.cjs");
const gallery = require("../../../mods/preview-gallery.cjs");
const store = require("../../../mods/store.cjs");
const { parseJpeg } = require("../../../textures/formats.cjs");

function hasCover(root, options) {
  const owner = store.owner(root);
  return !!(store.get(owner, "selection") || store.get(owner, "mime") ||
    store.get(owner, "previewPicked") || gallery.findPreviewImageFile(root, options));
}

function saveCover(root, options, bytes) {
  if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > 2 * 1024 ** 2) {
    throw Error(t("mods.efmr3d.badCover"));
  }
  const data = Buffer.from(bytes);
  const image = parseJpeg(data);
  if (image?.width !== 960 || image.height !== 720 || data.at(-2) !== 255 || data.at(-1) !== 217) {
    throw Error(t("mods.efmr3d.badCover"));
  }
  // A paste or gallery choice in another window while the renderer worked always wins.
  return store.transaction(() => hasCover(root, options) ? null : gallery.customImage(root, data, ".jpg"));
}

module.exports = { hasCover, saveCover };
