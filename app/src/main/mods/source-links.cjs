"use strict";

const path = require("node:path");

// Download managers register a lookup from a finished download's file to the page it came from.
// Installs then store that page as the Mod's `sourceUrl`; files with no known page store nothing.
const resolvers = new Set();
function webUrl(value) {
  try {
    const url = new URL(String(value || ""));
    return url.protocol === "https:" && !url.username && !url.password ? url.href : "";
  } catch {
    return "";
  }
}
function registerSourceResolver(resolve) {
  resolvers.add(resolve);
  return () => resolvers.delete(resolve);
}
function sourceUrlFor(filePath) {
  if (!filePath) return "";
  const file = path.resolve(String(filePath));
  for (const resolve of resolvers) {
    try {
      const url = webUrl(resolve(file));
      if (url) return url;
    } catch { /* A lookup that fails knows no source for this file. */ }
  }
  return "";
}
function recordSourceUrl(filePath, modDirs) {
  const url = sourceUrlFor(filePath);
  const dirs = (Array.isArray(modDirs) ? modDirs : [modDirs]).filter(Boolean);
  if (!url || !dirs.length) return "";
  const metadata = require("./metadata.cjs");
  for (const dir of dirs) metadata.updateMetadata(dir, { sourceUrl: url });
  return url;
}
// Only an https page is offered as a clickable link.
function readSourceUrl(meta) {
  return webUrl(meta?.sourceUrl);
}
module.exports = { registerSourceResolver, sourceUrlFor, recordSourceUrl, readSourceUrl };
