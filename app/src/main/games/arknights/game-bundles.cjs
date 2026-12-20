"use strict";

const fs = require("node:fs");
const path = require("node:path");
const files = require("./files.cjs");
const { logicalKey } = require("./resource-groups.cjs");

// The game's own bundles by logical path, found the way the tools find them
// (pc_layout.game_roots and _current_file): downloads come first unless they
// are from before the installed version, and each root names its files in its
// hot update list, with their content tags. Only ever read.
const LIST = "hot_update_list.json";
const listings = new Map();

function listing(root) {
  const file = path.join(root, LIST);
  let stat;
  try { stat = fs.statSync(file); } catch { return null; }
  const stamp = stat.size + ":" + stat.mtimeMs;
  const known = listings.get(root);
  if (known?.stamp === stamp) return known.value;
  let value = null;
  try {
    const data = JSON.parse(fs.readFileSync(file, "utf8"));
    const names = new Map();
    for (const info of data.abInfos) {
      const key = logicalKey(String(info.name));
      if (key) names.set(key, String(info.name));
    }
    value = { version: String(data.versionId), names };
  } catch { /* A root without a readable list holds its files under their plain names. */ }
  if (listings.size > 8) listings.clear();
  listings.set(root, { stamp, value });
  return value;
}

function roots(gamePath) {
  const data = path.join(path.dirname(gamePath), "Arknights_Data");
  const downloaded = path.join(data, "PersistentData", "Bundles"), installed = path.join(data, "StreamingAssets", "AB", "Windows");
  const old = listing(downloaded), current = listing(installed);
  return old && current && old.version < current.version ? [installed] : [downloaded, installed];
}

// The file the game loads for a logical bundle, or null when it has none.
function gameBundle(gamePath, bundle) {
  const key = logicalKey(bundle);
  if (!key || !gamePath) return null;
  for (const root of roots(gamePath)) {
    const list = listing(root);
    const name = list ? list.names.get(key) : key;
    if (!name) continue;
    const file = path.join(root, ...name.split("/"));
    if (!files.inside(file, root)) continue;
    try {
      files.assertNoLinks(file, new Set([path.resolve(root)]));
      if (fs.statSync(file).isFile()) return file;
    } catch { /* Not in this root. */ }
  }
  return null;
}

// Every logical bundle the game lists under a folder, for the lists that show
// what the game has whether or not a Mod replaces it.
function gameBundles(gamePath, prefix) {
  const found = new Set();
  // The empty prefix requests the full catalogue of logical ABs. No disk walk.
  if (!gamePath || typeof prefix !== "string" || (prefix && !/^[a-z0-9_]+(?:\/[a-z0-9_]+)*\/$/.test(prefix))) return [];
  for (const root of roots(gamePath)) {
    const list = listing(root);
    if (!list) continue;
    for (const key of list.names.keys()) if (key.startsWith(prefix)) found.add(key);
  }
  return prefix ? [...found].sort(new Intl.Collator("en", { numeric: true }).compare) : [...found];
}

function bundleInfo({ gamePath, bundle }) {
  if (!gamePath || !fs.existsSync(gamePath)) return null;
  const file = gameBundle(gamePath, bundle);
  if (!file) return null;
  const { size, mtimeMs } = fs.statSync(file);
  return { file, size, mtimeMs };
}
module.exports = { gameBundle, gameBundles, bundleInfo };
