"use strict";

// Unreal Engine packages inside a Mod folder: which files belong together, and what each package replaces.
const fs = require("node:fs");
const path = require("node:path");
const EXTENSIONS = [".pak", ".ucas", ".utoc", ".sig"];
// Other managers switch a package off by appending this to its files.
const plainName = name => String(name || "").replace(/\.disabled$/i, "");
function extension(name) {
  const ext = path.extname(plainName(name)).toLowerCase();
  return EXTENSIONS.includes(ext) ? ext : "";
}
const isPackageFile = name => !!extension(name);
function walk(directory, visit, relative = "", depth = 0) {
  let entries;
  try {
    entries = fs.readdirSync(path.join(directory, relative), { withFileTypes: true });
  } catch {
    return;
  }
  for (const entry of entries) {
    const file = path.join(relative, entry.name);
    if (entry.isDirectory()) {
      if (depth < 12) walk(directory, visit, file, depth + 1);
    } else if (entry.isFile()) visit(file, entry.name);
  }
}
// The packages of a Mod: { name, folder, files: { ".pak": relative path, … }, complete }.
// The game mounts a .pak. With IoStore data beside it, both the table (.utoc) and the data (.ucas) have to be there.
function packages(directory) {
  const found = new Map();
  walk(directory, (relative, name) => {
    const ext = extension(name);
    if (!ext) return;
    const folder = path.dirname(relative), stem = plainName(name).slice(0, -ext.length);
    const key = path.join(folder, stem).toLowerCase();
    if (!found.has(key)) found.set(key, { name: stem, folder, files: {} });
    found.get(key).files[ext] = relative;
  });
  return [...found.values()].filter(item => item.files[".pak"] || item.files[".utoc"] || item.files[".ucas"])
    .map(item => ({ ...item, complete: !!item.files[".pak"] && !!item.files[".utoc"] === !!item.files[".ucas"] }));
}
const hasPackages = directory => packages(directory).some(item => item.complete);

const TOC_MAGIC = Buffer.from("-==--==--==--==-", "latin1");
const EXPORT_BUNDLE = 1;
// The asset ids a .utoc lists. Two Mods with the same id replace the same asset, and only one of them shows.
function tocAssets(file) {
  let handle;
  try {
    handle = fs.openSync(file, "r");
    const header = Buffer.alloc(32);
    if (fs.readSync(handle, header, 0, 32, 0) !== 32 || !header.subarray(0, 16).equals(TOC_MAGIC)) return [];
    const start = header.readUInt32LE(20), count = header.readUInt32LE(24);
    if (start < 32 || start > 4096 || !count || count > 1e6) return [];
    const table = Buffer.alloc(count * 12);
    if (fs.readSync(handle, table, 0, table.length, start) !== table.length) return [];
    const ids = [];
    for (let at = 0; at < table.length; at += 12) if (table[at + 11] === EXPORT_BUNDLE) ids.push(table.toString("hex", at, at + 8));
    return ids;
  } catch {
    return [];
  } finally {
    if (handle !== undefined) fs.closeSync(handle);
  }
}
const assets = directory => [...new Set(packages(directory).filter(item => item.complete && item.files[".utoc"])
  .flatMap(item => tocAssets(path.join(directory, item.files[".utoc"]))))];

module.exports = { EXTENSIONS, plainName, isPackageFile, packages, hasPackages, tocAssets, assets };
