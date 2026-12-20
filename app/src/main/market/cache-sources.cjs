"use strict";

const crypto = require("node:crypto");
const path = require("node:path");
const fs = require("node:fs");
const { publicPage, fileStamp } = require("../mods/source-links.cjs");
const { isMarketRefreshBlocked } = require("./access.cjs");

function sanitizeDownloadFileName(value, fallback = "market-mod.7z") {
  const raw = String(value || "").trim() || fallback;
  return raw.replace(/[<>:"/\\|?*\x00-\x1F]/g, "_").slice(0, 180) || fallback;
}
function getMarketDownloadResumePath(downloadDir, fileName, download = {}) {
  const identity = String(download.sha256 || download.objectKey || download.modId || download.url || fileName);
  const key = crypto.createHash("sha256").update(identity).digest("hex").slice(0, 16);
  return path.join(downloadDir, key + "-" + fileName);
}

function pageOf(mod) {
  return [mod?.sourceUrl, mod?.sourcePageUrl, mod?.postUrl, mod?.originalUrl].map(value => publicPage(value)).find(Boolean) || "";
}

// Old market tasks did not survive a restart. A download already paired with its Mod can
// retain just the verified page and file identity in the existing external manager store.
function createCacheSources({ cacheDir, catalogPath, gameId }) {
  const field = "download-source";
  let index;
  function owner(file) {
    if (!path.isAbsolute(file) || path.dirname(path.resolve(file)).toLowerCase() !== path.resolve(cacheDir()).toLowerCase()) return "";
    return "market/" + crypto.createHash("sha256").update(path.resolve(file).toLowerCase()).digest("hex");
  }
  function remember(file, mod) {
    const page = pageOf(mod);
    if (!page) return;
    const key = owner(file), stamp = key && fileStamp(file);
    if (!stamp) return;
    const store = require("../mods/store.cjs");
    const old = JSON.parse(store.get(key, field) || "null");
    const conflict = old?.stamp === stamp && old.page !== page;
    store.set(key, field, JSON.stringify({ stamp, page: conflict ? "" : page }));
  }

  // Read only public, unscoped local catalogue records. Reconstruct the complete cache
  // filename with the downloader's original algorithm, never from a title or basename alone.
  function cachedPage(file) {
    if (!/^[a-f\d]{16}-.+\.(?:zip|rar|7z|mp4)$/i.test(path.basename(file))) return "";
    const game = gameId(), catalog = catalogPath(game), stamp = fileStamp(catalog);
    if (!stamp) return "";
    const directory = path.dirname(file);
    const key = JSON.stringify([game, directory, catalog, stamp]);
    if (index?.key !== key) {
      const pages = new Map();
      const cache = JSON.parse(fs.readFileSync(catalog, "utf8"));
      if (cache.marketAccess?.controlled || isMarketRefreshBlocked(cache.marketAccess) ||
          (cache.authScope && cache.authScope !== "anonymous") || !Array.isArray(cache.mods)) return "";
      for (const mod of cache.mods) {
        if (!mod || (mod.gameId && mod.gameId !== game)) continue;
        const download = mod.download || mod.directInstall || mod;
        const name = download.fileName || mod.fileName;
        if (!name || !(download.sha256 || download.objectKey || mod.id)) continue;
        const target = getMarketDownloadResumePath(directory, sanitizeDownloadFileName(name),
          { sha256: download.sha256, objectKey: download.objectKey, modId: mod.id }).toLowerCase();
        pages.set(target, pages.has(target) ? "" : pageOf(mod));
      }
      index = { key, pages };
    }
    return index.pages.get(file.toLowerCase()) || "";
  }
  function sourceUrlFor(file) {
    const key = owner(file), stamp = key && fileStamp(file);
    if (!stamp) return "";
    const saved = require("../mods/store.cjs").get(key, field);
    if (!saved) return cachedPage(file);
    const record = JSON.parse(saved);
    return record.stamp === stamp ? publicPage(record.page) : "";
  }
  return { remember, sourceUrlFor };
}

module.exports = { createCacheSources, getMarketDownloadResumePath, sanitizeDownloadFileName };
