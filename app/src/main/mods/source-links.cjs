"use strict";

const path = require("node:path");
const fs = require("node:fs");

// Download managers register a lookup from a finished download's file to the page it came from.
// Installs then store that page as the Mod's `sourceUrl`; files with no known page store nothing.
const resolvers = new Set();
// Match the public page shapes used by the providers. A file host, search, account page or
// arbitrary https URL is not a source. Never propagate a query or an unrecognised fragment.
const pages = {
  "gamebanana.com": ["gamebanana", /^\/mods\/[1-9]\d*\/?$/],
  "arca.live": ["arca", /^\/b\/[\w-]+\/\d+\/?$/],
  "loverslab.com": ["loverslab", /^\/(?:topic|files\/file)\/\d+(?:-[\p{L}\p{N}._-]+)?(?:\/page\/\d+)?\/?$/u],
  "huiyue.org": ["huiyue", /^\/$/],
  "kekehxl.org": ["keke", /^\/product\/[\p{L}\p{N}._-]+\/?$/u],
  "kekehxl.top": ["keke", /^\/product\/[\p{L}\p{N}._-]+\/?$/u],
  "pawchive.pw": ["pawchive", /^\/[\w-]+\/user\/[\w.-]+\/post\/[\w.-]+\/?$/],
  "kemono.cr": ["kemono", /^\/[\w-]+\/user\/[\w.-]+\/post\/[\w.-]+\/?$/],
  "patreon.com": ["patreon", /^\/posts\/(?:[\p{L}\p{N}._-]+-)?\d+\/?$/u],
  "pixiv.net": ["pixiv", /^\/(?:\w{2}\/)?artworks\/\d+\/?$/],
  "x.com": ["twitter", /^\/\w+\/status\/\d+\/?$/],
  "twitter.com": ["twitter", /^\/\w+\/status\/\d+\/?$/],
  "github.com": ["github", /^\/[\w.-]+\/[\w.-]+(?:\/releases(?:\/tag\/[\w.-]+)?)?\/?$/]
};
function publicPage(value, source) {
  try {
    if (typeof value !== "string" || value.length > 4096 || /[\\\x00-\x1f]/.test(value)) return "";
    const url = new URL(value);
    if (url.protocol !== "https:" || url.username || url.password || url.port) return "";
    const host = url.hostname.replace(/^www\./, "");
    const rule = pages[host] || (/^[\w-]+\.fanbox\.cc$/.test(host) && ["fanbox", /^\/posts\/\d+\/?$/]);
    if (!rule || (source && rule[0] !== source) || !rule[1].test(decodeURIComponent(url.pathname))) return "";
    url.search = "";
    if (host === "huiyue.org") {
      if (!/^#page=[a-f\d]{24}$/i.test(url.hash)) return "";
    } else if (host !== "loverslab.com" || !/^#comment-\d+$/.test(url.hash)) url.hash = "";
    return url.href;
  } catch {
    return "";
  }
}
// A path may be reused after the cache is cleared. Compare the original file's identity
// without reading archive contents. Existing task records predate this stamp.
function fileStamp(file) {
  try {
    const stat = fs.lstatSync(file, { bigint: true });
    return stat.isFile() ? [stat.dev, stat.ino, stat.size, stat.mtimeNs, stat.ctimeNs].join(":") : "";
  } catch { return ""; }
}
function registerSourceResolver(resolve) {
  resolvers.add(resolve);
  return () => resolvers.delete(resolve);
}
function sourceUrlFor(filePath) {
  if (typeof filePath !== "string" || !path.isAbsolute(filePath)) return "";
  const file = path.resolve(filePath);
  const pages = new Set();
  for (const resolve of resolvers) {
    try {
      const url = publicPage(resolve(file));
      if (url) pages.add(url);
    } catch { /* A lookup that fails knows no source for this file. */ }
  }
  return pages.size === 1 ? [...pages][0] : "";
}
function recordSourceUrl(filePath, modDirs) {
  const url = sourceUrlFor(filePath);
  const dirs = (Array.isArray(modDirs) ? modDirs : [modDirs]).filter(Boolean);
  if (!url || !dirs.length) return "";
  const metadata = require("./metadata.cjs");
  for (const dir of new Set(dirs)) {
    if (!metadata.readModMetadataFromDir(dir).sourceUrl) metadata.updateMetadata(dir, { sourceUrl: url });
  }
  return url;
}
function readSourceUrl(meta) {
  return publicPage(meta?.sourceUrl);
}
module.exports = { publicPage, fileStamp, registerSourceResolver, sourceUrlFor, recordSourceUrl, readSourceUrl };
